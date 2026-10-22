//! Writing inside a card: one screen-space `TextEdit` over the edited
//! card's body, laid out by the painter's own job builder, and autosaved
//! through the Store's `WriteBody` with the hash of the file it came from
//! (research Pattern 6).
//!
//! The buffer holds the body only; the frontmatter never enters it, and
//! nothing here touches the file system.

use std::sync::Arc;

use eframe::egui;
use egui::Galley;
use egui::text::{CCursor, CCursorRange};
use tapestry_vault::VaultCmd;
use tapestry_vault::index::NoteMeta;
use tapestry_vault::layout::fnv1a64;

use super::interact::{WriteKind, WriteRequest};

/// Idle time after the last keystroke before the body is saved.
pub const AUTOSAVE_SECONDS: f64 = 0.4;

/// How long a conflict action stays armed for its second click.
pub const ARM_SECONDS: f64 = 3.0;

/// The empty body's placeholder, in FAINT.
pub const COPY_PLACEHOLDER: &str = "Start writing…";
pub const COPY_CONFLICT_STRIP: &str = "Changed outside Tapestry. Your edits aren’t saved yet.";
pub const COPY_LOAD_FILE: &str = "Load the file";
pub const COPY_LOAD_ARMED: &str = "Discard my edits?";
pub const COPY_KEEP_MINE: &str = "Keep my version";
pub const COPY_KEEP_ARMED: &str = "Replace the file?";

/// The two ways out of a conflict, each confirmed by a second click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConflictAction {
    /// Replace the buffer with the disk text.
    LoadFile,
    /// Write the buffer over the outside change.
    KeepMine,
}

/// The note changed on disk while the buffer held unsaved text.
#[derive(Debug, Clone, PartialEq)]
pub struct Conflict {
    /// The body on disk now, and the hash of the whole file.
    pub disk_text: String,
    pub disk_hash: u64,
    /// The action a first click armed, and when.
    pub armed: Option<(ConflictAction, f64)>,
}

impl Conflict {
    /// `action` was clicked once within the last ARM_SECONDS.
    pub fn is_armed(&self, action: ConflictAction, now: f64) -> bool {
        self.armed
            .is_some_and(|(a, at)| a == action && (0.0..=ARM_SECONDS).contains(&(now - at)))
    }

    /// The button copy for `action` at `now`.
    pub fn label(&self, action: ConflictAction, now: f64) -> &'static str {
        match (action, self.is_armed(action, now)) {
            (ConflictAction::LoadFile, false) => COPY_LOAD_FILE,
            (ConflictAction::LoadFile, true) => COPY_LOAD_ARMED,
            (ConflictAction::KeepMine, false) => COPY_KEEP_MINE,
            (ConflictAction::KeepMine, true) => COPY_KEEP_ARMED,
        }
    }
}

/// The edited card's buffer and its save state.
#[derive(Debug, Clone, PartialEq)]
pub struct CardEditor {
    pub rel: String,
    /// The body as typed.
    pub text: String,
    /// The body as last read or saved.
    pub saved: String,
    /// The hash of the file `saved` belongs to; a save expects it.
    pub base_hash: u64,
    /// The time of the last keystroke.
    pub changed_at: f64,
    /// A save is on its way to the Store.
    pub saving: bool,
    pub conflict: Option<Conflict>,
    /// A cursor (char index) to place, with focus, on the next frame.
    pub cursor: Option<usize>,
    /// The last save failed: autosave waits for the next keystroke.
    pub failed: bool,
}

impl CardEditor {
    /// The body after the frontmatter, with `cursor` (a char index) or the
    /// end of the body to start at.
    pub fn open(note: &NoteMeta, cursor: Option<usize>) -> CardEditor {
        let body = note.text.get(note.body_start..).unwrap_or_default().to_owned();
        let end = body.chars().count();
        CardEditor {
            rel: note.rel.clone(),
            saved: body.clone(),
            text: body,
            base_hash: note.hash,
            changed_at: 0.0,
            saving: false,
            conflict: None,
            cursor: Some(cursor.map_or(end, |c| c.min(end))),
            failed: false,
        }
    }

    /// The buffer changed at `now`.
    pub fn edited(&mut self, now: f64) {
        self.changed_at = now;
        self.failed = false;
    }

    pub fn is_dirty(&self) -> bool {
        self.text != self.saved
    }

    fn save_request(&mut self) -> WriteRequest {
        self.saving = true;
        WriteRequest {
            kind: WriteKind::SaveBody {
                rel: self.rel.clone(),
            },
            cmds: vec![VaultCmd::WriteBody {
                rel: self.rel.clone(),
                body: self.text.clone(),
                base_hash: self.base_hash,
            }],
        }
    }

    /// The autosave: one write once the buffer has been idle for
    /// AUTOSAVE_SECONDS, never while a save runs or a conflict shows.
    pub fn due_save(&mut self, now: f64) -> Option<WriteRequest> {
        let idle = now - self.changed_at >= AUTOSAVE_SECONDS;
        (self.is_dirty() && idle && !self.saving && !self.failed && self.conflict.is_none())
            .then(|| self.save_request())
    }

    /// The save on exit: now, without waiting for idle.
    pub fn flush(&mut self) -> Option<WriteRequest> {
        (self.is_dirty() && !self.saving && self.conflict.is_none()).then(|| self.save_request())
    }

    /// The Store wrote `sent`; `after` is the whole file it left.
    pub fn on_saved(&mut self, sent: &str, after: Option<&str>) {
        self.saving = false;
        self.saved = sent.to_owned();
        if let Some(after) = after {
            self.base_hash = fnv1a64(after.as_bytes());
        }
    }

    /// The save was refused or failed: the buffer stays as typed.
    pub fn on_save_failed(&mut self) {
        self.saving = false;
        self.failed = true;
    }

    /// The Store refused the save because the file changed: the buffer
    /// stays, autosave pauses, and the strip opens with the disk text as
    /// soon as a snapshot holds it (`note`, if it already does).
    pub fn on_save_conflict(&mut self, note: Option<&NoteMeta>) {
        self.on_save_failed();
        if let Some(note) = note {
            self.on_snapshot(note);
        }
    }

    /// A snapshot holds `note`. When its file changed and no save is on its
    /// way, a clean buffer takes the disk body silently; a dirty one keeps
    /// its text and opens the conflict strip.
    pub fn on_snapshot(&mut self, note: &NoteMeta) {
        if note.hash == self.base_hash {
            // The file is back to what the buffer came from.
            self.conflict = None;
            return;
        }
        if self.saving {
            return;
        }
        let disk = note.text.get(note.body_start..).unwrap_or_default();
        if !self.is_dirty() {
            self.text = disk.to_owned();
            self.saved = disk.to_owned();
            self.base_hash = note.hash;
            self.conflict = None;
            let end = self.text.chars().count();
            if let Some(c) = &mut self.cursor {
                *c = (*c).min(end);
            }
        } else if self.conflict.as_ref().is_none_or(|c| c.disk_hash != note.hash) {
            self.conflict = Some(Conflict {
                disk_text: disk.to_owned(),
                disk_hash: note.hash,
                armed: None,
            });
        }
    }

    /// A click on a conflict action at `now`: the first arms it for
    /// ARM_SECONDS, a second within that acts. Load the file takes the disk
    /// text; Keep my version writes the buffer over the disk file's hash.
    pub fn click_conflict(&mut self, action: ConflictAction, now: f64) -> Option<WriteRequest> {
        let conflict = self.conflict.as_mut()?;
        if !conflict.is_armed(action, now) {
            conflict.armed = Some((action, now));
            return None;
        }
        let Conflict {
            disk_text,
            disk_hash,
            ..
        } = self.conflict.take()?;
        self.base_hash = disk_hash;
        self.saved = disk_text;
        self.failed = false;
        match action {
            ConflictAction::LoadFile => {
                self.text = self.saved.clone();
                self.cursor = Some(self.text.chars().count());
                None
            }
            ConflictAction::KeepMine => self.flush(),
        }
    }

    /// Leaving edit mode: the save, now.
    pub fn exit(&mut self) -> Option<WriteRequest> {
        self.flush()
    }
}

/// The edited card's TextEdit id.
pub fn editor_id(rel: &str) -> egui::Id {
    egui::Id::new(("space-card-editor", rel))
}

/// Puts `char_index` as the cursor of the TextEdit `id` and focuses it.
fn place_cursor(ui: &egui::Ui, id: egui::Id, char_index: usize) {
    let mut state = egui::TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    state
        .cursor
        .set_char_range(Some(CCursorRange::one(CCursor::new(char_index))));
    state.store(ui.ctx(), id);
    ui.memory_mut(|m| m.request_focus(id));
}

/// The conflict strip at the top of `area`: FRAME_FILL, 8 px vertical and
/// 12-local horizontal padding, the 12 pt MUTED copy and two 12 pt INK text
/// buttons (DESTRUCTIVE while armed, underlined on hover). Returns the
/// height it took and the write a confirmed Keep my version sends.
pub fn show_conflict_strip(
    ui: &mut egui::Ui,
    editor: &mut CardEditor,
    area: egui::Rect,
    ppl: f32,
    now: f64,
) -> (f32, Option<WriteRequest>) {
    let Some(conflict) = &editor.conflict else {
        return (0.0, None);
    };
    let labels = [ConflictAction::LoadFile, ConflictAction::KeepMine]
        .map(|a| (a, conflict.label(a, now), conflict.is_armed(a, now)));
    let mut clicked = None;
    let builder = egui::UiBuilder::new()
        .max_rect(area)
        .id_salt(("space-conflict-strip", &editor.rel));
    let height = ui
        .scope_builder(builder, |ui| {
            ui.set_clip_rect(area.intersect(ui.clip_rect()));
            let side = (12.0 * ppl).round().clamp(0.0, 127.0) as i8;
            egui::Frame::NONE
                .fill(super::FRAME_FILL)
                .inner_margin(egui::Margin::symmetric(side, 8))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(COPY_CONFLICT_STRIP).size(12.0).color(crate::MUTED),
                        )
                        .wrap(),
                    );
                    ui.horizontal_wrapped(|ui| {
                        for (action, label, armed) in labels {
                            let color = if armed { super::DESTRUCTIVE } else { crate::INK };
                            let response = ui.add(
                                egui::Label::new(egui::RichText::new(label).size(12.0).color(color))
                                    .selectable(false)
                                    .sense(egui::Sense::click()),
                            );
                            if response.hovered() {
                                let r = response.rect;
                                ui.painter().line_segment(
                                    [r.left_bottom(), r.right_bottom()],
                                    egui::Stroke::new(1.0, color),
                                );
                                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                            }
                            if response.clicked() {
                                clicked = Some(action);
                            }
                        }
                    });
                })
                .response
                .rect
                .height()
        })
        .inner;
    let write = clicked.and_then(|action| editor.click_conflict(action, now));
    (height, write)
}

/// The in-card editor over `body_rect` (screen space): a vertical scroll
/// area clipped to the body holding one frameless multiline TextEdit laid
/// out by `layouter` at `q` pt. A text change marks the buffer edited.
pub fn show_editor(
    ui: &mut egui::Ui,
    editor: &mut CardEditor,
    body_rect: egui::Rect,
    q: f32,
    layouter: &mut dyn FnMut(&egui::Ui, &dyn egui::TextBuffer, f32) -> Arc<Galley>,
    now: f64,
) -> egui::text_edit::TextEditOutput {
    let id = editor_id(&editor.rel);
    let mut output = None;
    let builder = egui::UiBuilder::new()
        .max_rect(body_rect)
        .id_salt(("space-card-editor-ui", &editor.rel));
    ui.scope_builder(builder, |ui| {
        ui.set_clip_rect(body_rect.intersect(ui.clip_rect()));
        if let Some(c) = editor.cursor.take() {
            place_cursor(ui, id, c);
        }
        egui::ScrollArea::vertical()
            .id_salt(("space-card-editor-scroll", &editor.rel))
            .auto_shrink([false, false])
            .max_height(body_rect.height())
            .show(ui, |ui| {
                // Enter and Tab keep indentation; compare only when they ran.
                let keyed = ui.input(|i| {
                    i.events.iter().any(|e| {
                        matches!(
                            e,
                            egui::Event::Key {
                                key: egui::Key::Enter | egui::Key::Tab,
                                pressed: true,
                                ..
                            }
                        )
                    })
                });
                let before = keyed.then(|| editor.text.clone());
                crate::edit::keys(ui, id, &mut editor.text, None);
                let out = egui::TextEdit::multiline(&mut editor.text)
                    .id(id)
                    .font(egui::FontId::proportional(q))
                    .frame(egui::Frame::NONE)
                    .desired_width(body_rect.width())
                    .desired_rows(1)
                    .min_size(egui::vec2(body_rect.width(), body_rect.height()))
                    .layouter(layouter)
                    .show(ui);
                let changed = out.response.changed()
                    || before.is_some_and(|b| b != editor.text);
                if changed {
                    editor.edited(now);
                }
                if editor.text.is_empty() {
                    let job = egui::text::LayoutJob::simple(
                        COPY_PLACEHOLDER.to_owned(),
                        egui::FontId::proportional(q),
                        crate::FAINT,
                        body_rect.width(),
                    );
                    let galley = ui.fonts_mut(|f| f.layout_job(job));
                    ui.painter().galley(out.galley_pos, galley, crate::FAINT);
                }
                output = Some(out);
            });
    });
    output.expect("the editor was shown")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::Space;
    use crate::space::interact::EditCursor;
    use crate::space::test_support::{Headless, canvas, index_of, nested_view};
    use crate::shell::{NavigationKind, NavigationTarget};

    fn beta_editor() -> CardEditor {
        let view = nested_view();
        let index = index_of(&view);
        CardEditor::open(&index.notes["A/Beta.md"], None)
    }

    #[test]
    fn autosave_fires_once_after_idle_not_per_keystroke() {
        let mut ed = beta_editor();
        let base = ed.base_hash;
        assert_eq!(ed.cursor, Some(ed.text.chars().count()));
        assert!(!ed.text.contains("x: 300"), "the frontmatter stays out: {:?}", ed.text);
        for (i, t) in [0.0, 0.1, 0.2, 0.3].into_iter().enumerate() {
            ed.text.push_str(&format!(" word{i}"));
            ed.edited(t);
        }
        assert_eq!(ed.due_save(0.5), None);
        assert_eq!(ed.due_save(0.69), None);
        let request = ed.due_save(0.71).expect("one save after 0.4 s idle");
        assert_eq!(
            request,
            WriteRequest {
                kind: WriteKind::SaveBody {
                    rel: "A/Beta.md".into()
                },
                cmds: vec![VaultCmd::WriteBody {
                    rel: "A/Beta.md".into(),
                    body: ed.text.clone(),
                    base_hash: base,
                }],
            }
        );
        // In flight: no second save.
        assert_eq!(ed.due_save(0.8), None);
        assert_eq!(ed.flush(), None);
        let sent = ed.text.clone();
        let after = format!("---\nx: 300\ny: 0\n---\n{sent}");
        ed.on_saved(&sent, Some(&after));
        assert_eq!(ed.base_hash, fnv1a64(after.as_bytes()));
        assert!(!ed.is_dirty() && !ed.saving);
        assert_eq!(ed.due_save(2.0), None);
    }

    #[test]
    fn a_failed_save_keeps_the_buffer_and_waits_for_the_next_keystroke() {
        let mut ed = beta_editor();
        ed.text.push_str("more");
        ed.edited(0.0);
        assert!(ed.due_save(0.5).is_some());
        ed.on_save_failed();
        assert!(ed.is_dirty() && ed.text.ends_with("more"));
        assert_eq!(ed.due_save(1.0), None, "no retry every frame");
        ed.text.push('!');
        ed.edited(1.0);
        assert!(ed.due_save(1.5).is_some());
    }

    /// `note` as another app would leave it with `body` after its frontmatter.
    fn changed(note: &NoteMeta, body: &str) -> NoteMeta {
        let mut n = note.clone();
        let text = format!("{}{body}", &note.text[..note.body_start]);
        n.hash = fnv1a64(text.as_bytes());
        n.text = text.into();
        n
    }

    fn beta() -> NoteMeta {
        index_of(&nested_view()).notes["A/Beta.md"].clone()
    }

    #[test]
    fn clean_buffer_takes_the_disk_text() {
        let note = beta();
        let mut ed = CardEditor::open(&note, Some(3));
        ed.cursor = None;
        // The same file: nothing changes.
        ed.on_snapshot(&note);
        assert_eq!(ed.text, &note.text[note.body_start..]);
        let disk = changed(&note, "Rewritten in Obsidian.\n");
        ed.on_snapshot(&disk);
        assert_eq!(ed.text, "Rewritten in Obsidian.\n");
        assert_eq!(ed.saved, ed.text);
        assert_eq!(ed.base_hash, disk.hash);
        assert_eq!(ed.conflict, None);
        assert_eq!(ed.due_save(10.0), None, "nothing to save");
    }

    #[test]
    fn conflict_strip_appears_when_the_file_changes_while_dirty() {
        let note = beta();
        let mut ed = CardEditor::open(&note, None);
        ed.text.push_str("My unsaved line.\n");
        ed.edited(0.0);
        let typed = ed.text.clone();
        let disk = changed(&note, "Rewritten in Obsidian.\n");
        ed.on_snapshot(&disk);
        assert_eq!(ed.text, typed, "the buffer is kept");
        assert_eq!(ed.base_hash, note.hash);
        let conflict = ed.conflict.clone().expect("the strip opens");
        assert_eq!(conflict.disk_text, "Rewritten in Obsidian.\n");
        assert_eq!(conflict.disk_hash, disk.hash);
        assert_eq!(ed.due_save(5.0), None, "autosave pauses");
        assert_eq!(ed.flush(), None, "nothing is written over the outside change");
        assert!(COPY_CONFLICT_STRIP.contains('’'), "curly apostrophe");

        // A refused save opens it too, once a snapshot has the disk text.
        let mut ed = CardEditor::open(&note, None);
        ed.text.push('!');
        ed.edited(0.0);
        assert!(ed.due_save(1.0).is_some());
        ed.on_save_conflict(None);
        assert!(!ed.saving && ed.conflict.is_none());
        assert_eq!(ed.due_save(2.0), None);
        ed.on_snapshot(&disk);
        assert!(ed.conflict.is_some());
    }

    #[test]
    fn conflict_actions_need_two_clicks_within_three_seconds() {
        let note = beta();
        let disk = changed(&note, "Rewritten in Obsidian.\n");
        let dirty = || {
            let mut ed = CardEditor::open(&note, None);
            ed.text = "Mine.\n".into();
            ed.edited(0.0);
            ed.on_snapshot(&disk);
            assert!(ed.conflict.is_some());
            ed
        };
        let label = |ed: &CardEditor, a, now| ed.conflict.as_ref().unwrap().label(a, now);

        // Load the file: arm, then act within 3 s.
        let mut ed = dirty();
        assert_eq!(label(&ed, ConflictAction::LoadFile, 10.0), "Load the file");
        assert_eq!(ed.click_conflict(ConflictAction::LoadFile, 10.0), None);
        assert_eq!(label(&ed, ConflictAction::LoadFile, 10.5), "Discard my edits?");
        assert_eq!(label(&ed, ConflictAction::KeepMine, 10.5), "Keep my version");
        assert_eq!(ed.text, "Mine.\n", "the first click changes nothing");
        assert_eq!(ed.click_conflict(ConflictAction::LoadFile, 11.0), None);
        assert_eq!(ed.text, "Rewritten in Obsidian.\n");
        assert_eq!(ed.conflict, None);
        assert_eq!(ed.base_hash, disk.hash);
        assert!(!ed.is_dirty());

        // Too late: the second click only arms it again.
        let mut ed = dirty();
        ed.click_conflict(ConflictAction::LoadFile, 10.0);
        assert_eq!(label(&ed, ConflictAction::LoadFile, 13.5), "Load the file");
        assert_eq!(ed.click_conflict(ConflictAction::LoadFile, 13.5), None);
        assert_eq!(ed.text, "Mine.\n");
        assert_eq!(label(&ed, ConflictAction::LoadFile, 13.6), "Discard my edits?");
        ed.click_conflict(ConflictAction::LoadFile, 14.0);
        assert_eq!(ed.text, "Rewritten in Obsidian.\n");

        // The other action's click does not confirm this one.
        let mut ed = dirty();
        ed.click_conflict(ConflictAction::LoadFile, 10.0);
        assert_eq!(ed.click_conflict(ConflictAction::KeepMine, 10.5), None);
        assert!(ed.conflict.is_some());
        assert_eq!(label(&ed, ConflictAction::KeepMine, 10.6), "Replace the file?");

        // Keep my version: the second click writes over the disk file's hash.
        let mut ed = dirty();
        assert_eq!(ed.click_conflict(ConflictAction::KeepMine, 20.0), None);
        let write = ed.click_conflict(ConflictAction::KeepMine, 21.0).expect("a write");
        assert_eq!(
            write.cmds,
            vec![VaultCmd::WriteBody {
                rel: "A/Beta.md".into(),
                body: "Mine.\n".into(),
                base_hash: disk.hash,
            }]
        );
        assert_eq!(ed.conflict, None);
        assert!(ed.saving);
    }

    #[test]
    fn exit_flushes_the_save() {
        let mut ed = beta_editor();
        let base = ed.base_hash;
        ed.text.push_str("Typed just now.");
        ed.edited(5.0);
        assert_eq!(ed.due_save(5.1), None, "not idle yet");
        let write = ed.exit().expect("exit saves at once");
        assert_eq!(write.kind, WriteKind::SaveBody { rel: "A/Beta.md".into() });
        assert!(matches!(
            &write.cmds[..],
            [VaultCmd::WriteBody { body, base_hash, .. }] if body.ends_with("Typed just now.") && *base_hash == base
        ));
        // A clean editor has nothing to flush.
        assert_eq!(beta_editor().exit(), None);
    }

    #[test]
    fn ime_rect_is_inside_the_edited_card() {
        let view = nested_view();
        let mut space = Space::default();
        let target = NavigationTarget::new(NavigationKind::Note, "A/Beta.md");
        assert!(space.navigate_now(&view, target));
        space.prepare(&view, canvas(), 0.0);
        let index = index_of(&view);
        space.request_edit(&index, "A/Beta.md", EditCursor::End);
        assert_eq!(space.editor.as_ref().map(|e| e.rel.as_str()), Some("A/Beta.md"));
        let h = Headless::new();
        let mut ime = None;
        let mut body = None;
        for frame in 0..2 {
            let mut output = h.ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(canvas()),
                    time: Some(frame as f64 * 0.02),
                    ..Default::default()
                },
                |ui| {
                    space.show(ui, &view);
                },
            );
            output.textures_delta.clear();
            ime = output.platform_output.ime;
            let d = space.items.iter().find(|d| {
                matches!(&d.item, crate::space::pick::Item::Card { rel } if rel == "A/Beta.md")
            });
            body = d.and_then(crate::space::cards::body_area);
        }
        let body = body.expect("Beta's body is on screen");
        let ime = ime.expect("the focused editor reports IME output");
        assert!(body.contains_rect(ime.rect), "{:?} in {body:?}", ime.rect);
        let cursor = ime.cursor_rect.center();
        assert!(body.contains(cursor), "{cursor:?} in {body:?}");
    }
}
