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
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::frames::Frames;
    use crate::space::test_support::{canvas, index_of, nested_view};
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
}
