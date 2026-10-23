//! Undo and redo of canvas edits by whole-file restore.
//!
//! An entry holds only the exact text the Store reported before and after
//! each file it wrote (`Outcome::files`); undo and redo send that text back
//! as one `VaultCmd::Restore`, each file guarded by the hash of the text it
//! replaces, so an outside edit is never overwritten (research Pattern 8).

use eframe::egui;
use tapestry_vault::layout::fnv1a64;
use tapestry_vault::{FileChange, Outcome, RestoreFile, VaultCmd};

use super::interact::Op;

/// Entries kept; the oldest goes first.
pub const UNDO_CAP: usize = 100;

#[derive(Debug, Clone, PartialEq)]
pub struct UndoEntry {
    pub op: Op,
    pub files: Vec<FileChange>,
}

/// One entry for a write's outcomes, merged per file: its first `before`
/// and last `after`. `None` when nothing was written.
pub fn entry_from(op: Op, outcomes: &[Outcome]) -> Option<UndoEntry> {
    let mut files: Vec<FileChange> = Vec::new();
    for change in outcomes.iter().flat_map(|o| &o.files) {
        match files.iter_mut().find(|f| f.rel == change.rel) {
            Some(f) => f.after.clone_from(&change.after),
            None => files.push(change.clone()),
        }
    }
    (!files.is_empty()).then_some(UndoEntry { op, files })
}

fn hash_of(text: &Option<String>) -> Option<u64> {
    text.as_ref().map(|t| fnv1a64(t.as_bytes()))
}

/// Puts every file back to `before`, if it still holds `after`.
pub fn undo_cmd(entry: &UndoEntry) -> VaultCmd {
    VaultCmd::Restore {
        files: entry
            .files
            .iter()
            .map(|f| RestoreFile {
                rel: f.rel.clone(),
                expect: hash_of(&f.after),
                text: f.before.clone(),
            })
            .collect(),
    }
}

/// Puts every file forward to `after`, if it still holds `before`.
pub fn redo_cmd(entry: &UndoEntry) -> VaultCmd {
    VaultCmd::Restore {
        files: entry
            .files
            .iter()
            .map(|f| RestoreFile {
                rel: f.rel.clone(),
                expect: hash_of(&f.before),
                text: f.after.clone(),
            })
            .collect(),
    }
}

#[derive(Debug, Default)]
pub struct UndoStack {
    undo: Vec<UndoEntry>,
    redo: Vec<UndoEntry>,
}

impl UndoStack {
    /// A new edit: redo history ends here.
    pub fn push(&mut self, entry: UndoEntry) {
        self.redo.clear();
        self.push_undo_keep_redo(entry);
    }

    pub fn take_undo(&mut self) -> Option<UndoEntry> {
        self.undo.pop()
    }

    pub fn take_redo(&mut self) -> Option<UndoEntry> {
        self.redo.pop()
    }

    pub fn push_redo(&mut self, entry: UndoEntry) {
        self.redo.push(entry);
        if self.redo.len() > UNDO_CAP {
            self.redo.remove(0);
        }
    }

    /// A redone (or failed undo) entry goes back without touching redo.
    pub fn push_undo_keep_redo(&mut self, entry: UndoEntry) {
        self.undo.push(entry);
        if self.undo.len() > UNDO_CAP {
            self.undo.remove(0);
        }
    }

    pub fn clear(&mut self) {
        self.undo.clear();
        self.redo.clear();
    }

    /// Adds `files` to the last undo entry when it is an `op` entry that
    /// wrote `rel`: per file, the entry's first `before` and the new last
    /// `after`. False, with nothing changed, when it is not (a deferred
    /// Keep anchor then becomes its own entry).
    pub fn merge_top(&mut self, op: Op, rel: &str, outcomes_files: &[FileChange]) -> bool {
        let Some(top) = self.undo.last_mut() else {
            return false;
        };
        if top.op != op || !top.files.iter().any(|f| f.rel == rel) {
            return false;
        }
        for change in outcomes_files {
            match top.files.iter_mut().find(|f| f.rel == change.rel) {
                Some(f) => f.after.clone_from(&change.after),
                None => top.files.push(change.clone()),
            }
        }
        true
    }

    /// The last undo entry is an `op` that touched `rel`.
    pub fn top_is(&self, op: Op, rel: &str) -> bool {
        self.undo
            .last()
            .is_some_and(|top| top.op == op && top.files.iter().any(|f| f.rel == rel))
    }

    /// The last undo entry.
    #[cfg(test)]
    pub fn top(&self) -> Option<&UndoEntry> {
        self.undo.last()
    }

    #[cfg(test)]
    pub fn undo_len(&self) -> usize {
        self.undo.len()
    }

    #[cfg(test)]
    pub fn redo_len(&self) -> usize {
        self.redo.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chord {
    Undo,
    Redo,
}

/// Cmd-Z undoes, Cmd-Shift-Z redoes.
pub fn chord(modifiers: egui::Modifiers, z_pressed: bool) -> Option<Chord> {
    if !z_pressed || !modifiers.command {
        None
    } else if modifiers.shift {
        Some(Chord::Redo)
    } else {
        Some(Chord::Undo)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn change(rel: &str, before: Option<&str>, after: Option<&str>) -> FileChange {
        FileChange {
            rel: rel.into(),
            before: before.map(str::to_owned),
            after: after.map(str::to_owned),
        }
    }

    fn outcome(files: Vec<FileChange>) -> Outcome {
        Outcome {
            files,
            ..Default::default()
        }
    }

    #[test]
    fn merge_top_adds_files_to_the_last_entry() {
        let card = "T/Card.md";
        let kept = || UndoEntry {
            op: Op::KeepSource,
            files: vec![change(card, Some("suggested"), Some("kept"))],
        };
        let mut stack = UndoStack::default();
        assert!(!stack.merge_top(Op::KeepSource, card, &[change(card, Some("kept"), Some("x"))]));
        assert_eq!(stack.undo_len(), 0, "nothing to merge into, nothing pushed");

        stack.push(kept());
        let anchor = [
            change("T/Note.md", Some("note"), Some("note ^id")),
            change(card, Some("kept"), Some("kept #^id")),
        ];
        assert!(stack.merge_top(Op::KeepSource, card, &anchor));
        assert_eq!(stack.undo_len(), 1);
        assert_eq!(
            stack.top().unwrap().files,
            vec![
                change(card, Some("suggested"), Some("kept #^id")),
                change("T/Note.md", Some("note"), Some("note ^id")),
            ],
            "the first before and the last after per file"
        );

        // Another op on top, or a keep of another card: no merge, no push.
        let mut stack = UndoStack::default();
        stack.push(kept());
        stack.push(UndoEntry { op: Op::MoveCard, files: vec![change(card, Some("a"), Some("b"))] });
        assert!(!stack.merge_top(Op::KeepSource, card, &anchor));
        assert_eq!(stack.undo_len(), 2);
        assert_eq!(stack.top().unwrap().op, Op::MoveCard);
        let mut stack = UndoStack::default();
        stack.push(kept());
        assert!(!stack.merge_top(Op::KeepSource, "T/Other.md", &anchor));
        assert_eq!(stack.top().unwrap(), &kept());
        assert!(!stack.merge_top(Op::DismissSource, card, &anchor));
    }

    #[test]
    fn entry_merges_files_per_rel() {
        let outcomes = [
            outcome(vec![change("X.md", Some("x0"), Some("x1"))]),
            outcome(vec![
                change("X.md", Some("x1"), Some("x2")),
                change("Y.md", None, Some("y1")),
            ]),
        ];
        let entry = entry_from(Op::MoveCard, &outcomes).unwrap();
        assert_eq!(entry.op, Op::MoveCard);
        assert_eq!(
            entry.files,
            vec![
                change("X.md", Some("x0"), Some("x2")),
                change("Y.md", None, Some("y1")),
            ]
        );
        assert_eq!(entry_from(Op::MoveCard, &[outcome(Vec::new())]), None);
        assert_eq!(entry_from(Op::MoveCard, &[]), None);
    }

    #[test]
    fn undo_and_redo_restores_expect_the_other_side() {
        let entry = UndoEntry {
            op: Op::CreateNote,
            files: vec![
                change("New.md", None, Some("new text")),
                change("Old.md", Some("old"), Some("older")),
            ],
        };
        let hash = |t: &str| Some(fnv1a64(t.as_bytes()));
        assert_eq!(
            undo_cmd(&entry),
            VaultCmd::Restore {
                files: vec![
                    RestoreFile {
                        rel: "New.md".into(),
                        expect: hash("new text"),
                        text: None,
                    },
                    RestoreFile {
                        rel: "Old.md".into(),
                        expect: hash("older"),
                        text: Some("old".into()),
                    },
                ]
            }
        );
        assert_eq!(
            redo_cmd(&entry),
            VaultCmd::Restore {
                files: vec![
                    RestoreFile {
                        rel: "New.md".into(),
                        expect: None,
                        text: Some("new text".into()),
                    },
                    RestoreFile {
                        rel: "Old.md".into(),
                        expect: hash("old"),
                        text: Some("older".into()),
                    },
                ]
            }
        );
    }

    #[test]
    fn chord_maps_cmd_z_and_cmd_shift_z() {
        use egui::Modifiers;
        assert_eq!(chord(Modifiers::COMMAND, true), Some(Chord::Undo));
        assert_eq!(chord(Modifiers::COMMAND | Modifiers::SHIFT, true), Some(Chord::Redo));
        assert_eq!(chord(Modifiers::NONE, true), None);
        assert_eq!(chord(Modifiers::SHIFT, true), None);
        assert_eq!(chord(Modifiers::COMMAND, false), None);
    }

    #[test]
    fn stack_caps_and_a_new_edit_ends_redo() {
        let entry = |n: usize| UndoEntry {
            op: Op::MoveCard,
            files: vec![change(&format!("{n}.md"), Some("a"), Some("b"))],
        };
        let mut stack = UndoStack::default();
        for n in 0..UNDO_CAP + 5 {
            stack.push(entry(n));
        }
        assert_eq!(stack.undo_len(), UNDO_CAP);
        let top = stack.take_undo().unwrap();
        assert_eq!(top, entry(UNDO_CAP + 4));
        stack.push_redo(top);
        assert_eq!(stack.redo_len(), 1);
        let back = stack.take_redo().unwrap();
        stack.push_undo_keep_redo(back);
        stack.push_redo(entry(1));
        stack.push(entry(7));
        assert_eq!(stack.redo_len(), 0);
        // The oldest entries went first: 0-4 at the cap, then 5 when 7 went on.
        assert_eq!(stack.undo_len(), UNDO_CAP);
        let mut last = None;
        while let Some(e) = stack.take_undo() {
            last = Some(e);
        }
        assert_eq!(last, Some(entry(6)));
        stack.push(entry(1));
        stack.clear();
        assert_eq!((stack.undo_len(), stack.redo_len()), (0, 0));
    }
}
