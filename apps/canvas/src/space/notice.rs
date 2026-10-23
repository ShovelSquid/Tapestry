//! One notice at a time at the bottom of the canvas: what an undo did, or
//! why a write failed (UI-SPEC Notices and Copywriting Contract).

use eframe::egui;

use super::interact::Op;

pub const COPY_WRITE_FAILED: &str =
    "Couldn’t save that change. Check that the vault folder is writable, then try again.";
pub const COPY_CREATE_FAILED: &str =
    "Couldn’t create a note here. Check that the folder is writable, then try again.";
pub const COPY_CONFLICT: &str = "This note changed outside Tapestry. It has been reloaded; try again.";
pub const COPY_UNDO_CONFLICT: &str =
    "Can’t undo: a note changed since. Your files were left as they are.";
pub const COPY_LINK_REFUSED: &str =
    "Couldn’t link there. Drop on another note’s paragraph, list item, quote, or table.";
pub const COPY_REMOVED: &str = "Connection removed.";
pub const COPY_RESEARCH_FAILED: &str =
    "Couldn’t add the sources research found. Check that the vault folder is writable.";
pub const COPY_SOURCE_KEPT: &str = "Source kept.";
pub const COPY_SOURCE_DISMISSED: &str = "Source dismissed. It won’t be suggested again.";

pub const INFO_SECONDS: f64 = 3.0;
pub const ERROR_SECONDS: f64 = 6.0;
pub const FADE_SECONDS: f64 = 0.2;
/// Above the canvas bottom edge (UI-SPEC lg).
const LIFT: f32 = 24.0;

pub fn undid(op: Op) -> String {
    format!("Undid {}.", op.label())
}

pub fn redid(op: Op) -> String {
    format!("Redid {}.", op.label())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeKind {
    Info,
    Error,
}

/// The notice's text button.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoticeAction {
    Undo,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Notice {
    pub text: String,
    pub kind: NoticeKind,
    pub action: Option<NoticeAction>,
    shown_at: f64,
    /// Seconds spent hovered, and the start of a hover in progress.
    paused_for: f64,
    hovered_since: Option<f64>,
}

impl Notice {
    pub fn new(text: impl Into<String>, kind: NoticeKind, now: f64) -> Self {
        Notice {
            text: text.into(),
            kind,
            action: None,
            shown_at: now,
            paused_for: 0.0,
            hovered_since: None,
        }
    }

    pub fn info(text: impl Into<String>, now: f64) -> Self {
        Self::new(text, NoticeKind::Info, now)
    }

    pub fn error(text: impl Into<String>, now: f64) -> Self {
        Self::new(text, NoticeKind::Error, now)
    }

    pub fn with_action(mut self, action: NoticeAction) -> Self {
        self.action = Some(action);
        self
    }

    fn life(&self) -> f64 {
        match self.kind {
            NoticeKind::Info => INFO_SECONDS,
            NoticeKind::Error => ERROR_SECONDS,
        }
    }

    /// Unhovered seconds shown by `now`.
    fn elapsed(&self, now: f64) -> f64 {
        let hovering = self.hovered_since.map_or(0.0, |h| (now - h).max(0.0));
        now - self.shown_at - self.paused_for - hovering
    }

    /// Starts or ends a hover; the timer stands still while hovered.
    pub fn hover(&mut self, now: f64, hovered: bool) {
        match (hovered, self.hovered_since) {
            (true, None) => self.hovered_since = Some(now),
            (false, Some(since)) => {
                self.paused_for += (now - since).max(0.0);
                self.hovered_since = None;
            }
            _ => {}
        }
    }

    /// 1 for its life, then fading to 0 over FADE_SECONDS; held at 1 while
    /// hovered (unless already gone).
    pub fn visible_alpha(&self, now: f64, hovered: bool) -> f32 {
        let t = self.elapsed(now);
        if t >= self.life() + FADE_SECONDS {
            0.0
        } else if hovered || t <= self.life() {
            1.0
        } else {
            (1.0 - (t - self.life()) / FADE_SECONDS) as f32
        }
    }

    pub fn expired(&self, now: f64) -> bool {
        self.elapsed(now) >= self.life() + FADE_SECONDS
    }

    /// Bottom-centre of `canvas`, 24 px above its edge: SHEET fill, 1 px
    /// RULE_LINE, radius 8, 8 × 16 margin, 14 pt INK text and an optional
    /// 14 pt INK text button. Returns the button's action when clicked.
    pub fn paint(&mut self, ui: &egui::Ui, canvas: egui::Rect, now: f64) -> Option<NoticeAction> {
        let hovered = self.hovered_since.is_some();
        let alpha = self.visible_alpha(now, hovered);
        if alpha <= 0.0 {
            return None;
        }
        let mut clicked = None;
        let at = egui::pos2(canvas.center().x, canvas.max.y - LIFT);
        let area = egui::Area::new(egui::Id::new("space-notice"))
            .order(egui::Order::Foreground)
            .pivot(egui::Align2::CENTER_BOTTOM)
            .fixed_pos(at)
            .constrain_to(canvas)
            .show(ui.ctx(), |ui| {
                ui.multiply_opacity(alpha);
                egui::Frame::new()
                    .fill(crate::SHEET)
                    .stroke(egui::Stroke::new(1.0, crate::RULE_LINE))
                    .corner_radius(8)
                    .inner_margin(egui::Margin::symmetric(16, 8))
                    .show(ui, |ui| {
                        ui.set_max_width((canvas.width() - 64.0).max(120.0));
                        ui.horizontal(|ui| {
                            ui.label(egui::RichText::new(&self.text).size(14.0).color(crate::INK));
                            if let Some(action) = self.action {
                                let label = match action {
                                    NoticeAction::Undo => "Undo",
                                };
                                let button = egui::Button::new(
                                    egui::RichText::new(label).size(14.0).color(crate::INK),
                                )
                                .frame(false);
                                if ui.add(button).clicked() {
                                    clicked = Some(action);
                                }
                            }
                        });
                    });
            });
        self.hover(now, area.response.contains_pointer());
        ui.ctx().request_repaint();
        clicked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn notices_expire_fade_and_pause_on_hover() {
        let info = Notice::info(undid(Op::MoveCard), 0.0);
        assert_eq!(info.text, "Undid move card.");
        assert_eq!(info.visible_alpha(2.9, false), 1.0);
        assert_eq!(info.visible_alpha(3.0, false), 1.0);
        let fading = info.visible_alpha(3.1, false);
        assert!(fading > 0.0 && fading < 1.0, "{fading}");
        assert_eq!(info.visible_alpha(3.2, false), 0.0);
        assert!(info.expired(3.2) && !info.expired(3.1));

        let error = Notice::error(COPY_WRITE_FAILED, 0.0);
        assert_eq!(error.visible_alpha(6.0, false), 1.0);
        assert!(error.visible_alpha(6.1, false) < 1.0);
        assert_eq!(error.visible_alpha(6.2, false), 0.0);

        // Hovered from 2.9 s: still shown at 4 s, and the clock resumes
        // where it stood once the pointer leaves.
        let mut hovered = Notice::info(redid(Op::CreateNote), 0.0);
        assert_eq!(hovered.text, "Redid create note.");
        hovered.hover(2.9, true);
        assert_eq!(hovered.visible_alpha(4.0, true), 1.0);
        assert!(!hovered.expired(4.0));
        hovered.hover(4.0, false);
        assert_eq!(hovered.visible_alpha(4.1, false), 1.0);
        assert!(hovered.visible_alpha(4.15, false) < 1.0);
        assert!(hovered.expired(4.35));

        // One at a time: a new notice replaces the old one.
        let mut slot = Some(Notice::info("first", 0.0));
        assert_eq!(slot.as_ref().map(|n| n.kind), Some(NoticeKind::Info));
        slot = Some(Notice::error(COPY_CONFLICT, 1.0));
        assert_eq!(slot.as_ref().map(|n| n.text.as_str()), Some(COPY_CONFLICT));
        let undo = Notice::info("x", 0.0).with_action(NoticeAction::Undo);
        assert_eq!(undo.action, Some(NoticeAction::Undo));
    }

    #[test]
    fn copy_uses_curly_apostrophes() {
        for copy in [
            COPY_WRITE_FAILED,
            COPY_CREATE_FAILED,
            COPY_UNDO_CONFLICT,
            COPY_LINK_REFUSED,
            COPY_SOURCE_DISMISSED,
        ] {
            assert!(copy.contains('’') && !copy.contains('\''), "{copy}");
        }
        assert_eq!(
            COPY_UNDO_CONFLICT,
            "Can’t undo: a note changed since. Your files were left as they are."
        );
    }
}
