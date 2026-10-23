//! Folder frame chrome and the breadcrumb.
//!
//! Every non-root folder draws a rounded region behind its cards, with its
//! name in the header band. Frames are the quietest layer (UI-SPEC Color):
//! a tinted ground, a hairline outline that follows the folder frame
//! ladder, and the folder's name. They are painted before the edges and
//! the cards. The breadcrumb names the camera's focus path in the Phase 2
//! title slot.

use eframe::egui;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Stroke, StrokeKind, vec2};

use super::FRAME_FILL;
use super::cards::{BODY_PT, DISPLAY_PT, quantize_pt};
use super::frames::{FRAME_PAD, FolderFrame, HEADER_BAND};
use super::pick::Drawn;

/// The hint inside a folder with no cards and no subfolders (UI-SPEC
/// Copywriting).
pub const COPY_EMPTY_FOLDER: &str = "Empty folder. Double-click here to add a note.";

/// A breadcrumb segment longer than this many characters is cut with `…`.
pub const CRUMB_MAX_CHARS: usize = 24;
/// Between breadcrumb segments, in FAINT.
pub const CRUMB_SEPARATOR: &str = " › ";
/// Breadcrumb segments and separators, in points.
pub const CRUMB_PT: f32 = 14.0;
/// The one segment that stands for the collapsed middle of a long path.
pub const CRUMB_COLLAPSED: &str = "…";

/// The frame's corner radius in local units; on screen it is clamped to
/// [FRAME_RADIUS_MIN_PX, FRAME_RADIUS_MAX_PX].
pub const FRAME_RADIUS: f32 = 16.0;
pub const FRAME_RADIUS_MIN_PX: f32 = 2.0;
pub const FRAME_RADIUS_MAX_PX: f32 = 16.0;
/// The folder name's left inset inside the header band, in local units.
pub const HEADER_INSET: f32 = 16.0;
/// A frame shorter than this on screen draws its fill and outline only.
pub const FRAME_LOD_PX: f32 = 48.0;

/// The folder frame ladder (UI-SPEC Color).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameState {
    Idle,
    HeaderHover,
    /// Selected, or being dragged by its header.
    Selected,
}

fn outline(state: FrameState) -> Stroke {
    match state {
        FrameState::Idle => Stroke::new(1.0, crate::RULE_LINE),
        FrameState::HeaderHover => Stroke::new(1.2, crate::MUTED),
        FrameState::Selected => Stroke::new(1.6, crate::INK),
    }
}

/// The last path component of a folder rel: the name its header shows.
pub fn folder_name(rel: &str) -> &str {
    rel.rsplit('/').next().unwrap_or(rel)
}

/// The fill of a frame at `depth`: FRAME_FILL at odd depths, PAPER at even
/// ones, so a subfolder always reads against its parent.
pub fn frame_fill(depth: usize) -> egui::Color32 {
    if depth % 2 == 1 { FRAME_FILL } else { crate::PAPER }
}

/// The header band of a frame drawn at `r` with `ppl` px per local unit.
pub fn header_rect(r: egui::Rect, ppl: f32) -> egui::Rect {
    let band = (HEADER_BAND as f32 * ppl).min(r.height());
    egui::Rect::from_min_size(r.min, vec2(r.width(), band))
}

/// One folder's frame from its `Item::Frame` entry `d`: the rounded fill
/// by depth and the outline by state; from FRAME_LOD_PX tall, the folder
/// name in the header band (`quantize_pt(DISPLAY_PT × px per local)`, title
/// family, one row with an ellipsis), the separator under it, and the
/// empty-folder hint in a folder with no cards and no subfolders. Text
/// under the floor is never drawn.
pub fn paint_frame(painter: &egui::Painter, d: &Drawn, frame: &FolderFrame, state: FrameState) {
    let r = d.rect;
    let ppl = d.px_per_local;
    let radius = (FRAME_RADIUS * ppl).clamp(FRAME_RADIUS_MIN_PX, FRAME_RADIUS_MAX_PX);
    painter.rect(r, radius, frame_fill(d.depth), outline(state), StrokeKind::Inside);
    if r.height() < FRAME_LOD_PX {
        return;
    }

    let header = header_rect(r, ppl);
    painter.hline(
        r.x_range().shrink(radius.min(r.width() / 2.0)),
        header.max.y,
        Stroke::new(1.0, crate::RULE_LINE),
    );
    if !frame.has_cards && frame.children.is_empty() {
        paint_empty_hint(painter, r, ppl);
    }
    let inset = HEADER_INSET * ppl;
    let max_width = r.width() - 2.0 * inset;
    if max_width <= 0.0 {
        return;
    }
    let Some(q) = quantize_pt(DISPLAY_PT * ppl) else {
        return;
    };
    let mut job = LayoutJob::single_section(
        folder_name(&frame.rel).to_owned(),
        TextFormat::simple(crate::title(q), crate::INK),
    );
    job.wrap = TextWrapping {
        max_width,
        max_rows: 1,
        break_anywhere: true,
        overflow_character: Some('…'),
    };
    let galley = painter.layout_job(job);
    let at = egui::pos2(
        header.min.x + inset,
        header.center().y - galley.size().y / 2.0,
    );
    painter
        .with_clip_rect(header.intersect(painter.clip_rect()))
        .galley(at, galley, crate::INK);
}

/// A frame's content area on screen: inside the padding, below the header.
pub fn content_rect(r: egui::Rect, ppl: f32) -> egui::Rect {
    let pad = FRAME_PAD as f32 * ppl;
    let top = (FRAME_PAD + HEADER_BAND) as f32 * ppl;
    egui::Rect::from_min_max(r.min + vec2(pad, top), r.max - vec2(pad, pad))
}

/// The empty-folder hint, Body 14 base in FAINT, centred in the content.
fn paint_empty_hint(painter: &egui::Painter, r: egui::Rect, ppl: f32) {
    let Some(q) = quantize_pt(BODY_PT * ppl) else {
        return;
    };
    let content = content_rect(r, ppl);
    if !content.is_positive() {
        return;
    }
    painter.with_clip_rect(content.intersect(painter.clip_rect())).text(
        content.center(),
        egui::Align2::CENTER_CENTER,
        COPY_EMPTY_FOLDER,
        egui::FontId::proportional(q),
        crate::FAINT,
    );
}

/// One breadcrumb segment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crumb {
    pub label: String,
    /// The folder a click flies to (`""` the vault root); `None` for the
    /// collapsed middle.
    pub target: Option<String>,
    /// The full name of a cut segment, or the hidden path of the collapsed one.
    pub tooltip: Option<String>,
    /// The camera's focus folder.
    pub current: bool,
}

/// `name` cut to CRUMB_MAX_CHARS characters (the last one `…`), and the
/// full name when it was cut.
fn cut_name(name: &str) -> (String, Option<String>) {
    if name.chars().count() <= CRUMB_MAX_CHARS {
        return (name.to_owned(), None);
    }
    let mut label: String = name.chars().take(CRUMB_MAX_CHARS - 1).collect();
    label.push('…');
    (label, Some(name.to_owned()))
}

/// The breadcrumb for a camera focused on `focus` in the vault folder named
/// `vault_name`: the vault, then each folder from the root down to the
/// focus, the last one current. Segments over CRUMB_MAX_CHARS are cut. When
/// the row (labels and separators by `measure`) is wider than `max_width`,
/// the middle segments nearest the vault collapse, as few as needed, into
/// one `…` segment whose tooltip lists them; the vault and the current
/// segment always stay.
pub fn breadcrumb_segments(
    vault_name: &str,
    focus: &str,
    max_width: f32,
    measure: &dyn Fn(&str) -> f32,
) -> Vec<Crumb> {
    let mut path: Vec<(&str, String)> = vec![(vault_name, String::new())];
    let mut rel = String::new();
    for part in focus.split('/').filter(|p| !p.is_empty()) {
        rel = if rel.is_empty() {
            part.to_owned()
        } else {
            format!("{rel}/{part}")
        };
        path.push((part, rel.clone()));
    }
    let last = path.len() - 1;
    let full: Vec<Crumb> = path
        .iter()
        .enumerate()
        .map(|(i, (name, target))| {
            let (label, tooltip) = cut_name(name);
            Crumb {
                label,
                target: Some(target.clone()),
                tooltip,
                current: i == last,
            }
        })
        .collect();
    let width = |crumbs: &[Crumb]| {
        let labels: f32 = crumbs.iter().map(|c| measure(&c.label)).sum();
        labels + measure(CRUMB_SEPARATOR) * crumbs.len().saturating_sub(1) as f32
    };
    if full.len() <= 2 || width(&full) <= max_width {
        return full;
    }
    let mut collapsed = full.clone();
    for k in 1..=full.len() - 2 {
        let hidden: Vec<&str> = path[1..=k].iter().map(|(name, _)| *name).collect();
        collapsed = vec![full[0].clone()];
        collapsed.push(Crumb {
            label: CRUMB_COLLAPSED.to_owned(),
            target: None,
            tooltip: Some(hidden.join(CRUMB_SEPARATOR)),
            current: false,
        });
        collapsed.extend(full[k + 1..].iter().cloned());
        if width(&collapsed) <= max_width {
            break;
        }
    }
    collapsed
}

/// The breadcrumb row at `rect`, over the canvas in its own foreground
/// layer (so canvas gestures never see its clicks): 14 pt text buttons,
/// the current segment INK, the others MUTED and underlined on hover,
/// FAINT separators, tooltips on cut segments. Returns the target of a
/// clicked segment.
pub fn show_breadcrumb(ui: &mut egui::Ui, rect: egui::Rect, crumbs: &[Crumb]) -> Option<String> {
    let mut clicked = None;
    egui::Area::new(egui::Id::new("space-breadcrumb"))
        .order(egui::Order::Foreground)
        .movable(false)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            ui.set_max_width(rect.width());
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            ui.horizontal(|ui| {
                for (i, crumb) in crumbs.iter().enumerate() {
                    if i > 0 {
                        let sep = egui::RichText::new(CRUMB_SEPARATOR).size(CRUMB_PT).color(crate::FAINT);
                        ui.add(egui::Label::new(sep).selectable(false));
                    }
                    let color = if crumb.current { crate::INK } else { crate::MUTED };
                    let text = egui::RichText::new(&crumb.label).size(CRUMB_PT).color(color);
                    let mut response = ui.add(
                        egui::Label::new(text)
                            .selectable(false)
                            .wrap_mode(egui::TextWrapMode::Extend)
                            .sense(egui::Sense::click()),
                    );
                    if crumb.target.is_some() && response.hovered() {
                        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                        if !crumb.current {
                            let r = response.rect;
                            ui.painter().hline(r.x_range(), r.max.y - 1.0, Stroke::new(1.0, crate::MUTED));
                        }
                    }
                    if let Some(tooltip) = &crumb.tooltip {
                        response = response.on_hover_text(tooltip);
                    }
                    if response.clicked() && crumb.target.is_some() {
                        clicked.clone_from(&crumb.target);
                    }
                }
            });
        });
    clicked
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::Space;
    use crate::space::camera::Camera;
    use crate::space::pick::Item;
    use crate::space::test_support::{Headless, canvas, view_of};
    use crate::vault_host::VaultView;
    use glam::DVec2;

    /// Folder A holding Alpha and Beta side by side.
    fn small_a() -> VaultView {
        view_of(
            &["A"],
            vec![
                ("A/Alpha.md", "---\nx: 0\ny: 0\n---\nAlpha\n"),
                ("A/Beta.md", "---\nx: 300\ny: 0\n---\nBeta\n"),
            ],
        )
    }

    /// A space whose camera shows folder `rel` of `view` with its frame
    /// `tall` px tall, centred.
    fn frame_at(view: VaultView, rel: &str, tall: f64) -> (Space, VaultView) {
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        let b = space.frames.get(rel).expect("a frame").bounds;
        let mut camera = Camera::fit_folder(&space.frames, rel, canvas(), 0.9);
        camera.zoom = tall / b.h;
        camera.center = DVec2::new(b.x + b.w / 2.0, b.y + b.h / 2.0);
        space.camera = camera;
        (space, view)
    }

    fn texts(shapes: &[egui::epaint::Shape]) -> Vec<(&egui::epaint::TextShape, egui::Rect)> {
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::epaint::Shape::Text(t) => Some((t, t.galley.rect.translate(t.pos.to_vec2()))),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn frames_paint_fill_outline_and_header_name() {
        let (mut space, view) = frame_at(small_a(), "A", 600.0);
        let mut h = Headless::new();
        let shapes = h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        let a = space.frames.screen_rect(&space.camera, "A", canvas()).unwrap();
        assert!((a.height() - 600.0).abs() < 1e-2, "{a:?}");
        let frame = shapes
            .iter()
            .find_map(|s| match s {
                egui::epaint::Shape::Rect(r) if (r.rect.min - a.min).length() < 1e-2 => Some(r),
                _ => None,
            })
            .expect("A's frame is painted");
        assert_eq!(frame.fill, FRAME_FILL);
        assert_eq!(frame.stroke, Stroke::new(1.0, crate::RULE_LINE));
        assert!((frame.rect.max - a.max).length() < 1e-2);
        let ppl = (600.0 / space.frames.get("A").unwrap().bounds.h) as f32;
        let band = egui::Rect::from_min_size(a.min, vec2(a.width(), HEADER_BAND as f32 * ppl));
        let (name, rect) = texts(&shapes)
            .into_iter()
            .find(|(t, _)| t.galley.text() == "A")
            .expect("the header names the folder");
        assert!(band.contains_rect(rect), "{rect:?} not in {band:?}");
        assert_eq!(name.galley.job.sections[0].format.font_id, crate::title(quantize_pt(DISPLAY_PT * ppl).unwrap()));
        assert!((rect.min.x - (a.min.x + HEADER_INSET * ppl)).abs() < 1.0, "{rect:?}");
    }

    /// The painted rect shape at `r` (within 1e-2 px).
    fn rect_at(shapes: &[egui::epaint::Shape], r: egui::Rect) -> Option<&egui::epaint::RectShape> {
        shapes.iter().find_map(|s| match s {
            egui::epaint::Shape::Rect(shape)
                if (shape.rect.min - r.min).length() < 1e-2 && (shape.rect.max - r.max).length() < 1e-2 =>
            {
                Some(shape)
            }
            _ => None,
        })
    }

    #[test]
    fn frame_fills_alternate_by_depth() {
        let view = crate::space::test_support::nested_view();
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        space.camera = Camera::fit_folder(&space.frames, "A/B", canvas(), 0.9);
        let shapes = Headless::new().frame(&mut space, &view, canvas(), 0.0, Vec::new());
        for (rel, depth, fill) in [
            ("A", 1, FRAME_FILL),
            ("A/B", 2, crate::PAPER),
            ("A/B/C", 3, FRAME_FILL),
        ] {
            assert_eq!(space.frames.get(rel).unwrap().depth, depth);
            let r = space.frames.screen_rect(&space.camera, rel, canvas()).unwrap();
            let shape = rect_at(&shapes, r).unwrap_or_else(|| panic!("{rel}'s frame is not painted"));
            assert_eq!(shape.fill, fill, "{rel}");
            assert_eq!(frame_fill(depth), fill);
        }
        // The root has no frame, and Folder.md notes are no cards, at any view.
        let root = space.frames.screen_rect(&space.camera, "", canvas()).unwrap();
        assert!(rect_at(&shapes, root).is_none());
        let root_fit = Camera::fit_folder(&space.frames, "", canvas(), 0.9);
        for camera in [space.camera.clone(), root_fit] {
            space.camera = camera;
            space.prepare(&view, canvas(), 0.0);
            assert!(!space.items.iter().any(|d| d.item == Item::Frame { folder: String::new() }));
            for rel in ["A/B/B.md", "Topic/Topic.md"] {
                assert!(space.card_screen_rect(rel).is_none(), "{rel} drawn as a card");
            }
        }
        // The fit-to-root view does draw Topic's frame (so Topic.md was in view).
        assert!(space.items.iter().any(|d| d.item == Item::Frame { folder: "Topic".into() }));
    }

    #[test]
    fn frame_lod_drops_header_text_below_48_px() {
        let in_frame = |space: &Space, shapes: &[egui::epaint::Shape]| {
            let r = space.frames.screen_rect(&space.camera, "A", canvas()).unwrap();
            texts(shapes).into_iter().filter(|(_, t)| r.intersects(*t)).count()
        };
        // 40 px tall: fill and outline only.
        let (mut space, view) = frame_at(small_a(), "A", 40.0);
        let shapes = Headless::new().frame(&mut space, &view, canvas(), 0.0, Vec::new());
        let r = space.frames.screen_rect(&space.camera, "A", canvas()).unwrap();
        assert!((r.height() - 40.0).abs() < 1e-2);
        let shape = rect_at(&shapes, r).expect("the frame is filled");
        assert_eq!((shape.fill, shape.stroke), (FRAME_FILL, Stroke::new(1.0, crate::RULE_LINE)));
        assert_eq!(in_frame(&space, &shapes), 0);
        let hlines = shapes
            .iter()
            .filter(|s| matches!(s, egui::epaint::Shape::LineSegment { stroke, .. } if stroke.color == crate::RULE_LINE))
            .count();
        assert_eq!(hlines, 0, "no header separator below 48 px");

        // 60 px tall: the header is drawn, but its name would be under 6 pt.
        let (mut space, view) = frame_at(small_a(), "A", 60.0);
        let ppl = (60.0 / space.frames.get("A").unwrap().bounds.h) as f32;
        assert!(DISPLAY_PT * ppl < crate::space::cards::TEXT_FLOOR_PT);
        let shapes = Headless::new().frame(&mut space, &view, canvas(), 0.0, Vec::new());
        assert!(!texts(&shapes).iter().any(|(t, _)| t.galley.text() == "A"));

        // A long name is cut to one row with an ellipsis inside the band.
        let long = "A folder whose name runs on far past the width of its own frame";
        let view = view_of(&[long], vec![(&format!("{long}/Note.md"), "---\nx: 0\ny: 0\n---\nNote\n")]);
        let (mut space, view) = frame_at(view, long, 400.0);
        let shapes = Headless::new().frame(&mut space, &view, canvas(), 0.0, Vec::new());
        let r = space.frames.screen_rect(&space.camera, long, canvas()).unwrap();
        let (name, rect) = texts(&shapes)
            .into_iter()
            .find(|(t, _)| t.galley.text() == long)
            .expect("the header names the folder");
        assert_eq!(name.galley.rows.len(), 1);
        assert_eq!(name.galley.rows[0].glyphs.last().map(|g| g.chr), Some('…'));
        assert!(rect.max.x <= r.max.x, "{rect:?} past {r:?}");
    }

    #[test]
    fn breadcrumb_lists_vault_then_folders_to_the_focus() {
        let wide = |_: &str| 10.0;
        let crumbs = breadcrumb_segments("nested-vault", "A/B/C", 1000.0, &wide);
        let labels: Vec<&str> = crumbs.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["nested-vault", "A", "B", "C"]);
        let targets: Vec<Option<&str>> = crumbs.iter().map(|c| c.target.as_deref()).collect();
        assert_eq!(targets, [Some(""), Some("A"), Some("A/B"), Some("A/B/C")]);
        let current: Vec<bool> = crumbs.iter().map(|c| c.current).collect();
        assert_eq!(current, [false, false, false, true]);
        assert!(crumbs.iter().all(|c| c.tooltip.is_none()));

        let root = breadcrumb_segments("nested-vault", "", 1000.0, &wide);
        assert_eq!(
            root,
            vec![Crumb {
                label: "nested-vault".into(),
                target: Some(String::new()),
                tooltip: None,
                current: true,
            }]
        );
    }

    #[test]
    fn breadcrumb_cuts_long_segments_and_collapses_the_middle() {
        let long = "abcdefghij".repeat(4);
        assert_eq!(long.chars().count(), 40);
        let wide = |_: &str| 10.0;
        let crumbs = breadcrumb_segments("vault", &format!("A/{long}"), 1000.0, &wide);
        let cut = &crumbs[2];
        assert_eq!(cut.label.chars().count(), 24);
        assert_eq!(cut.label, format!("{}…", &long[..23]));
        assert_eq!(cut.tooltip.as_deref(), Some(long.as_str()));
        assert_eq!(cut.target.as_deref(), Some(format!("A/{long}").as_str()));
        // Exactly 24 characters stay whole.
        let twenty_four = &long[..24];
        let crumbs = breadcrumb_segments("vault", twenty_four, 1000.0, &wide);
        assert_eq!((crumbs[1].label.as_str(), crumbs[1].tooltip.as_deref()), (twenty_four, None));

        // 8 px per character: the full row is far wider than 200 px.
        let measure = |t: &str| 8.0 * t.chars().count() as f32;
        let focus = "Research/Reading notes/Papers/2026/October/Spatial memory";
        let full = breadcrumb_segments("My vault", focus, f32::INFINITY, &measure);
        assert_eq!(full.len(), 7);
        let row = |crumbs: &[Crumb]| {
            crumbs.iter().map(|c| measure(&c.label)).sum::<f32>()
                + measure(CRUMB_SEPARATOR) * (crumbs.len() - 1) as f32
        };
        assert!(row(&full) > 320.0);
        let crumbs = breadcrumb_segments("My vault", focus, 320.0, &measure);
        assert!(row(&crumbs) <= 320.0, "{crumbs:?}");
        assert_eq!(crumbs.len(), 4, "October still fits: {crumbs:?}");
        assert_eq!(crumbs.first(), full.first());
        assert_eq!(crumbs.last(), full.last());
        assert!(crumbs.last().unwrap().current);
        let middle: Vec<&Crumb> = crumbs.iter().filter(|c| c.label == CRUMB_COLLAPSED).collect();
        assert_eq!(middle.len(), 1);
        assert_eq!(crumbs[1].label, CRUMB_COLLAPSED);
        assert_eq!(crumbs[1].target, None);
        // The tooltip lists exactly the hidden folders, in order.
        let shown: Vec<&str> = crumbs[2..].iter().map(|c| c.label.as_str()).collect();
        let parts: Vec<&str> = focus.split('/').collect();
        let hidden = &parts[..parts.len() - shown.len()];
        assert_eq!(crumbs[1].tooltip.as_deref(), Some(hidden.join(" › ").as_str()));
        assert_eq!(shown, parts[parts.len() - shown.len()..]);
        // Far too narrow: only the vault, the collapsed middle and the current.
        let tight = breadcrumb_segments("My vault", focus, 10.0, &measure);
        let labels: Vec<&str> = tight.iter().map(|c| c.label.as_str()).collect();
        assert_eq!(labels, ["My vault", "…", "Spatial memory"]);
        assert_eq!(tight[1].tooltip.as_deref(), Some(parts[..5].join(" › ").as_str()));
    }

    #[test]
    fn header_rect_and_content_rect_follow_the_local_bands() {
        let r = egui::Rect::from_min_size(egui::pos2(10.0, 20.0), vec2(500.0, 400.0));
        let header = header_rect(r, 0.5);
        assert_eq!(header, egui::Rect::from_min_size(r.min, vec2(500.0, 32.0)));
        let content = content_rect(r, 0.5);
        assert_eq!(content.min, r.min + vec2(24.0, 56.0));
        assert_eq!(content.max, r.max - vec2(24.0, 24.0));
    }
}
