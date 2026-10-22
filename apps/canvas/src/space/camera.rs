//! The canvas camera: one f64 view over the per-folder frames.
//!
//! A camera is `{focus folder, center in focus-local units, zoom in px per
//! focus-local unit}`. A point `p` of folder `g` lands on screen at
//! `canvas.center + ((g.off - f.off) + g.scale*p - f.scale*center) * (zoom / f.scale)`,
//! with the offset difference taken first and only the final screen delta
//! cast to f32. Re-parenting changes the focus without changing the picture,
//! so numbers stay bounded at any depth.

use eframe::egui;
use glam::DVec2;
use tapestry_vault::layout::Frame;

use super::frames::{EMPTY_H, EMPTY_W, Frames};

/// Zoom clamp, in px per focus-local unit (research A1).
pub const MIN_ZOOM: f64 = 0.02;
pub const MAX_ZOOM: f64 = 8.0;
/// Focus enters a child that fills at least this much of the canvas.
pub const ENTER_FILL: f64 = 0.85;
/// Focus exits to the parent when its own frame fills less than this.
pub const EXIT_FILL: f64 = 0.55;
/// Fly-to duration, ease-out cubic.
pub const FLY_SECONDS: f64 = 0.3;
/// Wheel zoom factor is `exp(scroll_y * WHEEL_ZOOM_RATE)` (same feel as ide.rs).
pub const WHEEL_ZOOM_RATE: f64 = 0.002;
/// At MAX_ZOOM a child that cannot reach ENTER_FILL is entered once it fills
/// this much (kept above EXIT_FILL so the switch cannot oscillate).
pub const REACH_FILL: f64 = 0.7;

#[derive(Debug, Clone, PartialEq)]
pub struct Camera {
    pub focus: String,
    pub center: DVec2,
    pub zoom: f64,
}

impl Default for Camera {
    fn default() -> Self {
        Camera {
            focus: String::new(),
            center: DVec2::ZERO,
            zoom: 1.0,
        }
    }
}

fn off(f: Frame) -> DVec2 {
    DVec2::new(f.x, f.y)
}

fn screen_center(canvas: egui::Rect) -> DVec2 {
    let c = canvas.center();
    DVec2::new(c.x as f64, c.y as f64)
}

impl Camera {
    /// The f64 screen offset from the canvas centre of `p` in folder `g`,
    /// with `f` the focus frame. Nothing is cast here.
    pub fn screen_delta(&self, f: Frame, g: Frame, p: DVec2) -> DVec2 {
        ((off(g) - off(f)) + g.scale * p - f.scale * self.center) * (self.zoom / f.scale)
    }

    /// The exact inverse of [`Camera::screen_delta`].
    // The plan's names: these map a screen point back, they do not convert self.
    #[allow(clippy::wrong_self_convention)]
    pub fn from_delta(&self, f: Frame, g: Frame, d: DVec2) -> DVec2 {
        ((off(f) - off(g)) + f.scale * self.center + d * (f.scale / self.zoom)) / g.scale
    }

    pub fn to_screen(&self, f: Frame, g: Frame, p: DVec2, canvas: egui::Rect) -> egui::Pos2 {
        let d = self.screen_delta(f, g, p);
        canvas.center() + egui::vec2(d.x as f32, d.y as f32)
    }

    // The plan's names: these map a screen point back, they do not convert self.
    #[allow(clippy::wrong_self_convention)]
    pub fn from_screen(&self, f: Frame, g: Frame, s: egui::Pos2, canvas: egui::Rect) -> DVec2 {
        let d = DVec2::new(s.x as f64, s.y as f64) - screen_center(canvas);
        self.from_delta(f, g, d)
    }

    /// Screen px per local unit of folder `g`.
    pub fn px_per_local(&self, f: Frame, g: Frame) -> f64 {
        self.zoom / f.scale * g.scale
    }

    /// Pans by a screen delta.
    pub fn pan_by(&mut self, delta: egui::Vec2) {
        self.center -= DVec2::new(delta.x as f64, delta.y as f64) / self.zoom;
    }

    /// Zooms by `factor` keeping the focus-local point under `at` fixed, with
    /// zoom clamped to [MIN_ZOOM, MAX_ZOOM]. Non-finite or non-positive
    /// factors are ignored.
    pub fn zoom_at(&mut self, f: Frame, at: egui::Pos2, canvas: egui::Rect, factor: f64) {
        if !factor.is_finite() || factor <= 0.0 || !at.is_finite() {
            return;
        }
        let before = self.from_screen(f, f, at, canvas);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let after = self.from_screen(f, f, at, canvas);
        self.center += before - after;
    }

    /// Makes `to` (frame `g`) the focus without moving anything on screen.
    pub fn reparent(&mut self, f: Frame, g: Frame, to: &str) {
        self.center = ((off(f) - off(g)) + f.scale * self.center) / g.scale;
        self.zoom = self.zoom / f.scale * g.scale;
        self.focus = to.to_owned();
    }

    /// How much of the canvas `rel`'s frame fills: the smaller of its
    /// width and height ratios (0 for an unknown folder).
    pub fn fill(&self, frames: &Frames, rel: &str, canvas: egui::Rect) -> f64 {
        let Some(ff) = frames.get(rel) else {
            return 0.0;
        };
        let k = self.px_per_local(frames.frame(&self.focus), ff.frame);
        let w = ff.bounds.w * k / canvas.width() as f64;
        let h = ff.bounds.h * k / canvas.height() as f64;
        let fill = w.min(h);
        if fill.is_finite() { fill } else { 0.0 }
    }

    /// Whether `rel`'s frame contains the canvas centre.
    fn holds_center(&self, frames: &Frames, rel: &str) -> bool {
        let Some(ff) = frames.get(rel) else {
            return false;
        };
        let p = self.from_delta(frames.frame(&self.focus), ff.frame, DVec2::ZERO);
        let b = ff.bounds;
        p.x >= b.x && p.x <= b.x + b.w && p.y >= b.y && p.y <= b.y + b.h
    }

    /// Whether the focus should move into child `rel`.
    fn enters(&self, frames: &Frames, rel: &str, canvas: egui::Rect) -> bool {
        if !self.holds_center(frames, rel) {
            return false;
        }
        let fill = self.fill(frames, rel, canvas);
        fill >= ENTER_FILL || (self.zoom >= MAX_ZOOM && fill >= REACH_FILL)
    }

    /// Re-parents after input: out while the focus fills less than
    /// EXIT_FILL, then into the deepest chain of children that hold the
    /// canvas centre and fill at least ENTER_FILL. Returns whether the focus
    /// changed. A focus missing from `frames` falls back to its nearest
    /// existing ancestor (the root at worst), keeping centre and zoom.
    pub fn update_focus(&mut self, frames: &Frames, canvas: egui::Rect) -> bool {
        let start = self.focus.clone();
        if frames.get(&self.focus).is_none() {
            self.focus = frames.nearest(&self.focus).to_owned();
            if !self.center.is_finite() {
                self.center = DVec2::ZERO;
            }
            self.zoom = clamp_zoom(self.zoom);
        }
        while !self.focus.is_empty() && self.fill(frames, &self.focus, canvas) < EXIT_FILL {
            let parent = frames
                .get(&self.focus)
                .and_then(|f| f.parent.clone())
                .unwrap_or_default();
            self.reparent(frames.frame(&self.focus), frames.frame(&parent), &parent);
        }
        while let Some(ff) = frames.get(&self.focus) {
            let next = ff
                .children
                .iter()
                .find(|c| self.enters(frames, c, canvas))
                .cloned();
            let Some(next) = next else {
                break;
            };
            let f = ff.frame;
            self.reparent(f, frames.frame(&next), &next);
        }
        self.focus != start
    }

    /// A camera on `rel`, its bounds centred and fitted to `margin` of the canvas.
    pub fn fit_folder(frames: &Frames, rel: &str, canvas: egui::Rect, margin: f64) -> Camera {
        let rel = frames.nearest(rel);
        let b = frames.get(rel).map_or(
            tapestry_vault::layout::Rect {
                x: 0.0,
                y: 0.0,
                w: EMPTY_W,
                h: EMPTY_H,
            },
            |f| f.bounds,
        );
        let zoom = margin * (canvas.width() as f64 / b.w).min(canvas.height() as f64 / b.h);
        Camera {
            focus: rel.to_owned(),
            center: DVec2::new(b.x + b.w / 2.0, b.y + b.h / 2.0),
            zoom: clamp_zoom(zoom),
        }
    }

    /// A camera on `point` of `folder` at `zoom` (clamped).
    pub fn centered_on(frames: &Frames, folder: &str, point: DVec2, zoom: f64) -> Camera {
        let known = frames.get(folder).is_some();
        Camera {
            focus: if known {
                folder.to_owned()
            } else {
                String::new()
            },
            center: if point.is_finite() {
                point
            } else {
                DVec2::ZERO
            },
            zoom: clamp_zoom(zoom),
        }
    }
}

/// Clamps a zoom to [MIN_ZOOM, MAX_ZOOM]; non-finite gives 1.0.
pub fn clamp_zoom(zoom: f64) -> f64 {
    if zoom.is_finite() {
        zoom.clamp(MIN_ZOOM, MAX_ZOOM)
    } else {
        1.0
    }
}

/// `1 - (1 - t)^3` for t clamped to [0, 1].
pub fn ease_out_cubic(t: f64) -> f64 {
    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        1.0
    };
    1.0 - (1.0 - t).powi(3)
}

/// An animated move between two cameras, run in the target's frame.
#[derive(Debug, Clone, PartialEq)]
pub struct Fly {
    pub from: Camera,
    pub to: Camera,
    pub start: f64,
}

impl Fly {
    /// `from` is re-expressed in `to.focus` so the whole flight is one frame.
    pub fn new(frames: &Frames, from: &Camera, to: Camera, now: f64) -> Fly {
        let mut from = from.clone();
        from.reparent(
            frames.frame(&from.focus),
            frames.frame(&to.focus),
            &to.focus,
        );
        Fly {
            from,
            to,
            start: now,
        }
    }

    /// The camera at `now`, and whether the flight is over.
    pub fn sample(&self, now: f64) -> (Camera, bool) {
        let t = (now - self.start) / FLY_SECONDS;
        if !t.is_finite() || t >= 1.0 {
            return (self.to.clone(), true);
        }
        if t <= 0.0 {
            return (self.from.clone(), false);
        }
        let e = ease_out_cubic(t);
        let center = self.from.center + (self.to.center - self.from.center) * e;
        let (z0, z1) = (self.from.zoom.ln(), self.to.zoom.ln());
        let zoom = (z0 + (z1 - z0) * e).exp();
        (
            Camera {
                focus: self.to.focus.clone(),
                center,
                zoom,
            },
            false,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::test_support::{canvas, deep_chain_view, index_of, nested_view};
    use tapestry_vault::layout::SUB_SCALE;

    fn corners(r: tapestry_vault::layout::Rect) -> [DVec2; 4] {
        [
            DVec2::new(r.x, r.y),
            DVec2::new(r.x + r.w, r.y),
            DVec2::new(r.x, r.y + r.h),
            DVec2::new(r.x + r.w, r.y + r.h),
        ]
    }

    fn assert_round_trip(camera: &Camera, f: Frame, g: Frame, p: DVec2) -> f64 {
        let back = camera.from_screen(f, g, camera.to_screen(f, g, p, canvas()), canvas());
        let err = (back - p).length();
        assert!(
            err <= 1e-9 * p.length().max(1.0),
            "{p:?} came back as {back:?} (error {err:e}) with {camera:?}"
        );
        err
    }

    #[test]
    fn round_trip_through_the_scanned_nested_vault_at_depth_three() {
        let index = index_of(&nested_view());
        let frames = Frames::build(&index, &|n| n.placed);

        assert_eq!(frames.get("").unwrap().depth, 0);
        assert_eq!(frames.get("A").unwrap().depth, 1);
        assert_eq!(frames.get("A/B").unwrap().depth, 2);
        assert_eq!(frames.get("A/B/C").unwrap().depth, 3);
        assert_eq!(
            frames.frame("A/B/C").scale,
            frames.frame("A/B").scale * SUB_SCALE
        );
        assert_eq!(frames.get("A/B/C").unwrap().parent.as_deref(), Some("A/B"));
        assert!(frames.get("A").unwrap().children.iter().any(|c| c == "A/B"));

        let gamma = index.notes["A/B/C/Gamma.md"].placed;
        let g = frames.frame("A/B/C");
        let root = Camera::default();
        let deep = Camera {
            focus: "A/B/C".into(),
            center: DVec2::new(gamma.x + gamma.w / 2.0, gamma.y + gamma.h / 2.0),
            zoom: 2.0,
        };
        for camera in [&root, &deep] {
            let f = frames.frame(&camera.focus);
            for p in corners(gamma) {
                assert_round_trip(camera, f, g, p);
            }
        }
        // The deep camera puts Gamma's centre on the canvas centre.
        let centre = deep.to_screen(g, g, deep.center, canvas());
        assert_eq!(centre, canvas().center());
    }

    fn cards(
        index: &tapestry_vault::VaultIndex,
    ) -> Vec<(String, String, tapestry_vault::layout::Rect)> {
        index
            .notes
            .values()
            .filter(|n| !crate::space::frames::is_folder_note(&n.rel))
            .map(|n| (n.rel.clone(), n.folder.clone(), n.placed))
            .collect()
    }

    #[test]
    fn round_trip_at_depths_zero_to_eight_with_far_offsets() {
        let index = index_of(&deep_chain_view(8, 1.0e6));
        let frames = Frames::build(&index, &|n| n.placed);
        let rels: Vec<String> = frames.by_rel.keys().cloned().collect();
        assert_eq!(rels.len(), 9);
        assert_eq!(frames.frame("L1").x, 1.0e6);
        assert_eq!(frames.frame("L1").y, -1.0e6);
        let all = cards(&index);
        for (d, rel) in rels.iter().enumerate() {
            assert_eq!(frames.get(rel).unwrap().depth, d);
            let camera = Camera::fit_folder(&frames, rel, canvas(), 1.0);
            let f = frames.frame(rel);
            let (mut worst, mut worst_px, mut checked) = (0.0f64, 0.0f64, 0);
            for level in &rels[d..] {
                let g = frames.frame(level);
                for (_, _, r) in all.iter().filter(|(_, folder, _)| folder == level) {
                    for p in corners(*r) {
                        // The f64 maths round-trips to 1e-9 local units.
                        let back = camera.from_delta(f, g, camera.screen_delta(f, g, p));
                        let err = (back - p).length() / p.length().max(1.0);
                        assert!(
                            err <= 1e-9,
                            "depth {d} {level}: {p:?} -> {back:?} ({err:e})"
                        );
                        worst = worst.max(err);
                        // Through egui's f32 screen point the loss is the final cast only.
                        let s = camera.to_screen(f, g, p, canvas());
                        let back = camera.from_screen(f, g, s, canvas());
                        let px = (back - p).length() * camera.px_per_local(f, g);
                        assert!(px <= 1e-3, "depth {d} {level}: {px:e} px through f32");
                        worst_px = worst_px.max(px);
                        checked += 1;
                    }
                }
            }
            assert_eq!(checked, 4 * (9 - d));
            println!(
                "depth {d}: worst f64 round trip {worst:e} (x max(1,|p|)), f32 screen {worst_px:e} px"
            );
        }
    }

    #[test]
    fn pan_one_pixel_a_thousand_times_has_no_drift_at_depth_three() {
        let index = index_of(&nested_view());
        let frames = Frames::build(&index, &|n| n.placed);
        let gamma = index.notes["A/B/C/Gamma.md"].placed;
        let g = frames.frame("A/B/C");
        let start = Camera::centered_on(
            &frames,
            "A/B/C",
            DVec2::new(gamma.x + 115.0, gamma.y + 75.0),
            1.37,
        );
        assert_eq!(start.focus, "A/B/C");
        let (mut steps, mut once) = (start.clone(), start.clone());
        for _ in 0..1000 {
            steps.pan_by(egui::vec2(1.0, 0.0));
        }
        once.pan_by(egui::vec2(1000.0, 0.0));
        let corner = DVec2::new(gamma.x, gamma.y);
        let a = steps.screen_delta(g, g, corner);
        let b = once.screen_delta(g, g, corner);
        assert!((a - b).length() <= 1e-3, "drift {:e} px", (a - b).length());
        let moved = steps.screen_delta(g, g, corner) - start.screen_delta(g, g, corner);
        assert!((moved - DVec2::new(1000.0, 0.0)).length() <= 1e-3);
    }

    #[test]
    fn zoom_at_keeps_the_point_under_the_pointer() {
        let index = index_of(&nested_view());
        let frames = Frames::build(&index, &|n| n.placed);
        let at = egui::pos2(130.0, 470.0);
        for rel in ["", "A/B/C"] {
            let f = frames.frame(rel);
            let mut camera = Camera::fit_folder(&frames, rel, canvas(), 0.9);
            for factor in [1.1, 0.5, 40.0, 1.0 / 40.0, 1.0e-6] {
                let before = camera.from_screen(f, f, at, canvas());
                camera.zoom_at(f, at, canvas(), factor);
                let after = camera.from_screen(f, f, at, canvas());
                assert!(
                    (after - before).length() <= 1e-9 * before.length().max(1.0),
                    "{rel}: x{factor} moved {before:?} to {after:?}"
                );
                assert!(
                    (MIN_ZOOM..=MAX_ZOOM).contains(&camera.zoom),
                    "{}",
                    camera.zoom
                );
            }
            camera.zoom_at(f, at, canvas(), 1000.0);
            assert_eq!(camera.zoom, MAX_ZOOM);
            let held = camera.clone();
            for bad in [f64::NAN, f64::INFINITY, 0.0, -2.0] {
                camera.zoom_at(f, at, canvas(), bad);
                assert_eq!(camera, held, "factor {bad} was not ignored");
            }
            camera.zoom_at(f, egui::pos2(f32::NAN, 1.0), canvas(), 1.1);
            assert_eq!(camera, held);
        }
    }

    #[test]
    fn reparent_changes_no_card_screen_rect() {
        let index = index_of(&nested_view());
        let frames = Frames::build(&index, &|n| n.placed);
        let all = cards(&index);
        let half = DVec2::new(400.0, 300.0);
        let deltas = |camera: &Camera| -> Vec<Option<[DVec2; 4]>> {
            let f = frames.frame(&camera.focus);
            all.iter()
                .map(|(_, folder, r)| {
                    let g = frames.frame(folder);
                    let c = corners(*r).map(|p| camera.screen_delta(f, g, p));
                    let on = c.iter().any(|d| d.x.abs() <= half.x && d.y.abs() <= half.y);
                    on.then_some(c)
                })
                .collect()
        };
        let same = |a: &[Option<[DVec2; 4]>], b: &[Option<[DVec2; 4]>]| {
            let mut seen = 0;
            for (x, y) in a.iter().zip(b) {
                if let (Some(x), Some(y)) = (x, y) {
                    for (p, q) in x.iter().zip(y) {
                        assert!((*p - *q).length() <= 1e-6, "{p:?} vs {q:?}");
                    }
                    seen += 1;
                }
            }
            seen
        };
        for (parent, child) in [("", "A"), ("A", "A/B"), ("A/B", "A/B/C")] {
            let mut camera = Camera::fit_folder(&frames, child, canvas(), 0.9);
            camera.reparent(frames.frame(child), frames.frame(parent), parent);
            let before = deltas(&camera);
            camera.reparent(frames.frame(parent), frames.frame(child), child);
            assert_eq!(camera.focus, child);
            let inside = deltas(&camera);
            assert!(
                same(&before, &inside) > 0,
                "{parent} -> {child}: no visible card"
            );
            camera.reparent(frames.frame(child), frames.frame(parent), parent);
            assert_eq!(camera.focus, parent);
            assert!(same(&before, &deltas(&camera)) > 0);
            // The f32 screen points agree to the last bit or one ulp.
            let f = frames.frame(&camera.focus);
            let gamma = index.notes["A/B/C/Gamma.md"].placed;
            let p = DVec2::new(gamma.x, gamma.y);
            let g = frames.frame("A/B/C");
            let s0 = camera.to_screen(f, g, p, canvas());
            let mut inner = camera.clone();
            inner.reparent(f, frames.frame(child), child);
            let s1 = inner.to_screen(frames.frame(child), g, p, canvas());
            assert!((s0 - s1).length() <= 1e-3, "{s0:?} vs {s1:?}");
        }
    }

    fn zoom_script(camera: &mut Camera, frames: &Frames, factors: &[f64]) -> usize {
        let mut changes = 0;
        for &k in factors {
            camera.zoom_at(frames.frame(&camera.focus), canvas().center(), canvas(), k);
            if camera.update_focus(frames, canvas()) {
                changes += 1;
            }
        }
        changes
    }

    /// A camera focused on `parent`, centred on `child`, with `child` filling `fill`.
    fn filling(frames: &Frames, parent: &str, child: &str, fill: f64) -> Camera {
        let c = frames.rect_in_parent(child).unwrap();
        let mut camera = Camera {
            focus: parent.into(),
            center: DVec2::new(c.x + c.w / 2.0, c.y + c.h / 2.0),
            zoom: 1.0,
        };
        camera.zoom = fill / camera.fill(frames, child, canvas());
        camera
    }

    #[test]
    fn hysteresis_holds_focus_near_the_thresholds() {
        let index = index_of(&nested_view());
        let frames = Frames::build(&index, &|n| n.placed);
        let alternate = |a: f64, b: f64| -> Vec<f64> {
            (0..100).map(|i| if i % 2 == 0 { a } else { b }).collect()
        };

        // Enter: A/B around ENTER_FILL, focus A.
        let mut camera = filling(&frames, "A", "A/B", ENTER_FILL * 0.99);
        assert!(!camera.update_focus(&frames, canvas()));
        assert_eq!(
            zoom_script(&mut camera, &frames, &alternate(1.01, 1.0 / 1.01)),
            0
        );
        assert_eq!(camera.focus, "A");
        let up = 1.01 / 0.99;
        assert_eq!(
            zoom_script(&mut camera, &frames, &alternate(up, 1.0 / up)),
            1
        );
        assert_eq!(camera.focus, "A/B");

        // Exit: A/B's own fill around EXIT_FILL, focus A/B.
        let k = EXIT_FILL * 1.01 / camera.fill(&frames, "A/B", canvas());
        assert_eq!(zoom_script(&mut camera, &frames, &[k]), 0);
        assert!((camera.fill(&frames, "A/B", canvas()) - EXIT_FILL * 1.01).abs() < 1e-9);
        assert_eq!(
            zoom_script(&mut camera, &frames, &alternate(1.0 / up, up)),
            1
        );
        assert_eq!(camera.focus, "A");

        // In past enter and out past exit: one change each way, camera restored.
        let start = filling(&frames, "A", "A/B", 0.5);
        let mut camera = start.clone();
        assert!(!camera.update_focus(&frames, canvas()));
        let steps = (0.95f64 / 0.5).ln() / 1.01f64.ln();
        let n = steps.ceil() as usize;
        assert_eq!(zoom_script(&mut camera, &frames, &vec![1.01; n]), 1);
        assert_eq!(camera.focus, "A/B");
        assert_eq!(zoom_script(&mut camera, &frames, &vec![1.0 / 1.01; n]), 1);
        assert_eq!(camera.focus, start.focus);
        assert!(
            (camera.center - start.center).length() <= 1e-9,
            "{camera:?} vs {start:?}"
        );
        assert!(
            (camera.zoom - start.zoom).abs() <= 1e-9,
            "{camera:?} vs {start:?}"
        );

        // A/B/C cannot reach ENTER_FILL under MAX_ZOOM from A/B: it is entered
        // at MAX_ZOOM once it fills REACH_FILL, still with one change each way.
        let mut camera = filling(&frames, "A/B", "A/B/C", 0.4);
        let at_max = camera.fill(&frames, "A/B/C", canvas()) * MAX_ZOOM / camera.zoom;
        assert!((REACH_FILL..ENTER_FILL).contains(&at_max), "{at_max}");
        assert_eq!(zoom_script(&mut camera, &frames, &vec![1.05; 40]), 1);
        assert_eq!(camera.focus, "A/B/C");
        assert_eq!(
            zoom_script(&mut camera, &frames, &alternate(1.0 / 1.01, 1.01)),
            0
        );
        let mut changes = 0;
        while camera.focus == "A/B/C" {
            let before = camera.fill(&frames, "A/B/C", canvas());
            changes += zoom_script(&mut camera, &frames, &[1.0 / 1.05]);
            if camera.focus != "A/B/C" {
                assert!(before / 1.05 < EXIT_FILL + 1e-12, "left C at fill {before}");
            }
        }
        assert_eq!(changes, 1);
        assert_eq!(camera.focus, "A/B");
        assert_eq!(
            zoom_script(&mut camera, &frames, &alternate(1.01, 1.0 / 1.01)),
            0
        );
    }

    #[test]
    fn update_focus_recovers_a_missing_folder() {
        let index = index_of(&nested_view());
        let frames = Frames::build(&index, &|n| n.placed);
        let mut camera = Camera {
            focus: "A/B/Gone/Deeper".into(),
            center: DVec2::new(f64::NAN, 0.0),
            zoom: f64::INFINITY,
        };
        camera.update_focus(&frames, canvas());
        assert!(frames.get(&camera.focus).is_some(), "{camera:?}");
        assert!(camera.center.is_finite() && (MIN_ZOOM..=MAX_ZOOM).contains(&camera.zoom));
    }

    #[test]
    fn fly_eases_out_and_lands_exactly() {
        let index = index_of(&nested_view());
        let frames = Frames::build(&index, &|n| n.placed);
        let root = Camera::default();
        let target = Camera::fit_folder(&frames, "A/B", canvas(), 0.9);
        let fly = Fly::new(&frames, &root, target.clone(), 10.0);
        assert_eq!(fly.from.focus, "A/B");

        let (start, done) = fly.sample(10.0);
        assert!(!done);
        assert_eq!(start, fly.from);
        // The start view shows exactly what the root camera showed.
        let welcome = index.notes["Welcome.md"].placed;
        let p = DVec2::new(welcome.x, welcome.y);
        let a = root.screen_delta(Frame::ROOT, Frame::ROOT, p);
        let b = start.screen_delta(frames.frame("A/B"), Frame::ROOT, p);
        assert!((a - b).length() <= 1e-6);

        assert_eq!(ease_out_cubic(0.5), 0.875);
        let (mid, done) = fly.sample(10.0 + FLY_SECONDS / 2.0);
        assert!(!done);
        let (z0, z1) = (fly.from.zoom.ln(), target.zoom.ln());
        assert!(((mid.zoom.ln() - z0) / (z1 - z0) - 0.875).abs() <= 1e-9);
        let c = fly.from.center + (target.center - fly.from.center) * 0.875;
        assert!((mid.center - c).length() <= 1e-9 * c.length().max(1.0));

        for t in [FLY_SECONDS, FLY_SECONDS + 1.0] {
            let (end, done) = fly.sample(10.0 + t);
            assert!(done);
            assert_eq!(end, target);
        }
    }
}
