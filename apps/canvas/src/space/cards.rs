//! Note cards painted with the egui painter at their on-screen size.
//!
//! Text is never mesh-scaled: every galley is laid out at a size quantized
//! to 12 steps per octave and drawn at exactly that size, so it stays crisp
//! at every zoom without churning the font atlas.

use std::ops::Range;
use std::sync::Arc;

use eframe::egui;
use egui::text::{CCursor, LayoutJob, TextFormat, TextWrapping};
use egui::{FontId, Galley, Stroke, StrokeKind, pos2, vec2};
use tapestry_vault::blocks::BlockKind;
use tapestry_vault::index::{NoteMeta, VaultIndex};

use super::pick::{CARD_PAD, Drawn, Lod, TITLE_ROW};
use super::sources::{self, CardLook};

/// Base sizes at one px per local unit (UI-SPEC typography).
pub const BODY_PT: f32 = 14.0;
pub const TITLE_PT: f32 = 20.0;
pub const LABEL_PT: f32 = 12.0;
pub const DISPLAY_PT: f32 = 26.0;
/// Text quantized below this is not drawn.
pub const TEXT_FLOOR_PT: f32 = 6.0;
/// Raised from research's 128 so MAX_ZOOM 8 never shrinks Display 26 text.
pub const TEXT_CEIL_PT: f32 = 208.0;
pub const STEPS_PER_OCTAVE: f32 = 12.0;
/// Bodies are laid out up to this many characters; a FAINT … marks the cut.
pub const BODY_CHAR_CAP: usize = 4000;

/// The gap between the title row and the rule, and the rule and the body,
/// in local units.
const RULE_GAP: f64 = 4.0;

/// The line port: its painted radius and its hit radius (a 16 px target),
/// in screen px (UI-SPEC exceptions).
pub const PORT_RADIUS: f32 = 4.0;
pub const PORT_HIT_PX: f32 = 8.0;
pub const COPY_PORT_TOOLTIP: &str = "Drag to connect this line";

/// One file line of a painted body: its rows on screen this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct RowSpan {
    pub line: usize,
    /// The top of the line's first row and the bottom of its last row.
    pub y_min: f32,
    pub y_max: f32,
    /// The centre of the line's first row (where ports and edges attach).
    pub center: f32,
    /// Non-blank and in a block AddLink accepts as a source.
    pub linkable: bool,
    /// The row centre lies inside the visible body (not clipped).
    pub visible: bool,
}

/// The rows of a Full-LOD card's painted body, recorded as it is painted,
/// so ports, drops and edge ends use the galley's own line positions
/// (research Pattern 4).
#[derive(Debug, Clone)]
pub struct CardRows {
    /// The card's screen rect.
    pub card: egui::Rect,
    /// The visible body area; rows outside it are clipped.
    pub body: egui::Rect,
    pub rows: Vec<RowSpan>,
}

impl CardRows {
    pub fn row(&self, line: usize) -> Option<&RowSpan> {
        self.rows.iter().find(|r| r.line == line)
    }

    /// The visible row under the screen y `y`, if any.
    pub fn row_at(&self, y: f32) -> Option<&RowSpan> {
        self.rows
            .iter()
            .find(|r| r.visible && r.y_min <= y && y < r.y_max)
    }

    /// Where a row's port sits: the card's right edge at the row centre.
    pub fn port_pos(&self, row: &RowSpan) -> egui::Pos2 {
        pos2(self.card.max.x, row.center)
    }

    /// The linkable row whose port is within PORT_HIT_PX of `pos`.
    pub fn port_at(&self, pos: egui::Pos2) -> Option<&RowSpan> {
        self.rows
            .iter()
            .filter(|r| r.linkable && r.visible)
            .map(|r| (r, self.port_pos(r).distance(pos)))
            .filter(|(_, d)| *d <= PORT_HIT_PX)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(r, _)| r)
    }
}

/// Block kinds AddLink accepts a link on (and that take a `^id`).
pub fn is_link_block(kind: BlockKind) -> bool {
    matches!(
        kind,
        BlockKind::Paragraph
            | BlockKind::ListItem
            | BlockKind::Quote
            | BlockKind::Callout
            | BlockKind::Table
    )
}

/// The rows of every laid-out body line of `note` painted as `galley` at
/// `at`; those whose first row centre is outside `area` are not visible.
pub fn card_rows(
    note: &NoteMeta,
    card: egui::Rect,
    area: egui::Rect,
    galley: &Galley,
    at: egui::Pos2,
) -> CardRows {
    let text = &*note.text;
    let end = body_end(text, note.body_start);
    let starts = tapestry_vault::blocks::line_starts(text);
    // Blocks of the laid-out part only: line numbers are the same.
    let line_end = text[end..].find('\n').map_or(text.len(), |i| end + i);
    let blocks = tapestry_vault::blocks::segment(&text[..line_end]);
    let first = tapestry_vault::blocks::line_of(text, note.body_start);
    let mut rows = Vec::new();
    for (line, &start) in starts.iter().enumerate().skip(first) {
        if start > end || start >= text.len() {
            break;
        }
        let Some(center) = line_y(text, note.body_start, line, galley, at) else {
            continue;
        };
        let content = text[start..].find('\n').map_or(text.len(), |i| start + i).min(end);
        let chars = |byte: usize| CCursor::new(text[note.body_start..byte].chars().count());
        let y_min = at.y + galley.pos_from_cursor(chars(start)).min.y;
        let y_max = at.y + galley.pos_from_cursor(chars(content)).max.y;
        let linkable = !text[start..content].trim().is_empty()
            && blocks.iter().any(|b| b.lines.contains(&line) && is_link_block(b.kind));
        rows.push(RowSpan {
            line,
            y_min,
            y_max,
            center,
            linkable,
            visible: area.min.y <= center && center <= area.max.y,
        });
    }
    CardRows {
        card,
        body: area,
        rows,
    }
}

/// The hollow LINK port on a hovered linkable row.
pub fn paint_port(painter: &egui::Painter, at: egui::Pos2) {
    painter.circle(at, PORT_RADIUS, crate::SHEET, Stroke::new(1.2, super::LINK));
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardState {
    Idle,
    Hover,
    Selected,
}

/// How a link span in a body is tinted.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkTint {
    Resolved,
    Faint,
}

/// `2^(round(12·log2 s)/12)`, clamped to TEXT_CEIL_PT; `None` below
/// TEXT_FLOOR_PT or for a non-finite size.
pub fn quantize_pt(size: f32) -> Option<f32> {
    if !size.is_finite() || size < TEXT_FLOOR_PT {
        return None;
    }
    let steps = (STEPS_PER_OCTAVE * size.log2()).round();
    Some(2f32.powf(steps / STEPS_PER_OCTAVE).min(TEXT_CEIL_PT))
}

/// The byte where the displayed body ends: `BODY_CHAR_CAP` characters past
/// `body_start`, on a char boundary.
fn body_end(text: &str, body_start: usize) -> usize {
    text[body_start..].char_indices().nth(BODY_CHAR_CAP).map_or(text.len(), |(i, _)| body_start + i)
}

/// The body `text[body_start..]`, cut at BODY_CHAR_CAP characters, at size
/// `q` with line height 1.5 × q. The wrap width is `wrap_local × q / BODY_PT`,
/// so line breaks are the same at every zoom. `links` are byte ranges of
/// `text`; overlapping or out-of-body ranges are skipped.
pub fn body_job(
    text: &str,
    body_start: usize,
    links: &[(Range<usize>, LinkTint)],
    q: f32,
    wrap_local: f32,
    color: egui::Color32,
) -> LayoutJob {
    let end = body_end(text, body_start);
    layout_job(text, body_start..end, links, q, wrap_local, color)
}

/// The one job builder behind the painted body and the in-card editor:
/// `text[range]` at size `q`, line height 1.5 × q, the stable wrap width
/// and the link tints.
pub(super) fn layout_job(
    text: &str,
    range: Range<usize>,
    links: &[(Range<usize>, LinkTint)],
    q: f32,
    wrap_local: f32,
    color: egui::Color32,
) -> LayoutJob {
    let (body_start, end) = (range.start, range.end);
    let format = |color| TextFormat {
        font_id: FontId::proportional(q),
        line_height: Some(1.5 * q),
        color,
        ..Default::default()
    };
    let mut spans: Vec<_> = links
        .iter()
        .filter(|(r, _)| body_start <= r.start && r.start < r.end && r.end <= end)
        .filter(|(r, _)| text.is_char_boundary(r.start) && text.is_char_boundary(r.end))
        .cloned()
        .collect();
    spans.sort_by_key(|(r, _)| r.start);
    let mut job = LayoutJob::default();
    let mut at = body_start;
    for (r, tint) in spans {
        if r.start < at {
            continue;
        }
        job.append(&text[at..r.start], 0.0, format(color));
        let tint = match tint {
            LinkTint::Resolved => super::LINK,
            LinkTint::Faint => crate::FAINT,
        };
        job.append(&text[r.clone()], 0.0, format(tint));
        at = r.end;
    }
    job.append(&text[at..end], 0.0, format(color));
    job.wrap.max_width = wrap_local * q / BODY_PT;
    // The editor keeps a typed trailing space; left-aligned rows are the same.
    job.keep_trailing_whitespace = true;
    job
}

/// Link spans of an edited buffer (the body alone), parsed as typed: links
/// that resolve from `rel` are LINK, the rest and `^id` anchors FAINT.
pub fn buffer_spans(text: &str, rel: &str, index: &VaultIndex) -> Vec<(Range<usize>, LinkTint)> {
    let mut spans: Vec<_> = tapestry_vault::links::parse(text)
        .into_iter()
        .map(|link| {
            let tint = match index.resolve(link.target_text(text), rel).target() {
                Some(_) => LinkTint::Resolved,
                None => LinkTint::Faint,
            };
            (link.span, tint)
        })
        .collect();
    let starts = tapestry_vault::blocks::line_starts(text);
    for block in tapestry_vault::blocks::segment(text) {
        let Some(id) = &block.id else {
            continue;
        };
        let Some(&start) = starts.get(block.lines.start) else {
            continue;
        };
        let end = starts.get(block.lines.end).copied().unwrap_or(text.len());
        let anchor = format!("^{id}");
        if let Some(i) = text[start..end].rfind(&anchor) {
            spans.push((start + i..start + i + anchor.len(), LinkTint::Faint));
        }
    }
    spans
}

/// The TextEdit layouter of the in-card editor: the buffer laid out by the
/// same job builder as the painted body (whole, not cut), with tints that
/// follow typing. egui's own wrap width is ignored for the stable one.
pub fn body_layouter<'a>(
    note: &'a NoteMeta,
    index: &'a VaultIndex,
    q: f32,
    wrap_local: f32,
    color: egui::Color32,
) -> impl FnMut(&egui::Ui, &dyn egui::TextBuffer, f32) -> Arc<Galley> + 'a {
    move |ui, buffer, _wrap| {
        let text = buffer.as_str();
        let spans = buffer_spans(text, &note.rel, index);
        let job = layout_job(text, 0..text.len(), &spans, q, wrap_local, color);
        ui.fonts_mut(|f| f.layout_job(job))
    }
}

/// The screen y of file line `line` in a body galley drawn at `galley_pos`:
/// the centre of the row holding the line's first character. `None` for a
/// line in the frontmatter or past the laid-out body.
pub fn line_y(
    text: &str,
    body_start: usize,
    line: usize,
    galley: &egui::Galley,
    galley_pos: egui::Pos2,
) -> Option<f32> {
    let start = *tapestry_vault::blocks::line_starts(text).get(line)?;
    if start < body_start || start > body_end(text, body_start) {
        return None;
    }
    let chars = text[body_start..start].chars().count();
    Some(galley_pos.y + galley.pos_from_cursor(CCursor::new(chars)).center().y)
}

/// Link spans of `note` for `body_job`: resolved records in LINK, the rest
/// and `^id` anchors FAINT.
fn link_spans(index: &VaultIndex, note: &NoteMeta) -> Vec<(Range<usize>, LinkTint)> {
    let mut spans: Vec<_> = index
        .outlinks(&note.rel)
        .into_iter()
        .map(|link| {
            let tint = match link.target.target() {
                Some(_) => LinkTint::Resolved,
                None => LinkTint::Faint,
            };
            (link.span.clone(), tint)
        })
        .collect();
    let starts = tapestry_vault::blocks::line_starts(&note.text);
    for block in &note.blocks {
        let Some(&start) = starts.get(block.line) else {
            continue;
        };
        let end = starts.get(block.line + 1).copied().unwrap_or(note.text.len());
        let anchor = format!("^{}", block.id);
        if let Some(i) = note.text[start..end].rfind(&anchor) {
            spans.push((start + i..start + i + anchor.len(), LinkTint::Faint));
        }
    }
    spans
}

fn stroke(state: CardState) -> Stroke {
    match state {
        CardState::Idle => Stroke::new(1.2, crate::MUTED),
        CardState::Hover => Stroke::new(1.6, crate::INK),
        CardState::Selected => Stroke::new(2.0, crate::INK),
    }
}

/// A painted body: its galley and where it was drawn.
pub type BodyGalley = (Arc<Galley>, egui::Pos2);

/// The rule's screen y of a card drawn at `d`.
fn rule_y(d: &Drawn) -> f32 {
    d.rect.min.y + ((CARD_PAD + TITLE_ROW + RULE_GAP) as f32 * d.px_per_local).round() + 0.5
}

/// The body area below the rule, inside the padding, from whole points:
/// where the body is painted and where the in-card editor sits. `None` below Full detail or
/// when the card leaves no room. (The app passes each card's footer through
/// [`body_area_with`]; this is the plain card's area, for tests.)
#[cfg(test)]
pub fn body_area(d: &Drawn) -> Option<egui::Rect> {
    body_area_with(d, 0.0)
}

/// [`body_area`] with its bottom raised `footer_local` local units above
/// the bottom padding (a source card's footer block). The painter and the
/// in-card editor both use it, so entering edit mode moves nothing.
pub fn body_area_with(d: &Drawn, footer_local: f64) -> Option<egui::Rect> {
    if d.lod != Lod::Full {
        return None;
    }
    let (r, ppl) = (d.rect, d.px_per_local);
    let pad = CARD_PAD as f32 * ppl;
    // Whole points, where egui also puts the editor's text.
    let top = (rule_y(d) + RULE_GAP as f32 * ppl).round();
    let left = (r.min.x + pad).round();
    let footer = (footer_local * ppl as f64) as f32;
    let area = egui::Rect::from_min_max(pos2(left, top), r.max - vec2(pad, pad + footer));
    (area.height() > 0.0 && area.width() > 0.0).then_some(area)
}

/// One card by its level of detail: a FAINT block under 8 px; a SHEET card
/// with the stroke ladder and the title from 8 px; the rule and the body
/// from 40 px. An edited card leaves its body to the editor. Returns the
/// painted body galley, for placing a double-clicked cursor.
///
/// A suggested source card has the same ladder dashed, and under 8 px a
/// 1 px FAINT outline with no fill; a source card's body ends above its
/// footer (UI-SPEC source-card stroke ladder).
pub fn paint_card(
    painter: &egui::Painter,
    d: &Drawn,
    note: &NoteMeta,
    index: &VaultIndex,
    state: CardState,
    editing: bool,
    look: CardLook,
) -> Option<BodyGalley> {
    let r = d.rect;
    if d.lod == Lod::Block {
        let size = r.size().max(vec2(2.0, 2.0));
        let block = egui::Rect::from_center_size(r.center(), size);
        if look == CardLook::Suggested {
            painter.rect_stroke(block, 0.0, Stroke::new(1.0, crate::FAINT), StrokeKind::Inside);
        } else {
            painter.rect_filled(block, 0.0, crate::FAINT);
        }
        return None;
    }
    let ppl = d.px_per_local;
    let radius = (12.0 * ppl).clamp(2.0, 14.0);
    if look == CardLook::Suggested {
        painter.rect_filled(r, radius, crate::SHEET);
        painter.extend(sources::dashed_outline(r, radius, stroke(state)));
    } else {
        painter.rect(r, radius, crate::SHEET, stroke(state), StrokeKind::Inside);
    }

    let painter = painter.with_clip_rect(r.intersect(painter.clip_rect()));
    let pad = CARD_PAD as f32 * ppl;
    let inner_w = r.width() - 2.0 * pad;
    if inner_w <= 0.0 {
        return None;
    }
    if let Some(q) = quantize_pt(TITLE_PT * ppl) {
        let mut job = LayoutJob::single_section(
            note.title.clone(),
            TextFormat::simple(crate::title(q), crate::INK),
        );
        job.wrap = TextWrapping {
            max_width: inner_w,
            max_rows: 1,
            break_anywhere: true,
            overflow_character: Some('…'),
        };
        let galley = painter.layout_job(job);
        painter.galley(r.min + vec2(pad, pad), galley, crate::INK);
    }
    let mut body = None;
    if d.lod == Lod::Full {
        let y = rule_y(d);
        painter.line_segment(
            [pos2(r.min.x + pad, y), pos2(r.max.x - pad, y)],
            Stroke::new(1.0, crate::INK),
        );
        if !editing && let Some(area) = body_area_with(d, look.footer_local()) {
            body = paint_body(&painter, r, area, pad, note, index, ppl);
        }
        if state != CardState::Idle && !editing {
            paint_grip(&painter, r);
        }
    }
    body
}

/// The resize grip on a hovered or selected full card: two diagonal MUTED
/// 1 px hairlines, 8 and 4 px long, in the bottom-right corner.
fn paint_grip(painter: &egui::Painter, r: egui::Rect) {
    let corner = r.max - vec2(4.0, 4.0);
    for len in [8.0_f32, 4.0] {
        let a = len / std::f32::consts::SQRT_2;
        painter.line_segment(
            [pos2(corner.x - a, corner.y), pos2(corner.x, corner.y - a)],
            Stroke::new(1.0, crate::MUTED),
        );
    }
}

/// The body below the rule, clipped to its area; a FAINT … at the bottom
/// right of the area when it is cut or taller than the area.
fn paint_body(
    painter: &egui::Painter,
    r: egui::Rect,
    area: egui::Rect,
    pad: f32,
    note: &NoteMeta,
    index: &VaultIndex,
    ppl: f32,
) -> Option<BodyGalley> {
    let text = &*note.text;
    if text[note.body_start..].trim().is_empty() {
        return None;
    }
    let q = quantize_pt(BODY_PT * ppl)?;
    let links = link_spans(index, note);
    let job = body_job(text, note.body_start, &links, q, area.width() / ppl, crate::MUTED);
    let galley = painter.layout_job(job);
    let cut = body_end(text, note.body_start) < text.len();
    let clipped = galley.size().y > area.height();
    painter
        .with_clip_rect(area.intersect(painter.clip_rect()))
        .galley(area.min, galley.clone(), crate::MUTED);
    if cut || clipped {
        painter.text(
            pos2(r.max.x - pad * 0.5, area.max.y + pad * 0.5),
            egui::Align2::RIGHT_BOTTOM,
            "…",
            FontId::proportional(q),
            crate::FAINT,
        );
    }
    Some((galley, area.min))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::Space;
    use crate::space::camera::MAX_ZOOM;
    use crate::space::test_support::{Headless, canvas, index_of, nested_view};
    use crate::shell::{NavigationKind, NavigationTarget};

    /// A space centred on Alpha in folder A at `zoom` px per A-local unit.
    fn alpha_at(zoom: f64) -> (Space, crate::vault_host::VaultView) {
        let view = nested_view();
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        let target = NavigationTarget::new(NavigationKind::Note, "A/Alpha.md");
        assert!(space.navigate_now(&view, target));
        space.prepare(&view, canvas(), 0.0);
        let a = space.frames.frame("A");
        let f = space.frames.frame(&space.camera.focus);
        let ppl = space.camera.px_per_local(f, a);
        space.camera.zoom *= zoom / ppl;
        space.prepare(&view, canvas(), 0.0);
        (space, view)
    }

    fn texts(shapes: &[egui::epaint::Shape]) -> Vec<&egui::epaint::TextShape> {
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::epaint::Shape::Text(t) => Some(t),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn resize_grip_shows_on_the_selected_card_only() {
        // Navigating to Alpha selects it; Beta stays idle.
        let (mut space, view) = alpha_at(1.0);
        let shapes = Headless::new().frame(&mut space, &view, canvas(), 0.0, Vec::new());
        let grips: Vec<_> = shapes
            .iter()
            .filter_map(|s| match s {
                egui::epaint::Shape::LineSegment { points, stroke }
                    if stroke.color == crate::MUTED && stroke.width == 1.0 =>
                {
                    Some(*points)
                }
                _ => None,
            })
            .collect();
        assert_eq!(grips.len(), 2, "{grips:?}");
        let alpha = space.card_screen_rect("A/Alpha.md").unwrap();
        let lengths: Vec<f32> = grips.iter().map(|[a, b]| (*b - *a).length()).collect();
        assert!((lengths[0] - 8.0).abs() < 1e-3 && (lengths[1] - 4.0).abs() < 1e-3);
        for [a, b] in &grips {
            assert!(alpha.contains(*a) && alpha.contains(*b));
            assert!(alpha.max.x - a.x < 16.0 && alpha.max.y - b.y < 16.0);
        }
    }

    #[test]
    fn card_text_is_laid_out_at_the_quantized_size() {
        let (mut space, view) = alpha_at(3.0);
        let shapes = Headless::new().frame(&mut space, &view, canvas(), 0.0, Vec::new());
        let body = quantize_pt(BODY_PT * 3.0).unwrap();
        let title = quantize_pt(TITLE_PT * 3.0).unwrap();
        // Connection labels and folder headers are quantized the same way.
        let label = quantize_pt(LABEL_PT * 3.0).unwrap();
        let display = quantize_pt(DISPLAY_PT * 3.0).unwrap();
        let texts = texts(&shapes);
        assert!(!texts.is_empty());
        let mut saw_body = false;
        for t in &texts {
            for section in &t.galley.job.sections {
                let size = section.format.font_id.size;
                assert!(
                    [body, title, label, display].contains(&size),
                    "{size} not in {{{body}, {title}, {label}, {display}}}"
                );
            }
            if t.galley.text().starts_with("Alpha opens") {
                saw_body = true;
                let first = &t.galley.job.sections[0].format;
                assert_eq!(first.line_height, Some(1.5 * body));
            }
        }
        assert!(saw_body, "Alpha's body is painted");
    }

    #[test]
    fn quantized_sizes_stay_in_a_bounded_set() {
        let (lo, hi) = (0.1f64, 8.0f64);
        let mut seen = std::collections::BTreeSet::new();
        for i in 0..1000 {
            let z = lo * (hi / lo).powf(i as f64 / 999.0);
            let size = (BODY_PT as f64 * z) as f32;
            let Some(q) = quantize_pt(size) else {
                continue;
            };
            assert!(q <= TEXT_CEIL_PT);
            if size >= TEXT_FLOOR_PT {
                assert!((q - size).abs() / size < 0.03, "{size} -> {q}");
            }
            seen.insert(q.to_bits());
        }
        let bound = 12 * (80f64.log2().ceil() as usize) + 1;
        assert!(seen.len() <= bound, "{} sizes > {bound}", seen.len());
    }

    /// Rows per file line of `job` once laid out.
    fn rows_per_line(ctx: &egui::Context, job: LayoutJob) -> Vec<usize> {
        let galley = ctx.fonts_mut(|f| f.layout_job(job));
        let mut counts = vec![0];
        for row in &galley.rows {
            *counts.last_mut().unwrap() += 1;
            if row.ends_with_newline {
                counts.push(0);
            }
        }
        counts
    }

    #[test]
    fn wrapping_is_identical_at_every_zoom() {
        let ctx = Headless::new().ctx;
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
        let words = "wrap these words evenly ".repeat(13);
        let text = format!("---\nx: 1\n---\n{}\nshort line\n{}\n", &words[..300], &words[..120]);
        let start = tapestry_vault::frontmatter::body_start(&text);
        let at = |z: f32| {
            let q = quantize_pt(BODY_PT * z).unwrap();
            rows_per_line(&ctx, body_job(&text, start, &[], q, 240.0, crate::MUTED))
        };
        let one = at(1.0);
        assert!(one[0] > 1, "the long line wraps: {one:?}");
        assert_eq!(at(2.3), one);
        assert_eq!(at(7.0), one);
    }

    #[test]
    fn line_y_matches_the_galley_row_of_each_file_line() {
        let ctx = Headless::new().ctx;
        ctx.run_ui(egui::RawInput::default(), |_| {}).textures_delta.clear();
        let view = nested_view();
        let index = index_of(&view);
        let alpha = &index.notes["A/Alpha.md"];
        let text = &*alpha.text;
        let q = quantize_pt(BODY_PT * 2.0).unwrap();
        let job = body_job(text, alpha.body_start, &[], q, 60.0, crate::MUTED);
        let galley = ctx.fonts_mut(|f| f.layout_job(job));
        let pos = egui::pos2(10.0, 50.0);

        let line = text.lines().position(|l| l == "- second list item").unwrap();
        let first = text[alpha.body_start..].find("- second list item").unwrap();
        let chars = text[alpha.body_start..alpha.body_start + first].chars().count();
        // The row whose first character is that line's first character.
        let mut at = 0;
        let row = galley
            .rows
            .iter()
            .find(|r| {
                let hit = at == chars;
                at += r.char_count_including_newline().0;
                hit
            })
            .expect("a row starts at the line");
        let want = pos.y + (row.min_y() + row.max_y()) / 2.0;
        let got = line_y(text, alpha.body_start, line, &galley, pos).unwrap();
        assert!((got - want).abs() < 1e-3, "{got} vs {want}");
        // A later, wrapped line sits lower.
        let last = text.lines().count() - 1;
        assert!(line_y(text, alpha.body_start, last, &galley, pos).unwrap() > got);
        assert_eq!(line_y(text, alpha.body_start, 999, &galley, pos), None);

        // A line inside the frontmatter has no row.
        let fm = "---\nx: 1\n---\nBody\n";
        let start = tapestry_vault::frontmatter::body_start(fm);
        let galley = ctx.fonts_mut(|f| f.layout_job(body_job(fm, start, &[], q, 60.0, crate::MUTED)));
        assert_eq!(line_y(fm, start, 1, &galley, pos), None);
        assert!(line_y(fm, start, 3, &galley, pos).is_some());
    }

    #[test]
    fn ime_rect_of_a_text_edit_over_a_card_is_in_screen_space() {
        let (space, _view) = alpha_at(2.0);
        let card = space.card_screen_rect("A/Alpha.md").unwrap();
        let body = card.shrink(24.0);
        let ctx = Headless::new().ctx;
        let id = egui::Id::new("card-edit");
        let mut text = String::from("Alpha opens the A folder.");
        let mut ime = None;
        for frame in 0..2 {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(canvas()),
                    time: Some(frame as f64 * 0.02),
                    ..Default::default()
                },
                |ui| {
                    ui.memory_mut(|m| m.request_focus(id));
                    ui.scope_builder(egui::UiBuilder::new().max_rect(body), |ui| {
                        ui.set_clip_rect(body);
                        ui.add(
                            egui::TextEdit::multiline(&mut text)
                                .id(id)
                                .frame(egui::Frame::NONE)
                                .desired_width(body.width()),
                        );
                    });
                },
            );
            output.textures_delta.clear();
            ime = output.platform_output.ime;
        }
        let ime = ime.expect("a focused TextEdit reports IME output");
        assert!(body.contains_rect(ime.rect), "{:?} in {body:?}", ime.rect);
        // egui pads the cursor rect a little past its row, so test its centre.
        let cursor = ime.cursor_rect.center();
        assert!(body.contains(cursor), "{cursor:?} in {body:?}");
    }

    #[test]
    fn edit_mode_handoff_keeps_galley_rows() {
        let (mut space, view) = alpha_at(2.0);
        let index = index_of(&view);
        let alpha = &index.notes["A/Alpha.md"];
        let body = &alpha.text[alpha.body_start..];
        let mut h = Headless::new();
        let shapes = h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        let painted: Vec<_> = texts(&shapes)
            .into_iter()
            .filter(|t| t.galley.text() == body)
            .cloned()
            .collect();
        assert_eq!(painted.len(), 1, "Alpha's body is painted once");
        let painted = &painted[0];

        space.request_edit(&index, "A/Alpha.md", crate::space::interact::EditCursor::End);
        h.frame(&mut space, &view, canvas(), 0.1, Vec::new());
        let shapes = h.frame(&mut space, &view, canvas(), 0.2, Vec::new());
        let edited: Vec<_> = texts(&shapes)
            .into_iter()
            .filter(|t| t.galley.text() == body)
            .collect();
        assert_eq!(edited.len(), 1, "only the editor draws the body while editing");
        let edited = edited[0];
        assert!(
            (edited.pos - painted.pos).length() < 0.01,
            "{:?} vs {:?}",
            edited.pos,
            painted.pos
        );
        let rows = |t: &egui::epaint::TextShape| {
            t.galley
                .rows
                .iter()
                .map(|r| (r.min_y(), r.char_count_including_newline().0))
                .collect::<Vec<_>>()
        };
        let (a, b) = (rows(painted), rows(edited));
        assert_eq!(a.len(), b.len(), "{a:?} vs {b:?}");
        assert!(a.len() > 3, "{a:?}");
        for ((ya, ca), (yb, cb)) in a.iter().zip(&b) {
            assert!((ya - yb).abs() < 0.01, "{a:?} vs {b:?}");
            assert_eq!(ca, cb);
        }
        let format = |t: &egui::epaint::TextShape| t.galley.job.sections[0].format.clone();
        assert_eq!(format(painted).font_id, format(edited).font_id);
        assert_eq!(format(painted).line_height, format(edited).line_height);
        assert_eq!(painted.galley.job.wrap.max_width, edited.galley.job.wrap.max_width);
    }

    #[test]
    fn source_card_edit_handoff_keeps_body_rows() {
        let rel = "Topic/Spring embedder.md";
        let view = crate::space::test_support::research_view();
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        assert!(space.navigate_now(&view, NavigationTarget::new(NavigationKind::Note, rel)));
        space.prepare(&view, canvas(), 0.0);
        let t = space.frames.frame("Topic");
        let f = space.frames.frame(&space.camera.focus);
        space.camera.zoom *= 2.0 / space.camera.px_per_local(f, t);
        space.prepare(&view, canvas(), 0.0);
        let index = index_of(&view);
        let note = &index.notes[rel];
        let body = &note.text[note.body_start..];
        let card = space.card_screen_rect(rel).unwrap();
        // The body ends 33 local units above the bottom padding.
        let bottom = card.max.y - (CARD_PAD as f32 + sources::FOOTER_LOCAL as f32) * 2.0;

        let mut h = Headless::new();
        let find = |shapes: Vec<(egui::Rect, egui::epaint::Shape)>| {
            let found: Vec<_> = shapes
                .into_iter()
                .filter_map(|(clip, s)| match s {
                    egui::epaint::Shape::Text(t) if t.galley.text() == body => Some((clip, t)),
                    _ => None,
                })
                .collect();
            assert_eq!(found.len(), 1, "the body is drawn once");
            found.into_iter().next().unwrap()
        };
        let (painted_clip, painted) = find(h.clipped_frame(&mut space, &view, canvas(), 0.0));
        assert!((painted_clip.max.y - bottom).abs() < 0.01, "{painted_clip:?} vs {bottom}");

        space.request_edit(&index, rel, crate::space::interact::EditCursor::End);
        assert_eq!(space.editing(), Some(rel));
        h.clipped_frame(&mut space, &view, canvas(), 0.1);
        let (edited_clip, edited) = find(h.clipped_frame(&mut space, &view, canvas(), 0.2));
        assert!((edited_clip.max.y - bottom).abs() < 0.01, "{edited_clip:?} vs {bottom}");
        assert!((edited.pos - painted.pos).length() < 0.01, "{:?} vs {:?}", edited.pos, painted.pos);
        let rows = |t: &egui::epaint::TextShape| {
            t.galley
                .rows
                .iter()
                .map(|r| (r.min_y(), r.char_count_including_newline().0))
                .collect::<Vec<_>>()
        };
        let (a, b) = (rows(&painted), rows(&edited));
        assert_eq!(a.len(), b.len(), "{a:?} vs {b:?}");
        assert!(a.len() > 3, "{a:?}");
        for ((ya, ca), (yb, cb)) in a.iter().zip(&b) {
            assert!((ya - yb).abs() < 0.01, "{a:?} vs {b:?}");
            assert_eq!(ca, cb);
        }
        let format = |t: &egui::epaint::TextShape| t.galley.job.sections[0].format.clone();
        assert_eq!(format(&painted).font_id, format(&edited).font_id);
        assert_eq!(format(&painted).line_height, format(&edited).line_height);
        assert_eq!(painted.galley.job.wrap.max_width, edited.galley.job.wrap.max_width);
    }

    #[test]
    fn quantize_floor_ceiling_and_steps() {
        assert_eq!(quantize_pt(5.9), None);
        assert_eq!(quantize_pt(f32::NAN), None);
        assert_eq!(quantize_pt(f32::INFINITY), None);
        // Octaves land exactly; a size between steps snaps to the nearer one.
        assert_eq!(quantize_pt(16.0), Some(16.0));
        assert_eq!(quantize_pt(8.0), Some(8.0));
        let q = quantize_pt(14.0).unwrap();
        assert!((q - 14.0).abs() / 14.0 < 0.03, "{q}");
        // MAX_ZOOM never clamps Display text.
        let display = DISPLAY_PT * MAX_ZOOM as f32;
        assert!(quantize_pt(display).unwrap() < TEXT_CEIL_PT, "{display}");
        assert_eq!(quantize_pt(10_000.0), Some(TEXT_CEIL_PT));
    }
}
