//! Per-folder frames for the canvas, built from the vault's f64 frame chain.
//!
//! The vault decides where every folder sits ([`VaultIndex::folder_frames`]);
//! this module only adds the tree shape (parent, children, depth) and each
//! folder's own-local bounds. There is no second placement rule here.

use std::collections::BTreeMap;

use eframe::egui;
use glam::DVec2;
use tapestry_vault::VaultIndex;
use tapestry_vault::index::NoteMeta;
use tapestry_vault::layout::{self, Frame, Rect};

use super::camera::Camera;

/// Padding around a folder's content, in its own local units.
pub const FRAME_PAD: f64 = 48.0;
/// The header band above a folder's content, in its own local units.
pub const HEADER_BAND: f64 = 64.0;
/// The content size of a folder with nothing in it.
pub const EMPTY_W: f64 = 960.0;
pub const EMPTY_H: f64 = 640.0;
/// Card rects beyond this many local units are left out of bounds, so one bad
/// note (x: 1e300) cannot blow up its folder's frame and hide its siblings.
pub const MAX_LOCAL: f64 = 1.0e12;

#[derive(Debug, Clone)]
pub struct FolderFrame {
    pub rel: String,
    /// `root = (x, y) + scale * local`.
    pub frame: Frame,
    pub depth: usize,
    pub parent: Option<String>,
    pub children: Vec<String>,
    /// Cards and child frames, padded, in this folder's own local units.
    pub bounds: Rect,
    /// At least one card (not its `Folder.md`) is drawn in it.
    pub has_cards: bool,
}

#[derive(Debug, Clone, Default)]
pub struct Frames {
    pub by_rel: BTreeMap<String, FolderFrame>,
}

/// `Folder/Folder.md`: the note that heads its folder's frame, never a card.
pub fn is_folder_note(rel: &str) -> bool {
    let Some((folder, file)) = rel.rsplit_once('/') else {
        return false;
    };
    let base = folder.rsplit('/').next().unwrap_or(folder);
    !base.is_empty() && file.strip_suffix(".md") == Some(base)
}

fn parent_rel(rel: &str) -> &str {
    rel.rsplit_once('/').map_or("", |(p, _)| p)
}

fn sane(r: &Rect) -> bool {
    [r.x, r.y, r.w, r.h]
        .iter()
        .all(|v| v.is_finite() && v.abs() <= MAX_LOCAL)
        && r.w >= 0.0
        && r.h >= 0.0
}

fn union(a: Option<Rect>, b: Rect) -> Rect {
    match a {
        None => b,
        Some(a) => {
            let x = a.x.min(b.x);
            let y = a.y.min(b.y);
            let right = (a.x + a.w).max(b.x + b.w);
            let bottom = (a.y + a.h).max(b.y + b.h);
            Rect {
                x,
                y,
                w: right - x,
                h: bottom - y,
            }
        }
    }
}

/// A rect in `child`'s local units, in `parent`'s local units (offsets first).
fn rect_between(child: Frame, parent: Frame, r: Rect) -> Rect {
    let k = child.scale / parent.scale;
    Rect {
        x: ((child.x - parent.x) + child.scale * r.x) / parent.scale,
        y: ((child.y - parent.y) + child.scale * r.y) / parent.scale,
        w: r.w * k,
        h: r.h * k,
    }
}

impl Frames {
    /// `rect_of` gives each note's folder-local rect: `n.placed` here, the
    /// session placement memo and drag overlay later (03-05).
    #[cfg(test)]
    pub fn build(index: &VaultIndex, rect_of: &dyn Fn(&NoteMeta) -> Rect) -> Frames {
        Frames::build_with(index, rect_of, &|_| None)
    }

    /// Like [`Frames::build`], with `folder_xy` overriding a folder's stored
    /// `world-x`/`world-y` (its origin in its parent's local units) before
    /// the vault's frame chain is computed, so a dragged folder's children
    /// move with it.
    pub fn build_with(
        index: &VaultIndex,
        rect_of: &dyn Fn(&NoteMeta) -> Rect,
        folder_xy: &dyn Fn(&str) -> Option<(f64, f64)>,
    ) -> Frames {
        let raw = layout::folder_frames(index.folders.values().map(|f| {
            let xy = folder_xy(&f.rel)
                .filter(|(x, y)| x.is_finite() && y.is_finite())
                .or(f.world_xy);
            (f.rel.as_str(), xy, f.world_scale)
        }));
        let mut by_rel: BTreeMap<String, FolderFrame> = BTreeMap::new();
        // Key order puts every ancestor before its descendants.
        for (rel, frame) in &raw {
            let (parent, depth) = if rel.is_empty() {
                (None, 0)
            } else {
                let mut p = parent_rel(rel);
                while !p.is_empty() && !raw.contains_key(p) {
                    p = parent_rel(p);
                }
                let depth = by_rel.get(p).map_or(0, |f| f.depth) + 1;
                (Some(p.to_owned()), depth)
            };
            if let Some(p) = &parent
                && let Some(pf) = by_rel.get_mut(p.as_str())
            {
                pf.children.push(rel.clone());
            }
            by_rel.insert(
                rel.clone(),
                FolderFrame {
                    rel: rel.clone(),
                    frame: *frame,
                    depth,
                    parent,
                    children: Vec::new(),
                    bounds: Rect {
                        x: 0.0,
                        y: 0.0,
                        w: EMPTY_W,
                        h: EMPTY_H,
                    },
                    has_cards: false,
                },
            );
        }

        let mut content: BTreeMap<String, Rect> = BTreeMap::new();
        for note in index.notes.values() {
            if is_folder_note(&note.rel) || !by_rel.contains_key(&note.folder) {
                continue;
            }
            let r = rect_of(note);
            if sane(&r) {
                let prev = content.get(&note.folder).copied();
                content.insert(note.folder.clone(), union(prev, r));
            }
        }

        let mut order: Vec<(usize, String)> =
            by_rel.values().map(|f| (f.depth, f.rel.clone())).collect();
        order.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
        for (_, rel) in order {
            let ff = &by_rel[&rel];
            let mut inner = content.get(&rel).copied();
            for child in &ff.children {
                let c = &by_rel[child];
                inner = Some(union(inner, rect_between(c.frame, ff.frame, c.bounds)));
            }
            let inner = inner.unwrap_or(Rect {
                x: 0.0,
                y: 0.0,
                w: EMPTY_W,
                h: EMPTY_H,
            });
            let bounds = if rel.is_empty() {
                inner
            } else {
                Rect {
                    x: inner.x - FRAME_PAD,
                    y: inner.y - FRAME_PAD - HEADER_BAND,
                    w: inner.w + 2.0 * FRAME_PAD,
                    h: inner.h + 2.0 * FRAME_PAD + HEADER_BAND,
                }
            };
            let has_cards = content.contains_key(&rel);
            let ff = by_rel.get_mut(&rel).unwrap();
            ff.bounds = bounds;
            ff.has_cards = has_cards;
        }
        Frames { by_rel }
    }

    pub fn get(&self, rel: &str) -> Option<&FolderFrame> {
        self.by_rel.get(rel)
    }

    /// The folder's frame, or [`Frame::ROOT`] for an unknown folder.
    pub fn frame(&self, rel: &str) -> Frame {
        self.get(rel).map_or(Frame::ROOT, |f| f.frame)
    }

    /// The folder's bounds in its parent's local units.
    #[cfg(test)]
    pub fn rect_in_parent(&self, rel: &str) -> Option<Rect> {
        let ff = self.get(rel)?;
        let parent = self.get(ff.parent.as_deref()?)?;
        Some(rect_between(ff.frame, parent.frame, ff.bounds))
    }

    /// The folder's origin in its parent's local units: what `world-x` and
    /// `world-y` in its `Folder.md` hold. `None` for the root or an unknown
    /// folder.
    pub fn origin_in_parent(&self, rel: &str) -> Option<(f64, f64)> {
        let ff = self.get(rel)?;
        let parent = self.get(ff.parent.as_deref()?)?;
        let (x, y) = parent.frame.from_root((ff.frame.x, ff.frame.y));
        (x.is_finite() && y.is_finite()).then_some((x, y))
    }

    /// The folder's scale relative to its parent: what `world-scale` holds
    /// (1 for the root or an unknown folder).
    pub fn level_scale(&self, rel: &str) -> f64 {
        let Some(ff) = self.get(rel) else {
            return 1.0;
        };
        let parent = ff.parent.as_deref().map_or(Frame::ROOT, |p| self.frame(p));
        let k = ff.frame.scale / parent.scale;
        if k.is_finite() && k > 0.0 { k } else { 1.0 }
    }

    /// The nearest folder in `frames` at or above `rel` (the root at worst).
    pub fn nearest<'a>(&self, rel: &'a str) -> &'a str {
        let mut r = rel;
        while !r.is_empty() && !self.by_rel.contains_key(r) {
            r = parent_rel(r);
        }
        r
    }

    /// The folder's bounds on screen, or `None` when not finite.
    pub fn screen_rect(
        &self,
        camera: &Camera,
        rel: &str,
        canvas: egui::Rect,
    ) -> Option<egui::Rect> {
        let ff = self.get(rel)?;
        local_rect_on_screen(
            camera,
            self.frame(&camera.focus),
            ff.frame,
            ff.bounds,
            canvas,
        )
    }
}

/// A rect in `g`'s local units on screen, or `None` when not finite.
pub fn local_rect_on_screen(
    camera: &Camera,
    f: Frame,
    g: Frame,
    r: Rect,
    canvas: egui::Rect,
) -> Option<egui::Rect> {
    let min = camera.to_screen(f, g, DVec2::new(r.x, r.y), canvas);
    let max = camera.to_screen(f, g, DVec2::new(r.x + r.w, r.y + r.h), canvas);
    let rect = egui::Rect::from_min_max(min, max);
    rect.is_finite().then_some(rect)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::test_support::{index_of, nested_view};

    fn contains(outer: Rect, inner: Rect) -> bool {
        outer.x <= inner.x
            && outer.y <= inner.y
            && inner.x + inner.w <= outer.x + outer.w
            && inner.y + inner.h <= outer.y + outer.h
    }

    #[test]
    fn override_moves_a_folder_and_its_children() {
        let index = index_of(&nested_view());
        let before = Frames::build(&index, &|n| n.placed);
        let moved = Frames::build_with(&index, &|n| n.placed, &|rel| {
            (rel == "A").then_some((500.0, 700.0))
        });
        let a = moved.frame("A");
        assert_eq!((a.x, a.y), (500.0, 700.0));
        assert_eq!(a.scale, before.frame("A").scale);
        assert_eq!(moved.origin_in_parent("A"), Some((500.0, 700.0)));
        // A/B and A/B/C keep their slots relative to the new origin.
        for rel in ["A/B", "A/B/C"] {
            assert_eq!(moved.origin_in_parent(rel), before.origin_in_parent(rel), "{rel}");
            assert_eq!(moved.frame(rel).scale, before.frame(rel).scale, "{rel}");
            assert_eq!(moved.get(rel).unwrap().bounds, before.get(rel).unwrap().bounds);
        }
        let ab = moved.frame("A/B");
        let (sx, sy) = before.origin_in_parent("A/B").unwrap();
        assert_eq!(a.to_root((sx, sy)), (ab.x, ab.y));
        let abc = moved.frame("A/B/C");
        let (cx, cy) = before.origin_in_parent("A/B/C").unwrap();
        assert_eq!(ab.to_root((cx, cy)), (abc.x, abc.y));
        // Other folders stay where they were.
        assert_eq!(moved.frame("Topic"), before.frame("Topic"));
        assert_eq!(moved.frame("Empty"), before.frame("Empty"));
        // Level scales: A at 1, A/B at its stored 0.5, A/B/C at SUB_SCALE.
        assert_eq!(moved.level_scale("A"), 1.0);
        assert_eq!(moved.level_scale("A/B"), 0.5);
        assert_eq!(moved.level_scale("A/B/C"), layout::SUB_SCALE);
        assert_eq!(moved.level_scale(""), 1.0);
        assert_eq!(moved.origin_in_parent(""), None);
        // Topic's stored origin is what origin_in_parent reads back.
        assert_eq!(before.origin_in_parent("Topic"), Some((12000.0, -6000.0)));
        assert!(before.get("A").unwrap().has_cards);
        assert!(!before.get("Empty").unwrap().has_cards);
    }

    #[test]
    fn bounds_cover_cards_and_child_frames_with_padding() {
        let index = index_of(&nested_view());
        let frames = Frames::build(&index, &|n| n.placed);

        let a = frames.get("A").expect("A has a frame");
        let alpha = index.notes["A/Alpha.md"].placed;
        let beta = index.notes["A/Beta.md"].placed;
        let child = frames.rect_in_parent("A/B").expect("A/B sits in A");
        for inner in [alpha, beta, child] {
            assert!(
                contains(a.bounds, inner),
                "{inner:?} not inside {:?}",
                a.bounds
            );
        }
        // Exact padding around the union of A's content.
        let left = alpha.x.min(beta.x).min(child.x);
        let top = alpha.y.min(beta.y).min(child.y);
        let right = (alpha.x + alpha.w)
            .max(beta.x + beta.w)
            .max(child.x + child.w);
        let bottom = (alpha.y + alpha.h)
            .max(beta.y + beta.h)
            .max(child.y + child.h);
        assert_eq!(a.bounds.x, left - FRAME_PAD);
        assert_eq!(a.bounds.y, top - FRAME_PAD - HEADER_BAND);
        assert_eq!(a.bounds.x + a.bounds.w, right + FRAME_PAD);
        assert_eq!(a.bounds.y + a.bounds.h, bottom + FRAME_PAD);

        let empty = frames.get("Empty").expect("Empty has a frame");
        assert_eq!(
            empty.bounds,
            Rect {
                x: -FRAME_PAD,
                y: -FRAME_PAD - HEADER_BAND,
                w: EMPTY_W + 2.0 * FRAME_PAD,
                h: EMPTY_H + 2.0 * FRAME_PAD + HEADER_BAND,
            }
        );

        // Folder.md notes head their frame and are never cards.
        assert!(is_folder_note("A/B/B.md"));
        assert!(is_folder_note("Topic/Topic.md"));
        assert!(!is_folder_note("A/B/Delta.md"));
        assert!(!is_folder_note("Welcome.md"));
        assert!(!is_folder_note("A/A/B.md"));
        // A/B holds Delta and the C frame; B.md (placed at its own origin) does not count.
        let ab = frames.get("A/B").unwrap();
        let delta = index.notes["A/B/Delta.md"].placed;
        let c = frames.rect_in_parent("A/B/C").unwrap();
        let left = delta.x.min(c.x);
        assert_eq!(ab.bounds.x, left - FRAME_PAD);
        // Topic holds only Notes.md.
        let topic = frames.get("Topic").unwrap();
        let notes = index.notes["Topic/Notes.md"].placed;
        assert_eq!(topic.bounds.x, notes.x - FRAME_PAD);
        assert_eq!(topic.bounds.w, notes.w + 2.0 * FRAME_PAD);

        // The root's bounds are the bare union: no padding, no header.
        let root = frames.get("").unwrap();
        let welcome = index.notes["Welcome.md"].placed;
        assert!(contains(root.bounds, welcome));
        assert!(contains(root.bounds, frames.rect_in_parent("A").unwrap()));
        assert!(contains(
            root.bounds,
            frames.rect_in_parent("Topic").unwrap()
        ));
        assert_eq!(root.bounds.y, {
            let mut top = welcome.y;
            for rel in ["A", "Empty", "Topic"] {
                top = top.min(frames.rect_in_parent(rel).unwrap().y);
            }
            top
        });
    }
}
