//! The description field: the one place a connection's description is
//! typed, for a `[[` link inserted while writing (03-06) and for a
//! connection dragged between cards or edited later (03-07).
//!
//! Text is checked only by `links::validate_description`, so the field and
//! the Store can never disagree about what a description may hold.

use eframe::egui;
use tapestry_vault::links::{self, LinkError};

pub const COPY_DESC_PLACEHOLDER: &str = "Describe this connection";
pub const COPY_DESC_EMPTY: &str = "A connection needs a description.";
pub const COPY_DESC_FORBIDDEN: &str = "Descriptions can’t contain [ ] | ` %% or <!--.";
pub const COPY_HELPER_CREATE: &str = "Enter to connect · Esc to cancel";
pub const COPY_HELPER_EDIT: &str = "Enter to save · Esc to cancel";
/// The popup's width (UI-SPEC).
pub const FIELD_WIDTH: f32 = 280.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DescribeMode {
    /// A new connection.
    Create,
    /// An existing description, prefilled and all selected.
    Edit,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DescribeOutcome {
    /// The normalized description.
    Submit(String),
    Cancel,
}

#[derive(Debug, Clone, PartialEq)]
pub struct DescriptionField {
    pub text: String,
    pub mode: DescribeMode,
    /// Why the last submit was refused, until the text changes.
    pub message: Option<&'static str>,
    /// The text the message was given for.
    last_text: String,
    /// The field has had the keyboard (focus and, when editing, the
    /// selection are set up until then).
    focused: bool,
}

impl DescriptionField {
    pub fn new(mode: DescribeMode, text: impl Into<String>) -> Self {
        let text = text.into();
        DescriptionField {
            last_text: text.clone(),
            text,
            mode,
            message: None,
            focused: false,
        }
    }

    /// Drops the message once the text has changed since it was shown.
    pub fn refresh(&mut self) {
        if self.text != self.last_text {
            self.message = None;
            self.last_text = self.text.clone();
        }
    }

    /// The description to use, or `None` with the reason in `message`.
    pub fn submit(&mut self) -> Option<String> {
        self.refresh();
        match links::validate_description(&self.text) {
            Ok(description) => {
                self.message = None;
                Some(description)
            }
            Err(LinkError::EmptyDescription) => {
                self.message = Some(COPY_DESC_EMPTY);
                None
            }
            Err(_) => {
                self.message = Some(COPY_DESC_FORBIDDEN);
                None
            }
        }
    }

    pub fn helper(&self) -> &'static str {
        match self.mode {
            DescribeMode::Create => COPY_HELPER_CREATE,
            DescribeMode::Edit => COPY_HELPER_EDIT,
        }
    }

    /// The field in a popup at `at` (screen space): a single-line 14 pt
    /// TextEdit, then the 12 pt helper in FAINT, or the refusal in MUTED
    /// until the text changes. Enter submits a valid description; Esc
    /// cancels. The field is modal while shown, so it takes both keys.
    pub fn show(&mut self, ctx: &egui::Context, id: egui::Id, at: egui::Pos2) -> Option<DescribeOutcome> {
        let (enter, escape) = ctx.input_mut(|i| {
            (
                i.consume_key(egui::Modifiers::NONE, egui::Key::Enter),
                i.consume_key(egui::Modifiers::NONE, egui::Key::Escape),
            )
        });
        if escape {
            return Some(DescribeOutcome::Cancel);
        }
        egui::Area::new(id.with("area"))
            .order(egui::Order::Foreground)
            .fixed_pos(at)
            .show(ctx, |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(FIELD_WIDTH);
                    // Until the field has the keyboard (an Area's first
                    // frame only measures its contents).
                    if !self.focused {
                        ui.memory_mut(|m| m.request_focus(id));
                        if self.mode == DescribeMode::Edit {
                            let mut state = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
                            let all = egui::text::CCursorRange::two(
                                egui::text::CCursor::new(0),
                                egui::text::CCursor::new(self.text.chars().count()),
                            );
                            state.cursor.set_char_range(Some(all));
                            state.store(ctx, id);
                        }
                    }
                    egui::TextEdit::singleline(&mut self.text)
                        .id(id)
                        .font(egui::FontId::proportional(14.0))
                        .hint_text(COPY_DESC_PLACEHOLDER)
                        .desired_width(f32::INFINITY)
                        .show(ui);
                    self.focused |= ui.memory(|m| m.has_focus(id));
                    self.refresh();
                    let (line, color) = match self.message {
                        Some(message) => (message, crate::MUTED),
                        None => (self.helper(), crate::FAINT),
                    };
                    ui.label(egui::RichText::new(line).size(12.0).color(color));
                });
            });
        if enter {
            return self.submit().map(DescribeOutcome::Submit);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn description_field_blocks_empty_and_forbidden_text() {
        let mut field = DescriptionField::new(DescribeMode::Create, "   ");
        assert_eq!(field.helper(), "Enter to connect · Esc to cancel");
        assert_eq!(field.submit(), None);
        assert_eq!(field.message, Some(COPY_DESC_EMPTY));
        assert!(COPY_DESC_EMPTY.starts_with("A connection needs"));
        field.text = "a|b".into();
        assert_eq!(field.submit(), None);
        assert_eq!(field.message, Some("Descriptions can’t contain [ ] | ` %% or <!--."));
        // Editing the text clears the message.
        field.text.push('c');
        field.refresh();
        assert_eq!(field.message, None);
        for bad in ["[x", "x]", "a`b", "50%% done", "<!-- x"] {
            field.text = bad.into();
            assert_eq!(field.submit(), None, "{bad}");
            assert_eq!(field.message, Some(COPY_DESC_FORBIDDEN), "{bad}");
        }
        field.text = " deep  note ".into();
        assert_eq!(field.submit(), Some("deep note".into()));
        assert_eq!(field.message, None);
        assert_eq!(
            DescriptionField::new(DescribeMode::Edit, "old").helper(),
            "Enter to save · Esc to cancel"
        );
    }

    #[test]
    fn the_field_submits_on_enter_and_cancels_on_esc() {
        let ctx = crate::space::test_support::Headless::new().ctx;
        let id = egui::Id::new("describe-test");
        let mut field = DescriptionField::new(DescribeMode::Create, "");
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let mut frame = |events: Vec<egui::Event>, field: &mut DescriptionField| {
            let mut outcome = None;
            let mut output = ctx.run_ui(
                egui::RawInput {
                    events,
                    ..Default::default()
                },
                |ui| outcome = field.show(ui.ctx(), id, egui::pos2(10.0, 10.0)),
            );
            output.textures_delta.clear();
            outcome
        };
        // An Area's first frame only measures it; the field has the
        // keyboard from the next.
        assert_eq!(frame(Vec::new(), &mut field), None);
        assert_eq!(frame(Vec::new(), &mut field), None);
        assert!(ctx.memory(|m| m.has_focus(id)), "focused on open");
        assert_eq!(frame(vec![key(egui::Key::Enter)], &mut field), None);
        assert_eq!(field.message, Some(COPY_DESC_EMPTY));
        assert_eq!(frame(vec![egui::Event::Text("the deep note".into())], &mut field), None);
        assert_eq!(field.message, None, "typing clears it");
        assert_eq!(
            frame(vec![key(egui::Key::Enter)], &mut field),
            Some(DescribeOutcome::Submit("the deep note".into()))
        );
        assert_eq!(
            frame(vec![key(egui::Key::Escape)], &mut field),
            Some(DescribeOutcome::Cancel)
        );
    }
}
