//! Source cards: notes research brought in, drawn so they read as what they
//! are (UI-SPEC "What counts as a source card").
//!
//! A note is a source card when `tapestry_source_meta::read` gives a record;
//! it is suggested while `suggested` is true and kept otherwise. The record
//! is read once per snapshot (never per frame), behind a cheap text
//! prefilter (research Pattern 5). Suggested cards are drawn quieter than
//! the user's notes: a dashed outline and a `Suggested` footer.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::sync::Arc;

use eframe::egui;
use egui::{FontId, Pos2, Rect, Shape, Stroke, pos2};
use tapestry_source_meta::SourceMeta;
use tapestry_vault::VaultIndex;
use tapestry_vault::blocks::BlockKind;
use tapestry_vault::index::NoteMeta;

use super::cards::{self, LABEL_PT};
use super::edges::{self, Scene};
use super::pick::{CARD_PAD, Drawn, Lod};

/// The footer block of a source card, in local units: an 8 gap above the
/// RULE_LINE hairline (inset 12 both sides), a 4 gap, then the 20 row. The
/// body of a source card ends FOOTER_LOCAL above the bottom padding.
pub const FOOTER_GAP: f64 = 8.0;
pub const FOOTER_HAIRLINE_INSET: f64 = 12.0;
pub const FOOTER_ROW_GAP: f64 = 4.0;
pub const FOOTER_ROW: f64 = 20.0;
pub const FOOTER_LOCAL: f64 = 33.0;
const _: () = assert!(FOOTER_GAP + 1.0 + FOOTER_ROW_GAP + FOOTER_ROW == FOOTER_LOCAL);
/// The dashed outline and the dashed provenance edge, in screen px.
pub const DASH: f32 = 6.0;
pub const DASH_GAP: f32 = 4.0;
/// Footer buttons are drawn and clickable from this quantized size.
pub const BUTTON_MIN_PT: f32 = 9.0;
/// The gap between `Keep` and `Dismiss`, in local units.
const BUTTON_GAP: f64 = 8.0;
/// Hit padding around a footer button, in screen px.
const BUTTON_HIT_PAD: f32 = 4.0;

pub const COPY_SUGGESTED: &str = "Suggested";
pub const COPY_KEEP: &str = "Keep";
pub const COPY_DISMISS: &str = "Dismiss";
pub const COPY_OPEN_LINK: &str = "Open link";

/// How a card is drawn: a normal note, or a suggested or kept source card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardLook {
    Note,
    Suggested,
    Kept,
}

impl CardLook {
    pub fn is_source(self) -> bool {
        self != CardLook::Note
    }

    /// How far above the bottom padding the body ends, in local units.
    pub fn footer_local(self) -> f64 {
        if self.is_source() { FOOTER_LOCAL } else { 0.0 }
    }
}

/// The source cards of one snapshot, by rel.
#[derive(Default)]
pub struct SourceCache {
    /// The index the cards were read from (held, so a new snapshot is told
    /// apart by pointer without address reuse).
    index: Option<Arc<VaultIndex>>,
    cards: BTreeMap<String, SourceMeta>,
    /// The source key of every card.
    keys: HashSet<String>,
    /// Every note rel of the snapshot, lowercased (APFS and NTFS compare
    /// names without case), so a research batch checks a rel in O(1).
    rels_lower: HashSet<String>,
    /// How many times the cache was rebuilt (tests).
    builds: usize,
}

impl SourceCache {
    /// Reads every source card of `index`, unless this is the index the
    /// cache already holds.
    pub fn refresh(&mut self, index: &Arc<VaultIndex>) {
        if self.index.as_ref().is_some_and(|seen| Arc::ptr_eq(seen, index)) {
            return;
        }
        self.cards = index
            .notes
            .values()
            .filter(|n| n.text.contains("source:"))
            .filter_map(|n| Some((n.rel.clone(), tapestry_source_meta::read(&n.text)?)))
            .collect();
        self.keys = self.cards.values().map(tapestry_source_meta::source_key).collect();
        self.rels_lower = index.notes.keys().map(|rel| rel.to_lowercase()).collect();
        self.index = Some(index.clone());
        self.builds += 1;
    }

    pub fn get(&self, rel: &str) -> Option<&SourceMeta> {
        self.cards.get(rel)
    }

    pub fn look(&self, rel: &str) -> CardLook {
        match self.cards.get(rel) {
            Some(meta) if meta.suggested => CardLook::Suggested,
            Some(_) => CardLook::Kept,
            None => CardLook::Note,
        }
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &SourceMeta)> {
        self.cards.iter()
    }

    /// The source keys of every card in the snapshot.
    pub fn keys(&self) -> &HashSet<String> {
        &self.keys
    }

    /// Every note rel of the snapshot, lowercased.
    pub fn rels_lower(&self) -> &HashSet<String> {
        &self.rels_lower
    }
}

/// A dashed rounded outline just inside `rect`, as a stroke of `stroke`
/// with StrokeKind::Inside would sit.
pub fn dashed_outline(rect: Rect, radius: f32, stroke: Stroke) -> Vec<Shape> {
    let mut points = Vec::new();
    egui::epaint::tessellator::path::rounded_rectangle(
        &mut points,
        rect.shrink(stroke.width / 2.0),
        radius.into(),
    );
    if let Some(first) = points.first().copied() {
        points.push(first);
    }
    Shape::dashed_line(&points, stroke, DASH, DASH_GAP)
}

/// One provenance edge this frame: from the prompting note to `card`.
#[derive(Debug, Clone, PartialEq)]
pub struct ProvenanceGeom {
    pub card: String,
    pub points: [Pos2; 4],
    /// Dashed while the card is suggested.
    pub dashed: bool,
    /// The filled LINK dot, on a kept card's anchored row.
    pub dot: Option<Pos2>,
    pub width: f32,
    pub alpha: f32,
}

/// Every source card's provenance edge whose `prompted-by` resolves to a
/// note and whose curve reaches the canvas. Never part of the connection
/// list: nothing picks, hovers or edits these.
pub fn build_provenance(scene: &Scene, sources: &SourceCache, index: &VaultIndex) -> Vec<ProvenanceGeom> {
    let mut out = Vec::new();
    for (rel, meta) in sources.iter() {
        let (path, id) = tapestry_source_meta::prompted_target(&meta.prompted_by);
        let Some(from) = index.notes.get(path) else {
            continue;
        };
        if from.rel == *rel || !index.notes.contains_key(rel) {
            continue;
        }
        // A kept card leaves from its anchored line; a suggested one from
        // the prompting card's side.
        let line = match (meta.suggested, id) {
            (false, Some(id)) => from
                .blocks
                .iter()
                .find(|b| b.id.eq_ignore_ascii_case(id))
                .map(|b| b.line),
            _ => None,
        };
        let Some(ends) = edges::provenance_ends(scene, path, line, rel) else {
            continue;
        };
        let (width, alpha) = if ends.tiny {
            (edges::FAINT_PX, edges::FAINT_ALPHA)
        } else {
            (edges::IDLE_PX, 1.0)
        };
        out.push(ProvenanceGeom {
            card: rel.clone(),
            points: ends.points,
            dashed: meta.suggested,
            dot: (!meta.suggested && ends.row_attached).then_some(ends.points[0]),
            width,
            alpha,
        });
    }
    out
}

/// The curves of `geoms`: dashed ones flattened and cut DASH on, DASH_GAP off.
pub fn provenance_shapes(geoms: &[ProvenanceGeom]) -> Vec<Shape> {
    let mut out = Vec::new();
    for g in geoms {
        let curve = edges::curve(g.points, g.width, g.alpha);
        if g.dashed {
            let stroke = Stroke::new(g.width, super::LINK.gamma_multiply(g.alpha));
            // An explicit tolerance: egui's default is 0 for a vertical curve.
            let points = curve.flatten(Some(0.1));
            out.extend(Shape::dashed_line(&points, stroke, DASH, DASH_GAP));
        } else {
            out.push(Shape::from(curve));
        }
    }
    out
}

/// A footer's text buttons.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FooterButton {
    Keep,
    Dismiss,
    OpenLink,
}

/// Where a painted footer's left text and buttons are, in screen px.
#[derive(Debug, Clone, PartialEq)]
pub struct SourceFooter {
    pub label: Rect,
    pub buttons: Vec<(FooterButton, Rect)>,
}

/// Provenance tooltip lines are cut to this many characters (with `…`).
pub const TOOLTIP_MAX_CHARS: usize = 80;
pub const COPY_PROMPTING_GONE: &str = "a note that was moved or deleted";

/// The shown name of a provider: the five research knows by their own
/// spelling, any other value as stored.
pub fn provider_name(provider: &str) -> &str {
    match provider {
        "openalex" => "OpenAlex",
        "arxiv" => "arXiv",
        "wikipedia" => "Wikipedia",
        "duckduckgo" => "DuckDuckGo",
        "tavily" => "Tavily",
        other => other,
    }
}

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The card's found time in UTC ms: `YYYY-MM-DDTHH:MM:SS`, with or without
/// a trailing `Z` and fractional seconds; `None` when unreadable.
pub fn found_ms(found: &str) -> Option<i64> {
    let found = found.trim();
    let found = found.strip_suffix('Z').unwrap_or(found);
    let found = match found.split_once('.') {
        Some((whole, frac)) if frac.bytes().all(|b| b.is_ascii_digit()) => whole,
        _ => found,
    };
    tapestry_vault::time::parse_created(found)
}

/// `(month abbreviation, day, hour, minute)` of `ms + offset_ms`.
fn local_parts(ms: i64, offset_ms: i64) -> (&'static str, u32, i64, i64) {
    let local = ms + offset_ms;
    let day = tapestry_research::clock::utc_day(local);
    let month: usize = day[5..7].parse().unwrap_or(1);
    let date: u32 = day[8..10].parse().unwrap_or(1);
    let minutes = local.rem_euclid(86_400_000) / 60_000;
    (MONTHS[(month.clamp(1, 12)) - 1], date, minutes / 60, minutes % 60)
}

/// The footer's left text: `Suggested`, or `{Provider} · {Mon D}` for a
/// kept card (the found time shifted by `offset_ms`; no date without one).
pub fn footer_label(meta: &SourceMeta, offset_ms: i64) -> String {
    if meta.suggested {
        return COPY_SUGGESTED.to_owned();
    }
    let name = provider_name(&meta.provider);
    match found_ms(&meta.found) {
        Some(ms) => {
            let (month, day, ..) = local_parts(ms, offset_ms);
            format!("{name} · {month} {day}")
        }
        None => name.to_owned(),
    }
}

/// The provenance tooltip: `Found by {Provider}`, then the search, the
/// prompting note, the found time and the URL, each cut at
/// TOOLTIP_MAX_CHARS. `None` for a prompting note that no longer resolves.
pub fn tooltip_lines(meta: &SourceMeta, prompting_title: Option<&str>, offset_ms: i64) -> Vec<String> {
    let mut lines = vec![format!("Found by {}", provider_name(&meta.provider))];
    if !meta.query.is_empty() {
        lines.push(format!("Search: “{}”", meta.query));
    }
    lines.push(format!("For: {}", prompting_title.unwrap_or(COPY_PROMPTING_GONE)));
    if let Some(ms) = found_ms(&meta.found) {
        let (month, day, hour, minute) = local_parts(ms, offset_ms);
        lines.push(format!("{month} {day}, {hour:02}:{minute:02}"));
    }
    if !meta.url.is_empty() {
        lines.push(meta.url.clone());
    }
    lines.iter().map(|l| cut(l, TOOLTIP_MAX_CHARS)).collect()
}

/// `text` cut to `max_chars` characters, the last being `…` when cut.
pub fn cut(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        return text.to_owned();
    }
    let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
    out.push('…');
    out
}

/// The card's URL when it is safe to open: an http or https scheme only.
pub fn openable_url(meta: &SourceMeta) -> Option<&str> {
    let url = meta.url.trim();
    let (scheme, rest) = url.split_once("://")?;
    let web = scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http");
    (web && !rest.is_empty()).then_some(url)
}

/// The footer of a source card at Full LOD: the RULE_LINE hairline, then
/// the row with the left text and, from BUTTON_MIN_PT, the buttons. `None`
/// when the footer text is under the text floor.
pub fn paint_footer(
    painter: &egui::Painter,
    d: &Drawn,
    meta: &SourceMeta,
    look: CardLook,
    hovered: Option<FooterButton>,
) -> Option<SourceFooter> {
    if d.lod != Lod::Full || !look.is_source() {
        return None;
    }
    let (r, ppl) = (d.rect, d.px_per_local as f64);
    let painter = painter.with_clip_rect(r.intersect(painter.clip_rect()));
    let bottom = r.max.y as f64 - CARD_PAD * ppl;
    let inset = (FOOTER_HAIRLINE_INSET * ppl) as f32;
    // The 1 px hairline, FOOTER_GAP below the body's end.
    let hairline = ((bottom - (FOOTER_LOCAL - FOOTER_GAP) * ppl) as f32).round() + 0.5;
    painter.line_segment(
        [pos2(r.min.x + inset, hairline), pos2(r.max.x - inset, hairline)],
        Stroke::new(1.0, crate::RULE_LINE),
    );
    let q = cards::quantize_pt(LABEL_PT * d.px_per_local)?;
    let pad = (CARD_PAD * ppl) as f32;
    let row_y = (bottom - FOOTER_ROW * ppl / 2.0) as f32;
    let place = |text: &str, color: egui::Color32, right: Option<f32>, underline: bool| {
        let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(q), color);
        let size = galley.size();
        let x = match right {
            Some(right) => right - size.x,
            None => r.min.x + pad,
        };
        let at = pos2(x, row_y - size.y / 2.0);
        painter.galley(at, galley, color);
        let rect = Rect::from_min_size(at, size);
        // A hovered button is underlined in its own colour (UI-SPEC).
        if underline {
            let y = (rect.max.y - 1.0).round() + 0.5;
            painter.line_segment([pos2(rect.min.x, y), pos2(rect.max.x, y)], Stroke::new(1.0, color));
        }
        rect
    };
    let label = place(&footer_label(meta, local_offset(meta)), crate::FAINT, None, false);
    let mut buttons = Vec::new();
    if q >= BUTTON_MIN_PT {
        let right = r.max.x - pad;
        let gap = (BUTTON_GAP * ppl) as f32;
        let lit = |b: FooterButton| hovered == Some(b);
        if look == CardLook::Suggested {
            let dismiss = place(COPY_DISMISS, crate::MUTED, Some(right), lit(FooterButton::Dismiss));
            let keep = place(COPY_KEEP, crate::INK, Some(dismiss.min.x - gap), lit(FooterButton::Keep));
            buttons.push((FooterButton::Keep, keep.expand(BUTTON_HIT_PAD)));
            buttons.push((FooterButton::Dismiss, dismiss.expand(BUTTON_HIT_PAD)));
        } else if openable_url(meta).is_some() {
            let open = place(COPY_OPEN_LINK, crate::MUTED, Some(right), lit(FooterButton::OpenLink));
            buttons.push((FooterButton::OpenLink, open.expand(BUTTON_HIT_PAD)));
        }
    }
    Some(SourceFooter { label, buttons })
}

/// The file line Keep anchors provenance on in the prompting note `note`,
/// for a card found by `query` (UI-SPEC Keep: which line; research A5):
/// - the remembered caret line of the note's last save, when `remembered`
///   holds the note's current hash and that line is in a paragraph or list
///   item;
/// - else the first line of the paragraph or list item holding the most
///   distinct query keywords (ties: the first);
/// - `None` when no paragraph or list item shares a keyword.
///
/// Headings, fences, comments and rules are never chosen.
pub fn keep_line(note: &NoteMeta, query: &str, remembered: Option<(u64, usize)>) -> Option<usize> {
    let blocks = tapestry_vault::blocks::segment(&note.text);
    let prose = |b: &&tapestry_vault::blocks::Block| {
        matches!(b.kind, BlockKind::Paragraph | BlockKind::ListItem) && !b.lines.is_empty()
    };
    if let Some((hash, line)) = remembered
        && hash == note.hash
        && blocks.iter().filter(prose).any(|b| b.lines.contains(&line))
    {
        return Some(line);
    }
    let wanted: BTreeSet<String> = tapestry_research::keywords(query, 16).into_iter().collect();
    if wanted.is_empty() {
        return None;
    }
    let lines: Vec<&str> = note.text.split('\n').collect();
    let mut best: Option<(usize, usize)> = None;
    for block in blocks.iter().filter(prose) {
        let text = lines
            .get(block.lines.clone())
            .map(|ls| ls.join("\n"))
            .unwrap_or_default();
        let words: BTreeSet<String> = tapestry_research::keywords(&text, usize::MAX).into_iter().collect();
        let score = wanted.intersection(&words).count();
        if score > 0 && best.is_none_or(|(top, _)| score > top) {
            best = Some((score, block.lines.start));
        }
    }
    best.map(|(_, line)| line)
}

/// The local time zone's offset at the card's found time (0 without one).
pub fn local_offset(meta: &SourceMeta) -> i64 {
    found_ms(&meta.found).map_or(0, tapestry_research::clock::local_offset_ms)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::test_support::{index_of, research_view};

    fn kept() -> SourceMeta {
        SourceMeta {
            provider: "openalex".into(),
            url: "https://openalex.org/W2100000001".into(),
            doi: None,
            openalex: Some("W2100000001".into()),
            arxiv: None,
            referenced_works: Vec::new(),
            query: "force directed graph drawing".into(),
            found: "2026-10-22T12:00:00Z".into(),
            prompted_by: "Topic/Graphs.md#^g1".into(),
            suggested: false,
        }
    }

    #[test]
    fn keep_line_picks_the_paragraph_with_most_query_words() {
        let view = research_view();
        let index = index_of(&view);
        let graphs = &index.notes["Topic/Graphs.md"];
        let line_of = |needle: &str| {
            graphs.text.split('\n').position(|l| l.contains(needle)).expect(needle)
        };
        let (g1, spring, heading) = (line_of("^g1"), line_of("A spring embedder"), line_of("# Graphs"));
        assert_eq!((g1, spring, heading), (8, 10, 6));
        // spring, embedder, graph, layout: four words in the spring paragraph,
        // two in the ^g1 one.
        assert_eq!(keep_line(graphs, "spring embedder graph layout", None), Some(spring));
        // graph, drawing: both in the ^g1 paragraph, one in the other.
        assert_eq!(keep_line(graphs, "graph drawing", None), Some(g1));
        // A tie goes to the first paragraph.
        assert_eq!(keep_line(graphs, "nodes", None), Some(g1));
        // No shared word: no anchor. Only the heading says "graphs".
        assert_eq!(keep_line(graphs, "quantum chromodynamics", None), None);
        assert_eq!(keep_line(graphs, "graphs", None), None, "a heading is never chosen");
        assert_eq!(keep_line(graphs, "", None), None);
        // The remembered caret line wins while the note is unchanged and the
        // line is prose; a stale hash or a heading falls back to the words.
        let fresh = Some((graphs.hash, spring));
        assert_eq!(keep_line(graphs, "graph drawing", fresh), Some(spring));
        assert_eq!(keep_line(graphs, "graph drawing", Some((graphs.hash ^ 1, spring))), Some(g1));
        assert_eq!(keep_line(graphs, "graph drawing", Some((graphs.hash, heading))), Some(g1));
        assert_eq!(keep_line(graphs, "graph drawing", Some((graphs.hash, 9))), Some(g1), "a blank line");
    }

    #[test]
    fn names_dates_and_tooltip_lines() {
        for (stored, shown) in [
            ("openalex", "OpenAlex"),
            ("arxiv", "arXiv"),
            ("wikipedia", "Wikipedia"),
            ("duckduckgo", "DuckDuckGo"),
            ("tavily", "Tavily"),
            ("zotero", "zotero"),
        ] {
            assert_eq!(provider_name(stored), shown);
        }
        let meta = kept();
        assert_eq!(footer_label(&meta, 0), "OpenAlex · Oct 22");
        assert_eq!(footer_label(&meta, 13 * 3_600_000), "OpenAlex · Oct 23");
        let suggested = SourceMeta { suggested: true, ..kept() };
        assert_eq!(footer_label(&suggested, 0), "Suggested");
        assert_eq!(
            tooltip_lines(&meta, Some("Graphs"), 0),
            [
                "Found by OpenAlex",
                "Search: “force directed graph drawing”",
                "For: Graphs",
                "Oct 22, 12:00",
                "https://openalex.org/W2100000001",
            ]
        );
        assert_eq!(tooltip_lines(&meta, None, 0)[2], "For: a note that was moved or deleted");
        assert_eq!(tooltip_lines(&meta, Some("Graphs"), -30 * 60_000)[3], "Oct 22, 11:30");
        // A missing or unreadable found drops the date, in the footer too.
        for found in ["", "yesterday"] {
            let undated = SourceMeta { found: found.into(), ..kept() };
            assert_eq!(footer_label(&undated, 0), "OpenAlex");
            let lines = tooltip_lines(&undated, Some("Graphs"), 0);
            assert_eq!(lines.len(), 4, "{lines:?}");
            assert!(!lines.iter().any(|l| l.contains("Oct")), "{lines:?}");
        }
        // Long lines are cut by characters, never inside a character.
        let query: String = "图é".repeat(60);
        assert_eq!(query.chars().count(), 120);
        let cut_query = cut(&query, TOOLTIP_MAX_CHARS);
        assert_eq!(cut_query.chars().count(), 80);
        assert!(cut_query.ends_with('…'));
        assert_eq!(cut_query.trim_end_matches('…'), query.chars().take(79).collect::<String>());
        let long = SourceMeta { query, ..kept() };
        let search = &tooltip_lines(&long, Some("Graphs"), 0)[1];
        assert_eq!(search.chars().count(), TOOLTIP_MAX_CHARS);
        assert!(search.starts_with("Search: “图é") && search.ends_with('…'), "{search}");
        assert_eq!(cut("short", 80), "short");
        assert_eq!(cut(&"x".repeat(80), 80), "x".repeat(80));
    }

    #[test]
    fn openable_url_is_http_only() {
        let with = |url: &str| SourceMeta { url: url.into(), ..kept() };
        for url in ["https://arxiv.org/abs/2310.01234", "http://example.org/a", "HTTPS://EXAMPLE.ORG"] {
            assert_eq!(openable_url(&with(url)), Some(url), "{url}");
        }
        for url in ["javascript:alert(1)", "file:///etc/passwd", "mailto:a@b.c", "", "https:", "ftp://x.org"] {
            assert_eq!(openable_url(&with(url)), None, "{url}");
        }
    }

    #[test]
    fn cache_reads_source_cards_once_per_snapshot() {
        let index = index_of(&research_view());
        let mut cache = SourceCache::default();
        cache.refresh(&index);
        let rels: Vec<&str> = cache.iter().map(|(rel, _)| rel.as_str()).collect();
        assert_eq!(
            rels,
            [
                "Topic/Force-directed graph drawing.md",
                "Topic/Graph drawing.md",
                "Topic/Spring embedder.md"
            ]
        );
        assert_eq!(cache.look("Topic/Spring embedder.md"), CardLook::Suggested);
        assert_eq!(cache.look("Topic/Graph drawing.md"), CardLook::Suggested);
        assert_eq!(cache.look("Topic/Force-directed graph drawing.md"), CardLook::Kept);
        assert_eq!(cache.look("Topic/Graphs.md"), CardLook::Note);
        assert!(cache.get("Topic/Graphs.md").is_none());
        assert_eq!(cache.get("Topic/Spring embedder.md").unwrap().provider, "arxiv");
        assert_eq!(cache.builds, 1);
        // The same snapshot again: nothing is read.
        cache.refresh(&index);
        assert_eq!(cache.builds, 1);
        // A new snapshot (a new Arc) is read again.
        cache.refresh(&index_of(&research_view()));
        assert_eq!(cache.builds, 2);
        assert_eq!(cache.iter().count(), 3);
    }
}
