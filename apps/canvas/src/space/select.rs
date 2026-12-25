//! Tap, hold, and the board's selection.
//!
//! A tap on a note opens it. Pressing and holding a fifth of a second
//! selects it, and the same press can then drag it. While anything is
//! selected a tap adds a note to the selection (or takes it out), and no
//! note jumps to the front for being selected. Dragging any selected note
//! moves them all, written as one undoable move, and from an already
//! selected note it needs no hold: the press moves the group as soon as it
//! travels. A press elsewhere that travels before the hold completes pans
//! the board instead.
//!
//! The selection is `picked`; the single `selection` the rest of the space
//! reads follows its last note.

use eframe::egui;
use egui::Pos2;
use tapestry_vault::layout;
use tapestry_vault::{LayoutPatch, VaultCmd};

use super::interact::{Op, WriteKind, WriteRequest};
use super::{Selection, Sent, Space, ViewInput, drawn_rect};

/// How long a press must hold still to select.
pub const HOLD_SECONDS: f64 = 0.2;
/// How far a press may wander, in screen points, and still be a tap or hold.
pub const SLOP: f32 = 6.0;

/// A press on a note's card, until it is let go.
#[derive(Clone, Debug)]
pub struct Hold {
    pub rel: String,
    pub at: Pos2,
    pub start: f64,
    pub last: Pos2,
    /// Held long enough: the press selects and drags.
    pub held: bool,
    /// Wandered before the hold: the press pans the board.
    pub panning: bool,
    /// Each selected card's rect when the drag began, and its folder's
    /// screen points per local unit.
    pub starts: Vec<(String, layout::Rect, f64)>,
    pub moved: bool,
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

impl Space {
    /// The selection the rest of the space reads follows the last pick.
    fn sync_picked(&mut self) {
        self.selection = self.picked.last().map(|rel| Selection::Card(rel.clone()));
        self.explorer_sync = self.picked.last().cloned();
    }

    /// Clears the selection (the ✓ ball, Esc).
    pub(super) fn clear_picked(&mut self) {
        self.picked.clear();
        self.selection = None;
    }

    pub(super) fn is_picked(&self, rel: &str) -> bool {
        self.picked.iter().any(|r| r == rel)
    }

    pub(super) fn card_press(&mut self, rel: String, at: Pos2, now: f64) {
        self.fly = None;
        self.hold = Some(Hold {
            rel,
            at,
            start: now,
            last: at,
            held: false,
            panning: false,
            starts: Vec::new(),
            moved: false,
        });
    }

    /// Completes a hold that has lasted long enough: its note is selected
    /// and every selected card is ready to move.
    pub(super) fn hold_tick(&mut self, now: f64) {
        let Some(hold) = &self.hold else {
            return;
        };
        if hold.held || hold.panning || now - hold.start < HOLD_SECONDS {
            return;
        }
        let rel = hold.rel.clone();
        if !self.is_picked(&rel) {
            self.picked.push(rel.clone());
        }
        self.sync_picked();
        self.begin_group_drag();
    }

    /// Readies every selected card to move with the press.
    fn begin_group_drag(&mut self) {
        let Some(rel) = self.hold.as_ref().map(|h| h.rel.clone()) else {
            return;
        };
        let Some(index) = self.index.clone() else {
            return;
        };
        let focus = self.frames.frame(&self.camera.focus);
        let starts = self
            .picked
            .iter()
            .filter_map(|r| {
                let note = index.notes.get(r)?;
                let ppl = self.camera.px_per_local(focus, self.frames.frame(&note.folder));
                Some((r.clone(), drawn_rect(&self.interaction.overlay, &self.memo, note), ppl))
            })
            .collect();
        if let Some(hold) = &mut self.hold {
            hold.held = true;
            hold.starts = starts;
        }
        self.raise = Some(rel);
    }

    pub(super) fn hold_move(&mut self, pos: Pos2) {
        let picked = self.hold.as_ref().is_some_and(|h| self.is_picked(&h.rel));
        let Some(hold) = &mut self.hold else {
            return;
        };
        let step = pos - hold.last;
        hold.last = pos;
        if !hold.held && !hold.panning && (pos - hold.at).length() > SLOP {
            if picked {
                // From a selected note the group moves straight away.
                self.begin_group_drag();
            } else {
                hold.panning = true;
            }
        }
        let Some(hold) = &mut self.hold else {
            return;
        };
        if hold.panning {
            self.apply_view_input(ViewInput::PanBy(step));
            return;
        }
        if !hold.held {
            return;
        }
        let delta = pos - hold.at;
        hold.moved |= delta.length() > 0.5;
        for (rel, start, ppl) in &hold.starts {
            let r = layout::Rect {
                x: start.x + delta.x as f64 / ppl,
                y: start.y + delta.y as f64 / ppl,
                ..*start
            };
            self.interaction.overlay.insert(rel.clone(), r);
        }
    }

    /// The press ends: a tap opens (or, with a selection, adds or removes
    /// the note); a held drag writes where every selected card went.
    pub(super) fn hold_release(&mut self, now: f64) {
        // A release in the same frame the hold ran out still selects.
        self.hold_tick(now);
        let Some(hold) = self.hold.take() else {
            return;
        };
        self.raise = None;
        if hold.panning {
            return;
        }
        if !hold.held {
            if self.picked.is_empty() {
                self.open_full(&hold.rel, now);
            } else if let Some(i) = self.picked.iter().position(|r| *r == hold.rel) {
                self.picked.remove(i);
                self.sync_picked();
            } else {
                self.picked.push(hold.rel);
                self.sync_picked();
            }
            return;
        }
        let mut cmds = Vec::new();
        for (rel, start, _) in &hold.starts {
            let Some(now_rect) = self.interaction.overlay.get(rel).copied() else {
                continue;
            };
            let (x, y) = (round1(now_rect.x), round1(now_rect.y));
            if !hold.moved || (x == round1(start.x) && y == round1(start.y)) {
                self.interaction.overlay.remove(rel);
                continue;
            }
            self.interaction.overlay.insert(rel.clone(), layout::Rect { x, y, ..*start });
            let patch = LayoutPatch { x: Some(x), y: Some(y), ..Default::default() };
            cmds.push(VaultCmd::SetLayout { rel: rel.clone(), patch });
        }
        if !cmds.is_empty() {
            self.outbox.push(Sent::new(WriteRequest { kind: WriteKind::Edit(Op::MoveCard), cmds }));
        }
    }
}
