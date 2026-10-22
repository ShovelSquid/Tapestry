//! Note cards painted with the egui painter at their on-screen size.
//!
//! Text is never mesh-scaled: every galley is laid out at a size quantized
//! to 12 steps per octave and drawn at exactly that size, so it stays crisp
//! at every zoom without churning the font atlas.

use eframe::egui;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Stroke, StrokeKind, pos2, vec2};
use tapestry_vault::index::NoteMeta;

use super::pick::{CARD_PAD, Drawn, Lod, TITLE_ROW};

/// Base sizes at one px per local unit (UI-SPEC typography).
pub const BODY_PT: f32 = 14.0;
pub const TITLE_PT: f32 = 20.0;
#[expect(dead_code, reason = "edge labels arrive in 03-07")]
pub const LABEL_PT: f32 = 12.0;
pub const DISPLAY_PT: f32 = 26.0;
/// Text quantized below this is not drawn.
pub const TEXT_FLOOR_PT: f32 = 6.0;
/// Raised from research's 128 so MAX_ZOOM 8 never shrinks Display 26 text.
pub const TEXT_CEIL_PT: f32 = 208.0;
pub const STEPS_PER_OCTAVE: f32 = 12.0;

/// The gap between the title row and the rule, and the rule and the body,
/// in local units.
const RULE_GAP: f64 = 4.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardState {
    Idle,
    Hover,
    Selected,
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

fn stroke(state: CardState) -> Stroke {
    match state {
        CardState::Idle => Stroke::new(1.2, crate::MUTED),
        CardState::Hover => Stroke::new(1.6, crate::INK),
        CardState::Selected => Stroke::new(2.0, crate::INK),
    }
}

/// One card by its level of detail: a FAINT block under 8 px; a SHEET card
/// with the stroke ladder and the title from 8 px; the rule from 40 px.
pub fn paint_card(painter: &egui::Painter, d: &Drawn, note: &NoteMeta, state: CardState) {
    let r = d.rect;
    if d.lod == Lod::Block {
        let size = r.size().max(vec2(2.0, 2.0));
        painter.rect_filled(egui::Rect::from_center_size(r.center(), size), 0.0, crate::FAINT);
        return;
    }
    let ppl = d.px_per_local;
    let radius = (12.0 * ppl).clamp(2.0, 14.0);
    painter.rect(r, radius, crate::SHEET, stroke(state), StrokeKind::Inside);

    let painter = painter.with_clip_rect(r.intersect(painter.clip_rect()));
    let pad = CARD_PAD as f32 * ppl;
    let inner_w = r.width() - 2.0 * pad;
    if inner_w <= 0.0 {
        return;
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
    if d.lod == Lod::Full {
        let y = r.min.y + ((CARD_PAD + TITLE_ROW + RULE_GAP) as f32 * ppl).round() + 0.5;
        painter.line_segment(
            [pos2(r.min.x + pad, y), pos2(r.max.x - pad, y)],
            Stroke::new(1.0, crate::INK),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::camera::MAX_ZOOM;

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
