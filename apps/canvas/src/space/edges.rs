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
#[expect(dead_code, reason = "edge hover and selection arrive in 03-07 Task 2")]
pub const HOVER_PX: f32 = 2.0;
#[expect(dead_code, reason = "edge hover and selection arrive in 03-07 Task 2")]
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

    /// Where `rel` attaches, aiming at file line `line` when it is drawn.
    fn end(&self, look: &Lookup, rel: &str, line: Option<usize>) -> Option<End> {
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
                row: line
                    .and_then(|l| self.rows.get(rel)?.row(l))
                    .map(|r| r.center),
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
        let a = self.end(look, source, Some(line))?;
        let b = self.end(look, target, target_line)?;
        let right = b.center().x >= a.center().x;
        let points = points_facing(a.at(right), b.at(!right), right);
        points
            .iter()
            .all(|p| p.is_finite())
            .then_some((points, a.tiny() && b.tiny()))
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
