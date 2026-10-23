//! Connections drawn as curves: from the exact row of the source line to
//! the target card, with the description on a pill at the midpoint.
//!
//! Geometry is rebuilt every frame from the visible list and the rows the
//! cards recorded while painting, so an edge starts where its line is
//! drawn (research Pattern 4). Only resolved, non-embed, non-self links are
//! drawn (UI-SPEC Edges).

use std::collections::HashMap;
use std::ops::Range;

use eframe::egui;
use egui::epaint::CubicBezierShape;
use egui::{Color32, FontId, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use tapestry_vault::VaultIndex;
use tapestry_vault::index::NoteMeta;
use tapestry_vault::layout;

use super::LINK;
use super::camera::Camera;
use super::cards::{self, CardRows, LABEL_PT};
use super::frames::{self, Frames};
use super::pick::{CULL_PX, Drawn, Item, LOD_BLOCK_PX, Lod};

/// A curve is hovered or picked within this many screen px.
pub const EDGE_PICK_PX: f32 = 6.0;
/// Labels quantized below this size are hidden.
pub const LABEL_FLOOR_PT: f32 = 8.0;
/// Longer descriptions are cut to LABEL_MAX_CHARS − 1 characters plus `…`.
pub const LABEL_MAX_CHARS: usize = 32;
/// Curve widths in screen px (UI-SPEC edge states).
pub const IDLE_PX: f32 = 1.3;
pub const HOVER_PX: f32 = 2.0;
pub const SELECTED_PX: f32 = 2.5;
/// Both ends under LOD_BLOCK_PX: a faint hairline with no label.
pub const FAINT_PX: f32 = 1.0;
pub const FAINT_ALPHA: f32 = 0.4;
/// A curve whose write has not reported yet.
pub const IN_FLIGHT_ALPHA: f32 = 0.5;
/// The filled dot where a curve leaves its source card.
pub const DOT_RADIUS: f32 = 3.0;
/// The least control-point offset, in screen px.
pub const MIN_CONTROL_PX: f32 = 40.0;
/// Segments a curve is flattened into for hit testing.
const HIT_SEGMENTS: usize = 32;
/// Label pill padding and corner radius, in local units of the source.
const PILL_PAD: f32 = 4.0;
const PILL_RADIUS: f32 = 4.0;

/// One drawn connection this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct EdgeGeom {
    /// Index into `VaultIndex::links`.
    pub link: usize,
    /// The note the link is written in, and the link's byte span there:
    /// together they name the link across snapshots.
    pub source: String,
    pub span: Range<usize>,
    pub points: [Pos2; 4],
    /// The shown (possibly cut) and the full description.
    pub label: Option<(String, String)>,
    pub label_rect: Option<Rect>,
    /// The label's quantized size, and the source folder's px per local unit.
    pub label_pt: f32,
    pub ppl: f32,
    pub stroke: f32,
    pub alpha: f32,
}

/// The four bezier points from `a` to `b`: the control points leave each
/// end horizontally, towards the other end, by max(|bx − ax| / 2, 40) px.
pub fn edge_points(a: Pos2, b: Pos2) -> [Pos2; 4] {
    points_facing(a, b, b.x >= a.x)
}

/// Like [`edge_points`], with the direction given: `right` when the curve
/// leaves `a` rightwards (and enters `b` from its left).
fn points_facing(a: Pos2, b: Pos2, right: bool) -> [Pos2; 4] {
    let dx = ((b.x - a.x).abs() / 2.0).max(MIN_CONTROL_PX);
    let s = if right { 1.0 } else { -1.0 };
    [a, a + vec2(s * dx, 0.0), b - vec2(s * dx, 0.0), b]
}

/// The label text: descriptions over LABEL_MAX_CHARS characters are cut to
/// 31 plus `…` (`true` when cut).
pub fn label_text(desc: &str) -> (String, bool) {
    if desc.chars().count() <= LABEL_MAX_CHARS {
        return (desc.to_owned(), false);
    }
    let mut cut: String = desc.chars().take(LABEL_MAX_CHARS - 1).collect();
    cut.push('…');
    (cut, true)
}

/// The curve as an epaint shape.
pub fn curve(points: [Pos2; 4], width: f32, alpha: f32) -> CubicBezierShape {
    CubicBezierShape::from_points_stroke(
        points,
        false,
        Color32::TRANSPARENT,
        Stroke::new(width, LINK.gamma_multiply(alpha)),
    )
}

/// True when `pos` is within `tolerance` px of the curve, measured to the
/// curve flattened into 32 segments.
pub fn edge_hit(geom: &EdgeGeom, pos: Pos2, tolerance: f32) -> bool {
    distance_to_curve(geom.points, pos) <= tolerance
}

fn distance_to_curve(points: [Pos2; 4], pos: Pos2) -> f32 {
    let shape = curve(points, 1.0, 1.0);
    let samples: Vec<Pos2> = (0..=HIT_SEGMENTS)
        .map(|i| shape.sample(i as f32 / HIT_SEGMENTS as f32))
        .collect();
    samples
        .windows(2)
        .map(|w| segment_distance(w[0], w[1], pos))
        .fold(f32::INFINITY, f32::min)
}

fn segment_distance(a: Pos2, b: Pos2, p: Pos2) -> f32 {
    let ab = b - a;
    let len2 = ab.length_sq();
    let t = if len2 > 0.0 {
        ((p - a).dot(ab) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    (a + ab * t).distance(p)
}

/// The filled source dot.
pub fn paint_dot(painter: &egui::Painter, at: Pos2, alpha: f32) {
    painter.circle_filled(at, DOT_RADIUS, LINK.gamma_multiply(alpha));
}

/// The label on its PAPER pill: MUTED text, or INK text with a 1 px
/// RULE_LINE outline when selected.
pub fn paint_label(painter: &egui::Painter, geom: &EdgeGeom, selected: bool, alpha: f32) {
    let (Some((shown, _)), Some(rect)) = (&geom.label, geom.label_rect) else {
        return;
    };
    let radius = (PILL_RADIUS * geom.ppl).clamp(0.0, rect.height() / 2.0);
    let outline = if selected {
        Stroke::new(1.0, crate::RULE_LINE.gamma_multiply(alpha))
    } else {
        Stroke::NONE
    };
    painter.rect(rect, radius, crate::PAPER.gamma_multiply(alpha), outline, StrokeKind::Inside);
    let color = if selected { crate::INK } else { crate::MUTED }.gamma_multiply(alpha);
    let galley = painter.layout_no_wrap(shown.clone(), FontId::proportional(geom.label_pt), color);
    painter.galley(rect.center() - galley.size() / 2.0, galley, color);
}

/// Every resolved, non-embed, non-self link that reaches the canvas, with
/// its endpoint, label and faint rules applied (UI-SPEC Edges and Labels).
/// `measure` gives a label's laid-out size at a point size.
pub fn build_edges(scene: &Scene, measure: &dyn Fn(&str, f32) -> egui::Vec2) -> Vec<EdgeGeom> {
    scene.build(measure)
}

/// Where a provenance edge runs this frame (UI-SPEC Provenance edge).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProvenanceEnds {
    pub points: [Pos2; 4],
    /// The curve leaves the prompting card's visible `from_line` row.
    pub row_attached: bool,
    /// Both ends are under 8 px.
    pub tiny: bool,
}

/// The curve from the prompting note `from_rel` (at file line `from_line`
/// when that row is visible) to the source card `to_rel`, by the same end
/// rules, facing sides and culling as a connection; `None` when an end is
/// not drawn or the curve misses the canvas.
pub fn provenance_ends(
    scene: &Scene,
    from_rel: &str,
    from_line: Option<usize>,
    to_rel: &str,
) -> Option<ProvenanceEnds> {
    scene.provenance(from_rel, from_line, to_rel)
}

/// Where one end of a connection attaches this frame.
#[derive(Debug, Clone, Copy, PartialEq)]
enum End {
    /// A card drawn at Full LOD, and its line's row centre when visible.
    Card { rect: Rect, row: Option<f32> },
    /// A point: an LOD block's centre, a folder header's centre or the
    /// nearest visible ancestor frame's centre. `tiny` below 8 px.
    Point { at: Pos2, tiny: bool },
}

impl End {
    fn center(self) -> Pos2 {
        match self {
            End::Card { rect, .. } => rect.center(),
            End::Point { at, .. } => at,
        }
    }

    fn tiny(self) -> bool {
        matches!(self, End::Point { tiny: true, .. })
    }

    /// The attach point when the curve runs `right` (leaving a source, or
    /// entering a target from the other side).
    fn at(self, side_right: bool) -> Pos2 {
        match self {
            End::Card { rect, row } => {
                let x = if side_right { rect.max.x } else { rect.min.x };
                pos2(x, row.unwrap_or(rect.center().y))
            }
            End::Point { at, .. } => at,
        }
    }
}

/// What edges are built against: the frame's visible list, the rows the
/// cards recorded, the frames and the camera.
pub struct Scene<'a> {
    pub index: &'a VaultIndex,
    pub items: &'a [Drawn],
    pub rows: &'a HashMap<String, CardRows>,
    pub frames: &'a Frames,
    pub camera: &'a Camera,
    pub canvas: Rect,
    /// A note's folder-local rect as drawn (overlay and memo included).
    pub rect_of: &'a dyn Fn(&NoteMeta) -> layout::Rect,
}

struct Lookup<'a> {
    cards: HashMap<&'a str, &'a Drawn>,
    frames: HashMap<&'a str, &'a Drawn>,
    headers: HashMap<&'a str, &'a Drawn>,
}

impl<'a> Lookup<'a> {
    fn new(items: &'a [Drawn]) -> Self {
        let mut l = Lookup {
            cards: HashMap::new(),
            frames: HashMap::new(),
            headers: HashMap::new(),
        };
        for d in items {
            match &d.item {
                Item::Card { rel } => l.cards.insert(rel.as_str(), d),
                Item::Frame { folder } => l.frames.insert(folder.as_str(), d),
                Item::Header { folder } => l.headers.insert(folder.as_str(), d),
            };
        }
        l
    }
}

fn parent(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(p, _)| p)
}

impl Scene<'_> {
    fn ppl(&self, folder: &str) -> f32 {
        self.camera.px_per_local(
            self.frames.frame(&self.camera.focus),
            self.frames.frame(folder),
        ) as f32
    }

    /// True when `folder` or an ancestor is culled for being under CULL_PX.
    fn culled(&self, folder: &str) -> bool {
        let mut f = folder;
        while !f.is_empty() {
            match self.frames.screen_rect(self.camera, f, self.canvas) {
                Some(r) if r.width().max(r.height()) >= CULL_PX => {}
                _ => return true,
            }
            f = parent(f);
        }
        false
    }

    /// The centre of the nearest drawn frame at or above `folder`.
    fn ancestor(&self, look: &Lookup, folder: &str) -> Option<End> {
        let mut f = folder;
        while !f.is_empty() {
            if let Some(d) = look.frames.get(f) {
                return Some(End::Point {
                    at: d.rect.center(),
                    tiny: true,
                });
            }
            f = parent(f);
        }
        None
    }

    /// Where `rel` attaches, aiming at file line `line`: a source line
    /// clipped below the body leaves at the body's edge; a target line
    /// counts only when its row is visible.
    fn end(&self, look: &Lookup, rel: &str, line: Option<usize>, source: bool) -> Option<End> {
        let note = self.index.notes.get(rel)?;
        if frames::is_folder_note(rel) {
            if let Some(h) = look.headers.get(note.folder.as_str()) {
                return Some(End::Point {
                    at: h.rect.center(),
                    tiny: h.rect.height() < LOD_BLOCK_PX,
                });
            }
            return self.ancestor(look, parent(&note.folder));
        }
        let (rect, lod) = match look.cards.get(rel) {
            Some(d) => (d.rect, d.lod),
            None => {
                // Not drawn: culled with its folder, or off the canvas.
                if self.culled(&note.folder) {
                    return self.ancestor(look, &note.folder);
                }
                let r = frames::local_rect_on_screen(
                    self.camera,
                    self.frames.frame(&self.camera.focus),
                    self.frames.frame(&note.folder),
                    (self.rect_of)(note),
                    self.canvas,
                )?;
                (r, super::pick::lod_for_height(r.height()))
            }
        };
        Some(match lod {
            Lod::Full => End::Card {
                rect,
                row: line.and_then(|l| {
                    let rows = self.rows.get(rel)?;
                    let row = rows.row(l)?;
                    match (source, row.visible) {
                        (_, true) => Some(row.center),
                        (true, false) => Some(row.center.clamp(rows.body.min.y, rows.body.max.y)),
                        (false, false) => None,
                    }
                }),
            },
            Lod::Title | Lod::Block => End::Point {
                at: rect.center(),
                tiny: lod == Lod::Block,
            },
        })
    }

    /// The curve from line `line` of `source` to `target` (at `target_line`
    /// when drawn), and whether both ends are tiny.
    fn points(
        &self,
        look: &Lookup,
        source: &str,
        line: usize,
        target: &str,
        target_line: Option<usize>,
    ) -> Option<([Pos2; 4], bool)> {
        let a = self.end(look, source, Some(line), true)?;
        let b = self.end(look, target, target_line, false)?;
        let right = b.center().x >= a.center().x;
        let points = points_facing(a.at(right), b.at(!right), right);
        points
            .iter()
            .all(|p| p.is_finite())
            .then_some((points, a.tiny() && b.tiny()))
    }

    /// A provenance curve: the prompting end counts its row only when it
    /// is visible (else the facing side's vertical centre), the card end
    /// is the card itself; culled like a connection.
    fn provenance(&self, from_rel: &str, from_line: Option<usize>, to_rel: &str) -> Option<ProvenanceEnds> {
        let look = Lookup::new(self.items);
        let a = self.end(&look, from_rel, from_line, false)?;
        let b = self.end(&look, to_rel, None, false)?;
        let right = b.center().x >= a.center().x;
        let points = points_facing(a.at(right), b.at(!right), right);
        if !points.iter().all(|p| p.is_finite())
            || !curve(points, IDLE_PX, 1.0).logical_bounding_rect().intersects(self.canvas)
        {
            return None;
        }
        Some(ProvenanceEnds {
            points,
            row_attached: matches!(a, End::Card { row: Some(_), .. }),
            tiny: a.tiny() && b.tiny(),
        })
    }

    /// The curve of a connection not written yet (a drop being described,
    /// or a Connect in flight).
    pub fn pending(
        &self,
        source: &str,
        line: usize,
        target: &str,
        target_line: Option<usize>,
    ) -> Option<[Pos2; 4]> {
        let look = Lookup::new(self.items);
        self.points(&look, source, line, target, target_line).map(|(p, _)| p)
    }

    fn build(&self, measure: &dyn Fn(&str, f32) -> egui::Vec2) -> Vec<EdgeGeom> {
        let look = Lookup::new(self.items);
        let mut out = Vec::new();
        for (i, link) in self.index.links.iter().enumerate() {
            if link.embed {
                continue;
            }
            let Some(target) = link.target.target() else {
                continue;
            };
            if target == link.source {
                continue;
            }
            let target_line = link.target_block.as_deref().and_then(|id| {
                let note = self.index.notes.get(target)?;
                note.blocks
                    .iter()
                    .find(|b| b.id.eq_ignore_ascii_case(id))
                    .map(|b| b.line)
            });
            let Some((points, faint)) =
                self.points(&look, &link.source, link.source_line, target, target_line)
            else {
                continue;
            };
            let (stroke, alpha) = if faint { (FAINT_PX, FAINT_ALPHA) } else { (IDLE_PX, 1.0) };
            let shape = curve(points, stroke, alpha);
            if !shape.logical_bounding_rect().intersects(self.canvas) {
                continue;
            }
            let ppl = match look.cards.get(link.source.as_str()) {
                Some(d) => d.px_per_local,
                None => self
                    .index
                    .notes
                    .get(&link.source)
                    .map_or(1.0, |n| self.ppl(&n.folder)),
            };
            let label_pt = cards::quantize_pt(LABEL_PT * ppl).filter(|q| *q >= LABEL_FLOOR_PT);
            let (mut label, mut label_rect) = (None, None);
            if let (false, Some(q), Some(desc)) = (faint, label_pt, link.description.as_deref())
                && !desc.trim().is_empty()
            {
                let (shown, _) = label_text(desc);
                let size = measure(&shown, q) + vec2(2.0, 2.0) * PILL_PAD * ppl;
                label_rect = Some(Rect::from_center_size(shape.sample(0.5), size));
                label = Some((shown, desc.to_owned()));
            }
            out.push(EdgeGeom {
                link: i,
                source: link.source.clone(),
                span: link.span.clone(),
                points,
                label,
                label_rect,
                label_pt: label_pt.unwrap_or(0.0),
                ppl,
                stroke,
                alpha,
            });
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::Space;
    use crate::space::camera::Camera;
    use crate::space::pick::{self, CardPart, Hit};
    use crate::space::test_support::{
        Headless, canvas, index_of, nested_view, nested_view_with, view_of,
    };
    use crate::vault_host::VaultView;
    use glam::DVec2;

    const ALPHA: &str = "Alpha opens the A folder.\n\n- first list item\n- second list item\n\n\
                         Alpha links down to [[Gamma#^g1|the deep note]].\n";
    const GAMMA: &str = "Gamma is three folders deep. ^g1\n\nAnother Gamma paragraph.\n";

    /// Alpha (tall, so its link line shows) in A, and Gamma in A/B/C at
    /// scale 1 with B's origin at A-local x `gamma_x`.
    fn pair_view(gamma_x: f64) -> VaultView {
        let alpha = format!("---\nx: 0\ny: 0\nh: 400\n---\n{ALPHA}");
        let b = format!("---\nworld-x: {gamma_x}\nworld-y: 0\nworld-scale: 1\n---\n");
        let c = "---\nworld-x: 0\nworld-y: 0\nworld-scale: 1\n---\n";
        let gamma = format!("---\nx: 0\ny: 0\nh: 300\n---\n{GAMMA}");
        view_of(
            &["A", "A/B", "A/B/C"],
            vec![
                ("A/Alpha.md", alpha.as_str()),
                ("A/B/B.md", b.as_str()),
                ("A/B/C/C.md", c),
                ("A/B/C/Gamma.md", gamma.as_str()),
            ],
        )
    }

    /// One painted frame of `view` under `camera`; the shapes.
    fn frame(
        space: &mut Space,
        view: &VaultView,
        camera: Option<Camera>,
    ) -> Vec<egui::epaint::Shape> {
        let mut h = Headless::new();
        h.frame(space, view, canvas(), 0.0, Vec::new());
        if let Some(camera) = camera {
            space.camera = camera;
        }
        h.frame(space, view, canvas(), 0.1, Vec::new())
    }

    fn fitted(space: &mut Space, view: &VaultView, folder: &str) {
        frame(space, view, None);
        let camera = Camera::fit_folder(&space.frames, folder, canvas(), 0.9);
        frame(space, view, Some(camera));
    }

    /// Folder A centred on A-local `center` at `zoom` px per A-local unit.
    fn at_a(space: &mut Space, view: &VaultView, center: DVec2, zoom: f64) {
        frame(space, view, None);
        let camera = Camera::centered_on(&space.frames, "A", center, zoom);
        frame(space, view, Some(camera));
    }

    fn edge_from<'a>(space: &'a Space, source: &str) -> Option<&'a EdgeGeom> {
        space.edges.iter().find(|e| e.source == source)
    }

    fn drawn<'a>(space: &'a Space, item: &Item) -> &'a Drawn {
        space
            .items
            .iter()
            .find(|d| &d.item == item)
            .unwrap_or_else(|| panic!("{item:?} is not drawn"))
    }

    fn card(rel: &str) -> Item {
        Item::Card { rel: rel.into() }
    }

    #[test]
    fn edge_starts_at_the_source_line_row() {
        for (gamma_x, right) in [(600.0, true), (-900.0, false)] {
            let view = pair_view(gamma_x);
            let index = index_of(&view);
            let mut space = Space::default();
            fitted(&mut space, &view, "A");
            let alpha = drawn(&space, &card("A/Alpha.md")).clone();
            let gamma = drawn(&space, &card("A/B/C/Gamma.md")).clone();
            assert_eq!((alpha.lod, gamma.lod), (Lod::Full, Lod::Full));
            let link = &index.links[0];
            assert_eq!(link.source_line, 10, "Alpha's link line, after the frontmatter");
            let e = edge_from(&space, "A/Alpha.md").expect("Alpha's edge is built");
            let row = space.rows["A/Alpha.md"].row(10).expect("the link line's row").clone();
            assert!(row.visible);
            assert!((e.points[0].y - row.center).abs() < 0.5, "{:?} vs {}", e.points[0], row.center);
            let (start_x, end_x) = if right {
                (alpha.rect.max.x, gamma.rect.min.x)
            } else {
                (alpha.rect.min.x, gamma.rect.max.x)
            };
            assert_eq!(e.points[0].x, start_x);
            assert_eq!(e.points[3].x, end_x);
            // The target end is at the ^g1 row (line 5 of Gamma).
            let g1 = space.rows["A/B/C/Gamma.md"].row(5).expect("^g1's row");
            assert!(g1.visible);
            assert!((e.points[3].y - g1.center).abs() < 0.5);
            // Control points leave each end horizontally, at least 40 px.
            let dx = ((e.points[3].x - e.points[0].x).abs() / 2.0).max(MIN_CONTROL_PX);
            assert!(((e.points[1].x - e.points[0].x).abs() - dx).abs() < 1e-3);
            assert_eq!(e.points[1].y, e.points[0].y);
            assert_eq!(e.points[2].y, e.points[3].y);
        }
        // edge_points on its own.
        let p = edge_points(pos2(0.0, 0.0), pos2(30.0, 50.0));
        assert_eq!(p[1], pos2(40.0, 0.0));
        assert_eq!(p[2], pos2(-10.0, 50.0));
        let p = edge_points(pos2(0.0, 0.0), pos2(-200.0, 0.0));
        assert_eq!((p[1], p[2]), (pos2(-100.0, 0.0), pos2(-100.0, 0.0)));
    }

    #[test]
    fn label_sits_at_the_curve_midpoint_and_cuts_at_32_chars() {
        let forty = "a description that is forty chars long!!";
        assert_eq!(forty.chars().count(), 40);
        let (shown, cut) = label_text(forty);
        assert!(cut);
        assert_eq!(shown.chars().count(), 32);
        assert!(shown.ends_with('…'));
        assert_eq!(shown.trim_end_matches('…'), &forty[..31]);
        let exact: String = "x".repeat(32);
        assert_eq!(label_text(&exact), (exact.clone(), false));

        let alpha = format!("---\nx: 0\ny: 0\nh: 300\n---\nOne [[Beta|{forty}]].\n\nTwo [[Beta]].\n");
        let view = view_of(
            &["A"],
            vec![("A/Alpha.md", alpha.as_str()), ("A/Beta.md", "---\nx: 600\ny: 0\n---\nBeta.\n")],
        );
        let mut space = Space::default();
        fitted(&mut space, &view, "A");
        let described: Vec<_> = space.edges.iter().filter(|e| e.label.is_some()).collect();
        assert_eq!(space.edges.len(), 2, "{:?}", space.edges);
        assert_eq!(described.len(), 1, "a plain link draws no label");
        let e = described[0];
        let (shown, full) = e.label.clone().unwrap();
        assert_eq!((shown.as_str(), full.as_str()), (label_text(forty).0.as_str(), forty));
        let mid = curve(e.points, 1.0, 1.0).sample(0.5);
        let rect = e.label_rect.unwrap();
        assert!((rect.center() - mid).length() < 1e-3, "{rect:?} vs {mid:?}");
        // The pill pads the text by 4 local units on each side.
        assert!(rect.width() > 8.0 * e.ppl);
    }

    #[test]
    fn edge_is_picked_within_six_px_and_not_beyond() {
        let straight = EdgeGeom {
            link: 7,
            source: "a.md".into(),
            span: 0..9,
            points: [pos2(100.0, 100.0), pos2(140.0, 100.0), pos2(260.0, 100.0), pos2(300.0, 100.0)],
            label: Some(("x".into(), "x".into())),
            label_rect: Some(Rect::from_center_size(pos2(200.0, 100.0), vec2(30.0, 16.0))),
            label_pt: 12.0,
            ppl: 1.0,
            stroke: IDLE_PX,
            alpha: 1.0,
        };
        assert!(edge_hit(&straight, pos2(150.0, 105.5), EDGE_PICK_PX));
        assert!(edge_hit(&straight, pos2(150.0, 94.5), EDGE_PICK_PX));
        assert!(!edge_hit(&straight, pos2(150.0, 106.5), EDGE_PICK_PX));
        assert!(!edge_hit(&straight, pos2(306.5, 100.0), EDGE_PICK_PX));

        let frames = Frames::default();
        let camera = Camera::default();
        let rows = HashMap::new();
        let edges = [straight];
        let hit = |items: &[Drawn], pos| pick::pick(items, &rows, &edges, &frames, &camera, canvas(), pos);
        assert_eq!(hit(&[], pos2(150.0, 105.5)), Hit::Edge { link: 7 });
        assert!(matches!(hit(&[], pos2(150.0, 106.5)), Hit::Empty { .. }));
        assert_eq!(hit(&[], pos2(205.0, 106.0)), Hit::EdgeLabel { link: 7 });
        // A card drawn over the curve wins there; the label stays on top.
        let over = Drawn {
            rect: Rect::from_min_max(pos2(120.0, 60.0), pos2(180.0, 160.0)),
            item: card("a.md"),
            folder: String::new(),
            depth: 0,
            lod: Lod::Title,
            px_per_local: 1.0,
        };
        assert!(matches!(
            hit(std::slice::from_ref(&over), pos2(150.0, 101.0)),
            Hit::Card { part: CardPart::Body { .. }, .. }
        ));
        assert_eq!(hit(std::slice::from_ref(&over), pos2(250.0, 101.0)), Hit::Edge { link: 7 });
    }

    #[test]
    fn unresolved_self_and_embed_links_draw_no_edge() {
        let alpha = "---\nx: 0\ny: 0\nh: 300\n---\n\
                     [[Nowhere|lost]] and [[Alpha|me]] and ![[Beta]].\n\nReal [[Beta|kept]].\n";
        let view = view_of(
            &["A"],
            vec![("A/Alpha.md", alpha), ("A/Beta.md", "---\nx: 600\ny: 0\n---\nBeta.\n")],
        );
        assert_eq!(index_of(&view).links.len(), 4);
        let mut space = Space::default();
        fitted(&mut space, &view, "A");
        assert_eq!(space.edges.len(), 1, "{:?}", space.edges);
        assert_eq!(space.edges[0].label.as_ref().unwrap().1, "kept");
    }

    #[test]
    fn edges_fall_back_to_lod_blocks_and_ancestor_frames() {
        let view = nested_view();
        let index = index_of(&view);
        let gamma_local = {
            let g = index.notes["A/B/C/Gamma.md"].placed;
            DVec2::new(g.x + g.w / 2.0, g.y + g.h / 2.0)
        };

        // Gamma as a block: the curve ends at the block's centre.
        let mut space = Space::default();
        frame(&mut space, &view, None);
        let camera = Camera::centered_on(&space.frames, "A/B/C", gamma_local, 0.25 * 0.125);
        frame(&mut space, &view, Some(camera));
        let gamma = drawn(&space, &card("A/B/C/Gamma.md")).clone();
        assert_eq!(gamma.lod, Lod::Block);
        let e = edge_from(&space, "A/Alpha.md").expect("Alpha's edge reaches the canvas");
        assert!((e.points[3] - gamma.rect.center()).length() < 1e-3, "{:?} vs {:?}", e.points[3], gamma.rect);

        // A/B/C culled: the curve ends at A/B's frame centre.
        let mut space = Space::default();
        frame(&mut space, &view, None);
        let ab = space.frames.get("A/B").unwrap().bounds;
        let center = DVec2::new(ab.x + ab.w / 2.0, ab.y + ab.h / 2.0);
        let camera = Camera::centered_on(&space.frames, "A/B", center, 0.05 * 0.5);
        frame(&mut space, &view, Some(camera));
        assert!(!space.items.iter().any(|d| d.item == Item::Frame { folder: "A/B/C".into() }));
        let ab = drawn(&space, &Item::Frame { folder: "A/B".into() }).rect;
        let e = edge_from(&space, "A/Alpha.md").expect("an edge to the ancestor frame");
        assert!((e.points[3] - ab.center()).length() < 1e-3);

        // A link to Topic/Topic.md ends at Topic's header.
        let view = nested_view_with(&[("Topic/Linker.md", "Points at [[Topic|the folder]].\n")]);
        let mut space = Space::default();
        fitted(&mut space, &view, "Topic");
        let header = drawn(&space, &Item::Header { folder: "Topic".into() }).rect;
        let e = edge_from(&space, "Topic/Linker.md").expect("an edge to the folder note");
        assert!((e.points[3] - header.center()).length() < 1e-3);
    }

    #[test]
    fn both_endpoints_tiny_draws_faint_without_label() {
        let view = nested_view();
        let mut space = Space::default();
        // Alpha a block and A/B/C culled: both ends under 8 px.
        at_a(&mut space, &view, DVec2::new(600.0, 2000.0), 0.05);
        assert_eq!(drawn(&space, &card("A/Alpha.md")).lod, Lod::Block);
        let e = edge_from(&space, "A/Alpha.md").expect("Alpha's edge");
        assert_eq!((e.stroke, e.alpha), (FAINT_PX, FAINT_ALPHA));
        assert_eq!((&e.label, e.label_rect), (&None, None));

        // Alpha full but the label under 8 pt: the curve has no label.
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(115.0, 75.0), 0.6);
        assert_eq!(drawn(&space, &card("A/Alpha.md")).lod, Lod::Full);
        let e = edge_from(&space, "A/Alpha.md").expect("Alpha's edge");
        assert_eq!((e.stroke, e.alpha), (IDLE_PX, 1.0));
        assert!(cards::quantize_pt(LABEL_PT * 0.6).is_none_or(|q| q < LABEL_FLOOR_PT));
        assert_eq!(e.label, None);
        // At one px per unit it has one.
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(115.0, 75.0), 1.0);
        assert!(edge_from(&space, "A/Alpha.md").unwrap().label.is_some());
    }

    #[test]
    fn clicking_a_curve_or_label_selects_it() {
        let alpha = "---\nx: 0\ny: 0\nh: 300\n---\nTo [[Beta|the neighbour]].\n";
        let view = view_of(
            &["A"],
            vec![("A/Alpha.md", alpha), ("A/Beta.md", "---\nx: 600\ny: 0\n---\nBeta.\n")],
        );
        let mut space = Space::default();
        fitted(&mut space, &view, "A");
        let e = space.edges[0].clone();
        let selected = crate::space::Selection::Edge {
            source: "A/Alpha.md".into(),
            span: e.span.clone(),
        };
        let click = |pos: Pos2| {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            vec![egui::Event::PointerMoved(pos), button(true), button(false)]
        };
        let mut h = Headless::new();
        h.frame(&mut space, &view, canvas(), 1.0, click(e.label_rect.unwrap().center()));
        assert_eq!(space.selection(), Some(&selected));
        let away = vec![egui::Event::PointerMoved(pos2(1.0, 1.0))];
        let shapes = h.frame(&mut space, &view, canvas(), 1.1, away);
        let widths: Vec<f32> = shapes
            .iter()
            .filter_map(|s| match s {
                egui::epaint::Shape::CubicBezier(c) => Some(c.stroke.width),
                _ => None,
            })
            .collect();
        assert_eq!(widths, vec![SELECTED_PX]);
        assert!(
            shapes.iter().any(|s| matches!(s, egui::epaint::Shape::Rect(r)
                if r.fill == crate::PAPER && r.stroke == Stroke::new(1.0, crate::RULE_LINE))),
            "the selected label has its outline"
        );
        // Empty canvas clears it; a click on the curve selects it again.
        let empty = pos2(5.0, 5.0);
        assert!(matches!(space.pick(empty), Hit::Empty { .. }));
        h.frame(&mut space, &view, canvas(), 1.2, click(empty));
        assert_eq!(space.selection(), None);
        let on_curve = curve(e.points, 1.0, 1.0).sample(0.2);
        assert_eq!(space.pick(on_curve), Hit::Edge { link: e.link });
        h.frame(&mut space, &view, canvas(), 1.3, click(on_curve));
        assert_eq!(space.selection(), Some(&selected));
        // Hovering it thickens it to 2 px (not selected).
        space.selection = None;
        let hover = vec![egui::Event::PointerMoved(on_curve)];
        let shapes = h.frame(&mut space, &view, canvas(), 1.4, hover);
        assert!(shapes.iter().any(|s| {
            matches!(s, egui::epaint::Shape::CubicBezier(c) if c.stroke.width == HOVER_PX)
        }));
    }

    #[test]
    fn off_canvas_curves_are_culled() {
        let view = view_of(
            &[],
            vec![
                ("a.md", "---\nx: 0\ny: 0\n---\nTo [[b|bee]].\n"),
                ("b.md", "---\nx: 300\ny: 0\n---\nBee.\n"),
            ],
        );
        let mut space = Space::default();
        let shapes = frame(&mut space, &view, None);
        assert_eq!(space.edges.len(), 1);
        assert!(shapes.iter().any(|s| matches!(s, egui::epaint::Shape::CubicBezier(_))));
        let far = Camera {
            focus: String::new(),
            center: DVec2::new(5000.0, 5000.0),
            zoom: 1.0,
        };
        let shapes = frame(&mut space, &view, Some(far));
        assert!(space.edges.is_empty(), "{:?}", space.edges);
        assert!(!shapes.iter().any(|s| matches!(s, egui::epaint::Shape::CubicBezier(_))));
    }
}
