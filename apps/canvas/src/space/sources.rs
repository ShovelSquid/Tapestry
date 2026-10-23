//! Source cards: notes research brought in, drawn so they read as what they
//! are (UI-SPEC "What counts as a source card").
//!
//! A note is a source card when `tapestry_source_meta::read` gives a record;
//! it is suggested while `suggested` is true and kept otherwise. The record
//! is read once per snapshot (never per frame), behind a cheap text
//! prefilter (research Pattern 5). Suggested cards are drawn quieter than
//! the user's notes: a dashed outline and a `Suggested` footer.

use std::collections::BTreeMap;
use std::sync::Arc;

use eframe::egui;
use egui::{FontId, Rect, Shape, Stroke, pos2};
use tapestry_source_meta::SourceMeta;
use tapestry_vault::VaultIndex;

use super::cards::{self, LABEL_PT};
use super::pick::{CARD_PAD, Drawn, Lod};

/// The footer block of a source card, in local units: an 8 gap above the
/// RULE_LINE hairline (inset 12 both sides), a 4 gap, then the 20 row. The
/// body of a source card ends FOOTER_LOCAL above the bottom padding.
pub const FOOTER_GAP: f64 = 8.0;
pub const FOOTER_HAIRLINE_INSET: f64 = 12.0;
pub const FOOTER_ROW_GAP: f64 = 4.0;
pub const FOOTER_ROW: f64 = 20.0;
pub const FOOTER_LOCAL: f64 = 33.0;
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

/// The footer's left text.
pub fn footer_label(meta: &SourceMeta, _offset_ms: i64) -> String {
    if meta.suggested {
        return COPY_SUGGESTED.to_owned();
    }
    String::new()
}

/// The footer of a source card at Full LOD: the RULE_LINE hairline, then
/// the row with the left text and, from BUTTON_MIN_PT, the buttons. `None`
/// when the footer text is under the text floor.
pub fn paint_footer(
    painter: &egui::Painter,
    d: &Drawn,
    meta: &SourceMeta,
    look: CardLook,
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
    let place = |text: &str, color: egui::Color32, right: Option<f32>| {
        let galley = painter.layout_no_wrap(text.to_owned(), FontId::proportional(q), color);
        let size = galley.size();
        let x = match right {
            Some(right) => right - size.x,
            None => r.min.x + pad,
        };
        let at = pos2(x, row_y - size.y / 2.0);
        painter.galley(at, galley, color);
        Rect::from_min_size(at, size)
    };
    let label = place(&footer_label(meta, local_offset(meta)), crate::FAINT, None);
    let mut buttons = Vec::new();
    if q >= BUTTON_MIN_PT {
        let right = r.max.x - pad;
        let gap = (BUTTON_GAP * ppl) as f32;
        if look == CardLook::Suggested {
            let dismiss = place(COPY_DISMISS, crate::MUTED, Some(right));
            let keep = place(COPY_KEEP, crate::INK, Some(dismiss.min.x - gap));
            buttons.push((FooterButton::Keep, keep.expand(BUTTON_HIT_PAD)));
            buttons.push((FooterButton::Dismiss, dismiss.expand(BUTTON_HIT_PAD)));
        }
    }
    Some(SourceFooter { label, buttons })
}

/// The local time zone's offset at the card's found time (0 without one).
pub fn local_offset(_meta: &SourceMeta) -> i64 {
    0
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::test_support::{index_of, research_view};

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
