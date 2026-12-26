//! Writing inside a card: one screen-space `TextEdit` over the edited
//! card's body, laid out by the painter's own job builder, and autosaved
//! through the Store's `WriteBody` with the hash of the file it came from
//! (research Pattern 6).
//!
//! The buffer holds the body only; the frontmatter never enters it, and
//! nothing here touches the file system.

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui;
use egui::Galley;
use egui::text::{CCursor, CCursorRange, LayoutJob, TextFormat, TextWrapping};
use tapestry_vault::index::{NoteMeta, key};
use tapestry_vault::layout::fnv1a64;
use tapestry_vault::links::LinkError;
use tapestry_vault::{VaultCmd, VaultIndex};

use super::describe::{DescribeMode, DescriptionField};
use super::interact::{WriteKind, WriteRequest};
use crate::shell::{self, NavigationKind, PaletteAction};
use crate::vault_host::VaultView;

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
/// The `[[` popup with nothing to offer (the Cmd-K palette's copy).
pub const COPY_NO_MATCH: &str = "No matches. Try a different search.";
/// The `[[` popup's width and visible rows (UI-SPEC).
pub const POPUP_WIDTH: f32 = 320.0;
pub const POPUP_ROWS: usize = 8;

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
    /// The caret as a byte offset into `text`, as last drawn.
    pub caret: usize,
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
            caret: 0,
            failed: false,
        }
    }

    /// Gives the editor the keyboard back with the caret where it was.
    pub fn refocus(&mut self) {
        let at = floor_boundary(&self.text, self.caret);
        self.cursor = Some(self.text[..at].chars().count());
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
            // A world merged what another device wrote into this save: the
            // buffer takes the merged text, unless typing went on since.
            let body = &after[tapestry_vault::frontmatter::body_start(after)..];
            if body != sent && self.text == sent {
                self.take(body.to_owned());
            }
        }
    }

    /// The buffer becomes `text` (from the disk), the caret kept on the
    /// same words: shifted by what changed before it.
    fn take(&mut self, text: String) {
        let old = &self.text;
        let prefix = old.bytes().zip(text.bytes()).take_while(|(a, b)| a == b).count();
        let suffix = old.bytes().rev().zip(text.bytes().rev()).take_while(|(a, b)| a == b).count();
        let suffix = suffix.min(old.len() - prefix).min(text.len() - prefix);
        let caret = if self.caret <= prefix {
            self.caret
        } else if self.caret >= old.len() - suffix {
            self.caret + text.len() - old.len()
        } else {
            text.len() - suffix
        };
        self.caret = floor_boundary(&text, caret.min(text.len()));
        self.cursor = Some(text[..self.caret].chars().count());
        self.saved = text.clone();
        self.text = text;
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
            if crate::vault_host::world_open() {
                self.take(disk.to_owned());
            } else {
                self.text = disk.to_owned();
                self.saved = disk.to_owned();
                let end = self.text.chars().count();
                if let Some(c) = &mut self.cursor {
                    *c = (*c).min(end);
                }
            }
            self.base_hash = note.hash;
            self.conflict = None;
        } else if crate::vault_host::world_open() {
            // The next save merges with what changed, keyed by the version
            // the buffer came from: nothing to ask.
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

/// The largest char boundary of `text` at or before `byte`.
fn floor_boundary(text: &str, byte: usize) -> usize {
    let mut at = byte.min(text.len());
    while !text.is_char_boundary(at) {
        at -= 1;
    }
    at
}

/// The byte offset of char index `c` in `text`.
fn byte_of(text: &str, c: usize) -> usize {
    text.char_indices().nth(c).map_or(text.len(), |(b, _)| b)
}

/// An open `[[` before the caret: its byte start and the query typed after
/// it. None once the link is closed, a line ends, or the text after `[[`
/// is link syntax (`]`, `[`, `|`, `#`, `^`) rather than a search.
pub fn link_query(text: &str, cursor_byte: usize) -> Option<(usize, String)> {
    let before = text.get(..cursor_byte)?;
    let start = before.as_bytes().windows(2).rposition(|w| w == [b'[', b'['])?;
    let query = &before[start + 2..];
    if query.contains(['\n', ']', '[', '|', '#', '^']) {
        return None;
    }
    Some((start, query.to_owned()))
}

/// A note the popup offers: `(rel, title, folder)`.
pub type Candidate = (String, String, String);

/// The notes `[[query` can link to from `editing_rel`, ranked by the Cmd-K
/// palette's matcher (one ranking behaviour app-wide).
pub fn candidates(view: &VaultView, editing_rel: &str, query: &str) -> Vec<Candidate> {
    let Some(snapshot) = &view.snapshot else {
        return Vec::new();
    };
    let by_key: HashMap<String, &NoteMeta> = snapshot
        .index
        .notes
        .values()
        .map(|n| (key(&n.rel), n))
        .collect();
    let entries: Vec<_> = shell::palette_entries(view, &[])
        .into_iter()
        .filter(|e| matches!(&e.action, PaletteAction::Navigate(t) if t.kind == NavigationKind::Note))
        .collect();
    shell::fuzzy_rank(query, &entries)
        .into_iter()
        .filter_map(|i| {
            let PaletteAction::Navigate(target) = &entries[i].action else {
                return None;
            };
            let note = by_key.get(&target.key)?;
            (note.rel != editing_rel).then(|| (note.rel.clone(), note.title.clone(), note.folder.clone()))
        })
        .collect()
}

/// Where the `[[` popup is in its flow.
#[derive(Debug, Clone, PartialEq)]
pub enum CompleteStage {
    /// Choosing a note.
    Pick,
    /// `target` was chosen; its description is being typed.
    Describe {
        target: String,
        field: DescriptionField,
    },
}

/// The `[[` autocomplete beside the edited card.
#[derive(Debug, Clone, PartialEq)]
pub struct LinkComplete {
    /// The byte where `[[` starts in the buffer.
    pub start: usize,
    pub query: String,
    pub selected: usize,
    pub stage: CompleteStage,
    /// The ranked notes for `query` in the current snapshot.
    pub rows: Vec<Candidate>,
    /// Screen point 4 px below the caret's row.
    pub anchor: egui::Pos2,
    /// The selection moved by a key this frame: scroll it into view.
    moved: bool,
}

impl LinkComplete {
    pub fn new(start: usize, query: String) -> Self {
        LinkComplete {
            start,
            query,
            selected: 0,
            stage: CompleteStage::Pick,
            rows: Vec::new(),
            anchor: egui::Pos2::ZERO,
            moved: false,
        }
    }

    /// Re-ranks against `view`, keeping the selection in range.
    pub fn refresh(&mut self, view: &VaultView, editing_rel: &str) {
        self.rows = candidates(view, editing_rel, &self.query);
        self.clamp();
    }

    pub fn clamp(&mut self) {
        self.selected = self.selected.min(self.rows.len().saturating_sub(1));
    }

    /// The no-match copy when there is nothing to pick.
    pub fn empty_copy(&self) -> Option<&'static str> {
        self.rows.is_empty().then_some(COPY_NO_MATCH)
    }

    /// Up (-1) or Down (+1).
    pub fn step(&mut self, by: isize) {
        let last = self.rows.len().saturating_sub(1);
        self.selected = self.selected.saturating_add_signed(by).min(last);
        self.moved = true;
    }

    /// Picks row `row`: the popup becomes the description field.
    pub fn pick(&mut self, row: usize) -> bool {
        let Some((rel, ..)) = self.rows.get(row) else {
            return false;
        };
        self.selected = row;
        self.stage = CompleteStage::Describe {
            target: rel.clone(),
            field: DescriptionField::new(DescribeMode::Create, ""),
        };
        true
    }

    /// The byte just past `[[query` in the buffer.
    pub fn end(&self) -> usize {
        self.start + 2 + self.query.len()
    }
}

/// Replaces `[[query` with the described link the shared builder makes for
/// `target` (escaped pipe on a table line) and puts the cursor after it.
pub fn insert_link(
    editor: &mut CardEditor,
    complete: &LinkComplete,
    index: &VaultIndex,
    target: &str,
    description: &str,
    now: f64,
) -> Result<(), LinkError> {
    let text = &editor.text;
    let start = floor_boundary(text, complete.start);
    let end = floor_boundary(text, complete.end()).max(start);
    let line_start = text[..start].rfind('\n').map_or(0, |i| i + 1);
    let line_end = text[start..].find('\n').map_or(text.len(), |i| start + i);
    let in_table = text[line_start..line_end].trim().starts_with('|');
    let link = index.build_link(target, None, description, in_table)?;
    editor.text.replace_range(start..end, &link);
    let after = start + link.len();
    editor.caret = after;
    editor.cursor = Some(editor.text[..after].chars().count());
    editor.edited(now);
    Ok(())
}

/// Takes Up, Down, Enter and Esc out of this frame's input (before the
/// card's TextEdit sees them) for the open `[[` popup.
pub fn take_popup_keys(ui: &egui::Ui) -> Vec<egui::Key> {
    let mut keys = Vec::new();
    ui.input_mut(|i| {
        i.events.retain(|e| match e {
            egui::Event::Key {
                key: key @ (egui::Key::ArrowUp | egui::Key::ArrowDown | egui::Key::Enter | egui::Key::Escape),
                pressed,
                ..
            } => {
                if *pressed {
                    keys.push(*key);
                }
                false
            }
            _ => true,
        });
    });
    keys
}

/// The `[[` popup at `complete.anchor`: up to POPUP_ROWS rows of title
/// (14 pt) and folder (12 pt FAINT monospace), the full path in a tooltip,
/// or the no-match copy. Returns a clicked row.
pub fn show_popup(ctx: &egui::Context, id: egui::Id, complete: &mut LinkComplete, root: &std::path::Path) -> Option<usize> {
    let mut clicked = None;
    let moved = std::mem::take(&mut complete.moved);
    egui::Area::new(id)
        .order(egui::Order::Foreground)
        .fixed_pos(complete.anchor)
        .show(ctx, |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_width(POPUP_WIDTH);
                if let Some(copy) = complete.empty_copy() {
                    ui.label(egui::RichText::new(copy).size(14.0));
                    return;
                }
                let row_h = ui.spacing().interact_size.y.max(14.0 * 1.4) + ui.spacing().item_spacing.y;
                egui::ScrollArea::vertical()
                    .max_height(POPUP_ROWS as f32 * row_h)
                    .show(ui, |ui| {
                        for (i, (rel, title, folder)) in complete.rows.iter().enumerate() {
                            let mut job = LayoutJob::default();
                            job.append(title, 0.0, TextFormat::simple(egui::FontId::proportional(14.0), crate::INK));
                            if !folder.is_empty() {
                                job.append(
                                    &format!("    {folder}"),
                                    0.0,
                                    TextFormat::simple(egui::FontId::monospace(12.0), crate::FAINT),
                                );
                            }
                            job.wrap = TextWrapping {
                                max_width: POPUP_WIDTH - 2.0 * ui.spacing().button_padding.x,
                                max_rows: 1,
                                break_anywhere: true,
                                overflow_character: Some('…'),
                            };
                            let path = root.join(rel).display().to_string();
                            let response = ui.selectable_label(i == complete.selected, job).on_hover_text(path);
                            if moved && i == complete.selected {
                                response.scroll_to_me(None);
                            }
                            if response.clicked() {
                                clicked = Some(i);
                            }
                        }
                    });
            });
        });
    clicked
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
                if let Some(range) = out.cursor_range {
                    editor.caret = byte_of(&editor.text, range.primary.index.0);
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
    fn link_query_detects_an_open_double_bracket() {
        assert_eq!(link_query("see [[gam", 9), Some((4, "gam".into())));
        let closed = "see [[gam]] x";
        assert_eq!(link_query(closed, closed.find(" x").unwrap()), None);
        assert_eq!(link_query("see [[ga\nm", 11), None, "a newline ends it");
        let open = "x[[";
        assert_eq!(link_query(&open[1..], 2), Some((0, String::new())));
        assert_eq!(link_query("a [[b|c", 7), None, "an alias is typed by hand");
        assert_eq!(link_query("a [[b#c", 7), None);
        // Only the text before the caret counts.
        assert_eq!(link_query("see [[gam and more", 9), Some((4, "gam".into())));
        assert_eq!(link_query("plain text", 5), None);
        assert_eq!(link_query("é [[x", 2), None, "not a char boundary");
    }

    #[test]
    fn autocomplete_ranks_with_the_palette_matcher_and_clamps_selection() {
        let view = nested_view();
        let rows = candidates(&view, "A/Beta.md", "gam");
        assert_eq!(
            rows.first(),
            Some(&("A/B/C/Gamma.md".to_owned(), "Gamma".to_owned(), "A/B/C".to_owned()))
        );
        // Exactly fuzzy_rank's order over the palette's note entries.
        let entries: Vec<_> = shell::palette_entries(&view, &[])
            .into_iter()
            .filter(|e| matches!(&e.action, PaletteAction::Navigate(t) if t.kind == NavigationKind::Note))
            .collect();
        use crate::shell::fuzzy_rank as palette_rank;
        let ranked: Vec<String> = palette_rank("gam", &entries)
            .into_iter()
            .filter_map(|i| match &entries[i].action {
                PaletteAction::Navigate(t) => Some(t.key.clone()),
                _ => None,
            })
            .filter(|k| k != &key("A/Beta.md"))
            .collect();
        let keys: Vec<String> = rows.iter().map(|r| key(&r.0)).collect();
        assert_eq!(keys, ranked);
        // The edited note is never offered.
        assert!(candidates(&view, "A/B/C/Gamma.md", "gam").iter().all(|r| r.0 != "A/B/C/Gamma.md"));

        let names = ["Alpha", "Beta", "Gamma", "Delta", "Epsilon"];
        let texts: Vec<(String, String)> =
            names.iter().map(|n| (format!("A/{n}.md"), format!("{n}\n"))).collect();
        let small = crate::space::test_support::view_of(
            &["A"],
            texts.iter().map(|(r, t)| (r.as_str(), t.as_str())).collect(),
        );
        let mut c = LinkComplete::new(0, String::new());
        c.refresh(&small, "A/Beta.md");
        assert_eq!(c.rows.len(), 4, "an empty query lists the other notes");
        assert_eq!(c.selected, 0, "the first row is selected");
        c.selected = 3;
        c.query = "epsil".into();
        c.refresh(&small, "A/Beta.md");
        assert_eq!(c.rows.len(), 1);
        assert_eq!(c.selected, 0, "clamped");
        c.step(1);
        assert_eq!(c.selected, 0);
        c.query = "zzqq".into();
        c.refresh(&small, "A/Beta.md");
        assert!(c.rows.is_empty());
        assert_eq!(c.empty_copy(), Some("No matches. Try a different search."));
        assert!(!c.pick(0));
    }

    #[test]
    fn picking_a_note_and_describing_inserts_the_shared_builder_output() {
        let view = nested_view();
        let index = index_of(&view);
        let describe = |before: &str, after: &str, in_table: bool| {
            let mut ed = CardEditor::open(&index.notes["A/Alpha.md"], None);
            ed.text = format!("{before}{after}");
            ed.caret = before.len();
            let (start, query) = link_query(&ed.text, ed.caret).expect("an open link");
            let mut c = LinkComplete::new(start, query);
            c.refresh(&view, "A/Alpha.md");
            assert_eq!(c.rows[0].0, "A/B/C/Gamma.md");
            assert!(c.pick(c.selected));
            let CompleteStage::Describe { target, field } = &mut c.stage else {
                panic!("the description field follows a pick");
            };
            assert_eq!(target, "A/B/C/Gamma.md");
            assert_eq!(field.helper(), "Enter to connect · Esc to cancel");
            field.text = "the deep note".into();
            let description = field.submit().expect("a valid description");
            let target = target.clone();
            insert_link(&mut ed, &c, &index, &target, &description, 2.0).unwrap();
            let link = index.build_link("A/B/C/Gamma.md", None, "the deep note", in_table).unwrap();
            let prefix = &before[..start];
            assert_eq!(ed.text, format!("{prefix}{link}{after}"));
            assert_eq!(ed.cursor, Some(format!("{prefix}{link}").chars().count()));
            assert_eq!(ed.changed_at, 2.0);
            assert!(ed.is_dirty());
            link
        };
        let link = describe("Alpha links [[gam", "", false);
        assert!(link.ends_with("Gamma|the deep note]]"), "{link}");
        // In a table the pipe is escaped.
        let link = describe("| x | [[gam", " |\n", true);
        assert!(link.contains("\\|"), "{link}");
        // Text after the caret stays where it was.
        describe("see [[gam", " and more", false);
    }

    #[test]
    fn escape_closes_the_popup_and_keeps_the_typed_text() {
        let view = nested_view();
        let index = index_of(&view);
        let mut space = Space::default();
        let target = NavigationTarget::new(NavigationKind::Note, "A/Beta.md");
        assert!(space.navigate_now(&view, target));
        space.prepare(&view, canvas(), 0.0);
        space.request_edit(&index, "A/Beta.md", EditCursor::End);
        let body = space.editor.as_ref().unwrap().text.clone();
        let key = |key| egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let mut h = Headless::new();
        h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        h.frame(&mut space, &view, canvas(), 0.1, vec![egui::Event::Text("see [[".into())]);
        let complete = space.complete.as_ref().expect("the popup opens");
        assert_eq!((complete.query.as_str(), complete.stage.clone()), ("", CompleteStage::Pick));
        assert!(complete.rows.len() > 2, "an empty query lists notes");

        // Down then Up move the selection; neither reaches the text.
        h.frame(&mut space, &view, canvas(), 0.12, vec![key(egui::Key::ArrowDown)]);
        assert_eq!(space.complete.as_ref().unwrap().selected, 1);
        h.frame(&mut space, &view, canvas(), 0.13, vec![key(egui::Key::ArrowUp)]);
        assert_eq!(space.complete.as_ref().unwrap().selected, 0);
        h.frame(&mut space, &view, canvas(), 0.14, vec![key(egui::Key::ArrowDown)]);

        // The query follows the typing; the selection stays in range.
        h.frame(&mut space, &view, canvas(), 0.15, vec![egui::Event::Text("gam".into())]);
        let complete = space.complete.as_ref().expect("still open");
        assert_eq!(complete.query, "gam");
        assert_eq!(complete.rows[0].0, "A/B/C/Gamma.md");
        assert!(complete.selected < complete.rows.len());
        let shapes = h.frame(&mut space, &view, canvas(), 0.16, Vec::new());
        let texts: Vec<String> = shapes
            .iter()
            .filter_map(|s| match s {
                egui::epaint::Shape::Text(t) => Some(t.galley.text().to_owned()),
                _ => None,
            })
            .collect();
        assert!(texts.iter().any(|t| t.starts_with("Gamma    A/B/C")), "{texts:?}");

        // Esc closes the popup and leaves the typed text.
        h.frame(&mut space, &view, canvas(), 0.3, vec![key(egui::Key::Escape)]);
        assert!(space.complete.is_none());
        let typed = format!("{body}see [[gam");
        assert_eq!(space.editor.as_ref().expect("still editing").text, typed);
        h.frame(&mut space, &view, canvas(), 0.35, Vec::new());
        assert!(h.ctx.memory(|m| m.has_focus(editor_id("A/Beta.md"))), "the editor has the keys again");

        // Typing again reopens it; a pick opens the description field, and
        // Esc there closes it with nothing inserted.
        h.frame(&mut space, &view, canvas(), 0.4, vec![egui::Event::Text("m".into())]);
        assert_eq!(space.complete.as_ref().unwrap().query, "gamm");
        h.frame(&mut space, &view, canvas(), 0.5, vec![key(egui::Key::Enter)]);
        assert!(matches!(
            &space.complete.as_ref().unwrap().stage,
            CompleteStage::Describe { target, .. } if target == "A/B/C/Gamma.md"
        ));
        assert_eq!(space.editor.as_ref().unwrap().text, format!("{typed}m"), "Enter is not typed");
        h.frame(&mut space, &view, canvas(), 0.6, vec![egui::Event::Text("deep".into())]);
        h.frame(&mut space, &view, canvas(), 0.7, vec![key(egui::Key::Escape)]);
        assert!(space.complete.is_none());
        assert_eq!(space.editor.as_ref().unwrap().text, format!("{typed}m"));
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
