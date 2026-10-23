//! Folder frame chrome: the rounded region every non-root folder draws
//! behind its cards, with its name in the header band.
//!
//! Frames are the quietest layer (UI-SPEC Color): a tinted ground, a
//! hairline outline that follows the folder frame ladder, and the folder's
//! name. They are painted before the edges and the cards.

use eframe::egui;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Stroke, StrokeKind, vec2};

use super::FRAME_FILL;
use super::cards::{DISPLAY_PT, quantize_pt};
use super::frames::{FolderFrame, HEADER_BAND};
use super::pick::Drawn;

/// The frame's corner radius in local units; on screen it is clamped to
/// [FRAME_RADIUS_MIN_PX, FRAME_RADIUS_MAX_PX].
pub const FRAME_RADIUS: f32 = 16.0;
pub const FRAME_RADIUS_MIN_PX: f32 = 2.0;
pub const FRAME_RADIUS_MAX_PX: f32 = 16.0;
/// The folder name's left inset inside the header band, in local units.
pub const HEADER_INSET: f32 = 16.0;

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

/// One folder's frame from its `Item::Frame` entry `d`: the rounded fill,
/// the outline, and the folder name in the header band at
/// `quantize_pt(DISPLAY_PT × px per local)` in the title family.
pub fn paint_frame(painter: &egui::Painter, d: &Drawn, frame: &FolderFrame, state: FrameState) {
    let r = d.rect;
    let ppl = d.px_per_local;
    let radius = (FRAME_RADIUS * ppl).clamp(FRAME_RADIUS_MIN_PX, FRAME_RADIUS_MAX_PX);
    painter.rect(r, radius, FRAME_FILL, outline(state), StrokeKind::Inside);

    let band = (HEADER_BAND as f32 * ppl).min(r.height());
    let header = egui::Rect::from_min_size(r.min, vec2(r.width(), band));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::Space;
    use crate::space::camera::Camera;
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
}
