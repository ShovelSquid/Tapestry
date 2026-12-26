//! The nested-folder canvas space: f64 per-folder frames, one camera over
//! them, and one visible list that both drawing and hit testing walk.
//!
//! Named `space`, not `canvas`: `Tab::Canvas` is the particle simulation.
//! Everything is drawn in plain screen coordinates, so egui text, IME and
//! widget hit testing need no layer transform.

pub mod camera;
pub mod cards;
pub mod chip;
pub mod describe;
pub mod edges;
pub mod edit;
pub mod folders;
pub mod board;
pub mod frames;
pub mod full;
pub mod ink;
pub mod interact;
pub mod notice;
pub mod pick;
pub mod select;
pub mod sources;
pub mod raster;
pub mod tiles;
pub mod tools;
#[cfg(test)]
pub mod test_support;
pub mod undo;

use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use egui::Color32;
use egui::text::CCursor;
use glam::DVec2;
use tapestry_vault::VaultIndex;
use tapestry_vault::index::{NoteMeta, key};
use tapestry_vault::layout;

use crate::research_host::ResearchBatch;
use crate::shell::{NavigationKind, NavigationTarget, workspace_overlay_rects};
use crate::vault_host::{VaultStatus, VaultView, WriteFailureKind, WriteReport};
use camera::{Camera, Fly, WHEEL_ZOOM_RATE};
use chip::{ResearchIntent, ResearchUi};
use edges::EdgeGeom;
use edit::{CardEditor, CompleteStage, LinkComplete};
use frames::Frames;
use interact::{
    CanvasIntent, CardAt, EditCursor, EdgeAction, EdgeRef, FolderAt, Gesture, Interaction, Op,
    Place, SourceAction, WriteKind, WriteRequest,
};
use notice::{Notice, NoticeAction};
use pick::{CardPart, Drawn, Hit, Item};
use sources::{CardLook, SourceCache, SourceFooter};
use tapestry_vault::{KeptAnchor, Outcome, VaultCmd};
use undo::{UndoEntry, UndoStack};

/// The research chip and the breadcrumb over the board (off: the board is
/// a blank green page).
const SHOW_CHROME: bool = cfg!(test);

/// Connection elements only (UI-SPEC accent).
pub const LINK: Color32 = Color32::from_rgb(0x4a, 0x7f, 0xc1);
/// Odd-depth folder frame fill and the conflict strip.
pub const FRAME_FILL: Color32 = Color32::from_rgb(0xf6, 0xf4, 0xee);
/// The armed second click of a conflict action.
pub const DESTRUCTIVE: Color32 = Color32::from_rgb(0xb4, 0x23, 0x18);

/// Editing starts only when the body is laid out at least this size;
/// smaller, the camera flies the card readable first.
pub const READABLE_EDIT_PT: f32 = 9.0;
/// A note target whose card would be shorter than this on screen also
/// zooms its folder to one px per local unit.
pub const READABLE_CARD_PX: f64 = 120.0;
/// A folder target fills this much of the canvas.
pub const FOLDER_FIT: f64 = 0.9;

const COPY_LOADING: &str = "Loading vault…";
const COPY_OPEN_FAILED: &str =
    "Couldn’t open this folder. Check that it exists and is readable, then choose another folder.";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    Card(String),
    Folder(String),
    /// A connection, by the note it is written in and its byte span there
    /// (stable across snapshots; dropped when no link has that span).
    Edge {
        source: String,
        span: std::ops::Range<usize>,
    },
}

/// What a navigation target names in one snapshot.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Resolved {
    Note(String),
    Folder(String),
}

/// Camera input in screen terms, separate from egui so tests can drive it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ViewInput {
    PanBy(egui::Vec2),
    WheelAt { pos: egui::Pos2, scroll_y: f32 },
    PinchAt { pos: egui::Pos2, factor: f32 },
}

/// A write on its way to the Store, with the undo entry an undo or redo
/// holds while it runs.
#[derive(Debug, Clone, PartialEq)]
pub struct Sent {
    pub request: WriteRequest,
    pub entry: Option<UndoEntry>,
}

impl Sent {
    fn new(request: WriteRequest) -> Self {
        Sent {
            request,
            entry: None,
        }
    }
}

/// The notice copy for an edit that failed.
fn edit_failure_copy(op: Op, kind: WriteFailureKind) -> &'static str {
    match (op, kind) {
        (Op::CreateNote, _) => notice::COPY_CREATE_FAILED,
        (_, WriteFailureKind::Conflict) => notice::COPY_CONFLICT,
        // Keep and Dismiss use the Phase 3 write-failed copy for anything
        // else, a refused anchor included (UI-SPEC Copywriting).
        (Op::KeepSource | Op::DismissSource, _) => notice::COPY_WRITE_FAILED,
        (_, WriteFailureKind::LinkRefused) => notice::COPY_LINK_REFUSED,
        _ => notice::COPY_WRITE_FAILED,
    }
}

/// A Keep or Dismiss on its way: the look it gives the card until a
/// snapshot shows the change or the write fails (UI-SPEC loading).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceOverlay {
    Kept,
    /// Hidden from the visible list (pick and paint) with its provenance edge.
    Dismissed,
}

/// A source write waiting until no editor holds a note (RSRCH-04): the
/// user's note is never written mid-keystroke.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PendingSource {
    /// The `^id` of a keep sent without one while `prompting` was open.
    Anchor { card: String, prompting: String },
    /// A Keep or Dismiss on the card that was itself being edited.
    Action { rel: String, action: SourceAction },
}

#[derive(Debug, Clone, PartialEq)]
pub struct SpaceOutput {
    /// The canvas rect, kept clear of marks by the caller.
    pub canvas: egui::Rect,
    /// A card a click selected: the explorer selects its row too, without
    /// a navigation (the camera stays put).
    pub select_in_explorer: Option<String>,
    /// A source card's http(s) link to open in a new tab, once.
    pub open_url: Option<String>,
}

/// The graph destination: the camera, the frames of the snapshot it last
/// saw, the selection and any pending or running navigation.
pub struct Space {
    camera: Camera,
    frames: Frames,
    items: Vec<Drawn>,
    canvas: egui::Rect,
    /// The vault the camera belongs to; another root resets everything.
    root: Option<PathBuf>,
    /// The index `frames` was built from (held, so a new snapshot is told
    /// apart by pointer without address reuse).
    index: Option<Arc<VaultIndex>>,
    selection: Option<Selection>,
    /// A navigation waiting for the next `prepare`, and whether it flies.
    pending: Option<(NavigationTarget, bool)>,
    fly: Option<Fly>,
    /// Pointer gestures and the transient card overlay.
    interaction: Interaction,
    /// Writes waiting for the next `pump`.
    outbox: Vec<Sent>,
    /// Sent writes by ticket, until their report arrives.
    in_flight: BTreeMap<u64, Sent>,
    /// A created note to select once a snapshot holds it.
    pending_select: Option<String>,
    /// The first computed placement of each unpositioned note this
    /// session, so placing one card never makes the others jump.
    memo: HashMap<String, layout::Rect>,
    /// The overlay was non-empty at the last frames build.
    overlaid: bool,
    /// A card selection for the explorer, until `show` returns it.
    explorer_sync: Option<String>,
    /// The time of the last auto-pan step while a card drag is live.
    last_tick: Option<f64>,
    undo: UndoStack,
    notice: Option<Notice>,
    /// The latest frame or gesture time, for notices.
    now: f64,
    /// The card being written in, if any.
    editor: Option<CardEditor>,
    /// A card to open for editing once the readable-first fly lands.
    pending_edit: Option<(String, EditCursor)>,
    /// The `[[` autocomplete of the editor, while open.
    complete: Option<LinkComplete>,
    /// Editors closed while their save was in flight, until it settles
    /// (a later edit is flushed then).
    parked: Vec<CardEditor>,
    /// Last frame's painted body galleys by rel, for a double-clicked cursor.
    bodies: HashMap<String, cards::BodyGalley>,
    /// Last frame's painted body rows by rel: ports, drops and edge ends.
    rows: HashMap<String, cards::CardRows>,
    /// Last frame's drawn connections, for hover and picking.
    edges: Vec<EdgeGeom>,
    /// The connection a right-click opened the context menu on, and
    /// whether the menu has shown.
    menu_edge: Option<EdgeRef>,
    menu_open: bool,
    /// Bodies saved since the last `take_saved`, as (rel, whole file text),
    /// for research.
    saved: Vec<(String, String)>,
    /// How many source cards the last research batch that wrote any
    /// created, and when, for the research chip's Found label.
    found: Option<(usize, f64)>,
    /// The source cards of the snapshot `index` holds, read once per
    /// snapshot.
    sources: SourceCache,
    /// This frame's painted source-card footers by rel: the provenance
    /// tooltip and footer clicks.
    footers: HashMap<String, SourceFooter>,
    /// Keeps and dismisses on their way, by card rel.
    source_overlay: HashMap<String, SourceOverlay>,
    /// Per note, the file hash and 0-based file line of the caret at its
    /// last save this session: Keep's first choice of line.
    remembered: HashMap<String, (u64, usize)>,
    /// Source writes waiting for an editor to let go of a note.
    pending_sources: Vec<PendingSource>,
    /// A Cmd-Z asked for while this card's deferred Keep anchor was in
    /// flight: it runs once the anchor has settled and joined the keep's
    /// undo entry, so the restore sees the anchor's hashes.
    undo_after_anchor: Option<String>,
    /// The vault's dismissed sources ledger, read on the first research
    /// batch and again only after a Dismiss, its undo or its redo settles
    /// (the vault thread writes the ledger before it reports).
    dismissed: Option<std::collections::HashSet<String>>,
    /// The source card a right-click opened the card menu on.
    menu_card: Option<String>,
    /// Esc closed an open context menu; egui's popup closes next frame.
    close_menu: bool,
    /// An Open link to hand the app, until `show` returns it.
    open_url: Option<String>,
    /// What the research chip shows, set by the app each frame.
    research_ui: ResearchUi,
    /// The research popover is open.
    popover_open: bool,
    /// Last frame's chip, popover and daily-cap field rects.
    chip_at: Option<egui::Rect>,
    popover_rect: Option<egui::Rect>,
    cap_field: Option<egui::Rect>,
    /// The cap being dragged or typed in the popover.
    cap_draft: Option<u32>,
    /// A cap and a pause sent to the worker, shown until it answers.
    cap_sent: Option<u32>,
    pause_sent: Option<bool>,
    /// Pause and cap requests for the app to forward, in order.
    intents: Vec<ResearchIntent>,
    /// The pen and every note's drawing layer.
    ink: ink::Ink,
    /// The note open to the whole window, if any.
    full: Option<full::Full>,
    /// The ball in the top left: + on the board, back in a note.
    ball: board::Ball,
    /// Untouched + notes to remove once a snapshot holds them.
    drop_if_empty: Vec<String>,
    /// A page zooming between its card and the window.
    zoom: Option<board::Zoom>,
    /// The page that opens when the zoom lands.
    full_next: Option<full::Full>,
    /// The notes the delete ball asked about ("Delete?"), until answered.
    confirm_delete: Option<Vec<String>>,
    /// The board's selection, in the order notes were picked.
    picked: Vec<String>,
    /// The open page's lasso and eraser.
    page_tools: full::PageTools,
    /// Ink drawn through cached tiles.
    pub(crate) tiles: tiles::Tiles,
    /// A press on a note's card, until it is let go (tap, hold, drag).
    hold: Option<select::Hold>,
    /// The card drawn in front while it is dragged.
    raise: Option<String>,
    /// A press on empty board, and where: released in place, it clears
    /// the selection.
    empty_tap: Option<egui::Pos2>,
    /// The delete ball, top right, while an own note is selected.
    delete_ball: board::Ball,
}

impl Default for Space {
    fn default() -> Self {
        Space {
            camera: Camera::default(),
            frames: Frames::default(),
            items: Vec::new(),
            canvas: egui::Rect::NOTHING,
            root: None,
            index: None,
            selection: None,
            pending: None,
            fly: None,
            interaction: Interaction::default(),
            outbox: Vec::new(),
            in_flight: BTreeMap::new(),
            pending_select: None,
            memo: HashMap::new(),
            overlaid: false,
            explorer_sync: None,
            last_tick: None,
            undo: UndoStack::default(),
            notice: None,
            now: 0.0,
            editor: None,
            pending_edit: None,
            complete: None,
            parked: Vec::new(),
            bodies: HashMap::new(),
            rows: HashMap::new(),
            edges: Vec::new(),
            menu_edge: None,
            menu_open: false,
            saved: Vec::new(),
            found: None,
            sources: SourceCache::default(),
            footers: HashMap::new(),
            source_overlay: HashMap::new(),
            remembered: HashMap::new(),
            pending_sources: Vec::new(),
            undo_after_anchor: None,
            dismissed: None,
            menu_card: None,
            close_menu: false,
            open_url: None,
            research_ui: ResearchUi::default(),
            popover_open: false,
            chip_at: None,
            popover_rect: None,
            cap_field: None,
            cap_draft: None,
            cap_sent: None,
            pause_sent: None,
            intents: Vec::new(),
            ink: ink::Ink::default(),
            full: None,
            ball: board::Ball::default(),
            drop_if_empty: Vec::new(),
            zoom: None,
            full_next: None,
            confirm_delete: None,
            picked: Vec::new(),
            page_tools: full::PageTools::default(),
            tiles: if cfg!(test) { tiles::Tiles::inline() } else { tiles::Tiles::default() },
            hold: None,
            raise: None,
            empty_tap: None,
            delete_ball: board::Ball::default(),
        }
    }
}

/// A note's folder-local rect from the snapshot: its own x/y, else the
/// placement it was first given this session.
fn placed_rect(memo: &HashMap<String, layout::Rect>, note: &NoteMeta) -> layout::Rect {
    if note.rect.is_some() {
        note.placed
    } else {
        memo.get(&note.rel).copied().unwrap_or(note.placed)
    }
}

/// Where a note's card is drawn: a live or in-flight overlay wins.
fn drawn_rect(
    overlay: &HashMap<String, layout::Rect>,
    memo: &HashMap<String, layout::Rect>,
    note: &NoteMeta,
) -> layout::Rect {
    overlay
        .get(&note.rel)
        .copied()
        .unwrap_or_else(|| placed_rect(memo, note))
}

fn same_rect(a: layout::Rect, b: layout::Rect) -> bool {
    [(a.x, b.x), (a.y, b.y), (a.w, b.w), (a.h, b.h)]
        .iter()
        .all(|(p, q)| (p - q).abs() <= 1e-6)
}

fn resolve(index: &VaultIndex, target: &NavigationTarget) -> Option<Resolved> {
    match target.kind {
        NavigationKind::Note => {
            let note = index.notes.values().find(|n| key(&n.rel) == target.key)?;
            // A Folder/Folder.md note heads its frame: it is never a card.
            Some(if frames::is_folder_note(&note.rel) {
                Resolved::Folder(note.folder.clone())
            } else {
                Resolved::Note(note.rel.clone())
            })
        }
        NavigationKind::Folder => index
            .folders
            .keys()
            .find(|rel| key(rel) == target.key)
            .map(|rel| Resolved::Folder(rel.clone())),
    }
}

impl Space {
    /// Follows the snapshot: a new vault resets camera, selection and any
    /// navigation; a new index rebuilds the frames and drops a selection
    /// whose note or folder is gone.
    fn sync(&mut self, view: &VaultView) -> Option<Arc<VaultIndex>> {
        let snapshot = view.snapshot.as_ref()?;
        if self.root.as_ref() != Some(&snapshot.root) {
            self.camera = Camera::default();
            self.selection = None;
            self.pending = None;
            self.fly = None;
            self.interaction = Interaction::default();
            // Writes and reports of the old vault are no longer ours.
            self.outbox.clear();
            self.in_flight.clear();
            self.undo_after_anchor = None;
            self.dismissed = None;
            self.pending_select = None;
            self.memo.clear();
            self.overlaid = false;
            self.explorer_sync = None;
            self.last_tick = None;
            self.undo.clear();
            self.notice = None;
            self.editor = None;
            self.pending_edit = None;
            self.complete = None;
            self.parked.clear();
            self.bodies.clear();
            self.rows.clear();
            self.footers.clear();
            self.source_overlay.clear();
            self.remembered.clear();
            self.pending_sources.clear();
            self.menu_card = None;
            self.open_url = None;
            self.edges.clear();
            self.menu_edge = None;
            self.menu_open = false;
            self.saved.clear();
            self.popover_open = false;
            self.popover_rect = None;
            self.cap_field = None;
            self.cap_draft = None;
            self.cap_sent = None;
            self.pause_sent = None;
            self.intents.clear();
            self.root = Some(snapshot.root.clone());
            self.index = None;
        }
        let same = self
            .index
            .as_ref()
            .is_some_and(|seen| Arc::ptr_eq(seen, &snapshot.index));
        if !same {
            let index = &snapshot.index;
            self.sources.refresh(index);
            // A pending look clears once the snapshot shows the change.
            let sources = &self.sources;
            self.source_overlay.retain(|rel, overlay| match overlay {
                SourceOverlay::Kept => sources.look(rel) == CardLook::Suggested,
                SourceOverlay::Dismissed => index.notes.contains_key(rel),
            });
            // Computed rects keep their first placement; an entry goes once
            // its note is positioned or gone.
            self.memo
                .retain(|rel, _| index.notes.get(rel).is_some_and(|n| n.rect.is_none()));
            for note in index.notes.values() {
                if note.rect.is_none() {
                    self.memo.entry(note.rel.clone()).or_insert(note.placed);
                }
            }
            // An overlay clears once the snapshot shows its rect (or the
            // note is gone); a live drag keeps its own.
            let live = self.interaction.dragged().map(str::to_owned);
            let memo = &self.memo;
            self.interaction.overlay.retain(|rel, r| {
                live.as_deref() == Some(rel.as_str())
                    || index
                        .notes
                        .get(rel)
                        .is_some_and(|n| !same_rect(placed_rect(memo, n), *r))
            });
            // A folder origin clears the same way, once the snapshot's
            // Folder.md holds it (or the folder is gone).
            let live = self.interaction.dragged_folder().map(str::to_owned);
            self.interaction.folder_overlay.retain(|rel, xy| {
                live.as_deref() == Some(rel.as_str())
                    || index.folders.get(rel).is_some_and(|f| {
                        f.world_xy.is_none_or(|(x, y)| {
                            (x - xy.0).abs() > 1e-6 || (y - xy.1).abs() > 1e-6
                        })
                    })
            });
            self.frames = self.build_frames(index);
            let kept = match &self.selection {
                Some(Selection::Card(rel)) => {
                    index.notes.contains_key(rel) && !frames::is_folder_note(rel)
                }
                Some(Selection::Folder(rel)) => self.frames.get(rel).is_some(),
                Some(Selection::Edge { source, span }) => index
                    .links
                    .iter()
                    .any(|l| l.source == *source && l.span == *span),
                None => true,
            };
            if !kept {
                self.selection = None;
            }
            // The edited note follows the disk; a note that went away
            // closes its editor.
            if let Some(editor) = &mut self.editor {
                match index.notes.get(&editor.rel) {
                    Some(note) => editor.on_snapshot(note),
                    None => {
                        self.editor = None;
                        self.complete = None;
                    }
                }
            }
            // A created note is selected as soon as its file is indexed,
            // and opens for writing in its empty body.
            if let Some(rel) = self.pending_select.clone()
                && index.notes.contains_key(&rel)
            {
                self.selection = Some(Selection::Card(rel.clone()));
                self.explorer_sync = Some(rel.clone());
                self.pending_select = None;
                self.request_edit(index, &rel, EditCursor::Char(0));
            }
            self.index = Some(index.clone());
        }
        Some(snapshot.index.clone())
    }

    fn build_frames(&mut self, index: &VaultIndex) -> Frames {
        self.overlaid = self.has_overlay();
        let (overlay, memo) = (&self.interaction.overlay, &self.memo);
        let folders = &self.interaction.folder_overlay;
        Frames::build_with(
            index,
            &|n| drawn_rect(overlay, memo, n),
            &|rel| folders.get(rel).copied(),
        )
    }

    fn has_overlay(&self) -> bool {
        !self.interaction.overlay.is_empty() || !self.interaction.folder_overlay.is_empty()
    }

    /// The pure per-frame step: follow the snapshot, resolve a pending
    /// navigation, advance a fly (or re-parent the focus when none runs),
    /// and rebuild the visible list.
    pub fn prepare(&mut self, view: &VaultView, canvas: egui::Rect, now: f64) {
        self.canvas = canvas;
        self.now = now;
        let Some(index) = self.sync(view) else {
            self.items.clear();
            return;
        };
        self.flush_pending_sources(&index);
        if !(canvas.is_finite() && canvas.width() > 0.0 && canvas.height() > 0.0) {
            self.items.clear();
            return;
        }
        // A moving card can grow its folder's frame; a moving folder moves
        // its whole subtree.
        if self.overlaid || self.has_overlay() {
            self.frames = self.build_frames(&index);
        }
        if let Some((target, animate)) = self.pending.take()
            && let Some(resolved) = resolve(&index, &target)
        {
            let to = self.target_camera(&index, &resolved, canvas);
            self.selection = Some(match resolved {
                Resolved::Note(rel) => Selection::Card(rel),
                Resolved::Folder(rel) => Selection::Folder(rel),
            });
            if animate {
                self.fly = Some(Fly::new(&self.frames, &self.camera, to, now));
            } else {
                self.fly = None;
                self.camera = to;
            }
        }
        let mut landed = false;
        if let Some(fly) = &self.fly {
            let (camera, done) = fly.sample(now);
            self.camera = camera;
            if done {
                self.fly = None;
                landed = true;
            }
        }
        // A readable-first fly that landed opens its card's editor; one that
        // input stopped drops the request.
        if self.fly.is_none()
            && let Some((rel, cursor)) = self.pending_edit.take()
            && landed
            && let Some(note) = index.notes.get(&rel)
        {
            self.open_editor(note, cursor);
        }
        // Never during a fly, and not while a folder is dragged: its
        // subtree must not become the focus it moves.
        if self.fly.is_none() && self.interaction.dragged_folder().is_none() {
            self.camera.update_focus(&self.frames, canvas);
        }
        // The dragged card, else the selected one, is drawn last in its folder.
        // Only a card being dragged comes to the front: selecting one
        // leaves the stack as it was.
        let raised = self.interaction.dragged().or(self.raise.as_deref());
        let (overlay, memo) = (&self.interaction.overlay, &self.memo);
        let rect_of = |n: &NoteMeta| drawn_rect(overlay, memo, n);
        self.items = pick::visible(&index, &self.frames, &self.camera, canvas, &rect_of, raised);
        // A dismiss on its way hides its card at once.
        let overlay = &self.source_overlay;
        self.items.retain(|d| match &d.item {
            Item::Card { rel } => overlay.get(rel) != Some(&SourceOverlay::Dismissed),
            _ => true,
        });
        // The autosave: once the buffer has been idle long enough.
        if let Some(request) = self.editor.as_mut().and_then(|e| e.due_save(now)) {
            self.outbox.push(Sent::new(request));
        }
    }

    /// Where a navigation ends: a card centred (zoomed to one px per local
    /// unit when it would be under READABLE_CARD_PX tall), or a folder
    /// fitted to FOLDER_FIT of the canvas.
    fn target_camera(&self, index: &VaultIndex, resolved: &Resolved, canvas: egui::Rect) -> Camera {
        match resolved {
            Resolved::Note(rel) => {
                let note = &index.notes[rel];
                let r = drawn_rect(&self.interaction.overlay, &self.memo, note);
                let center = DVec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
                let ppl = self.camera.px_per_local(
                    self.frames.frame(&self.camera.focus),
                    self.frames.frame(&note.folder),
                );
                let tall = r.h * ppl;
                let zoom = if tall.is_finite() && tall >= READABLE_CARD_PX {
                    ppl
                } else {
                    1.0
                };
                Camera::centered_on(&self.frames, &note.folder, center, zoom)
            }
            Resolved::Folder(rel) => Camera::fit_folder(&self.frames, rel, canvas, FOLDER_FIT),
        }
    }

    fn request(&mut self, view: &VaultView, target: NavigationTarget, animate: bool) -> bool {
        let Some(index) = self.sync(view) else {
            return false;
        };
        if resolve(&index, &target).is_none() {
            return false;
        }
        self.pending = Some((target, animate));
        true
    }

    /// Flies to `target` over FLY_SECONDS once the next frame prepares.
    /// False, with nothing changed, when the snapshot has no such note or
    /// folder.
    pub fn navigate(&mut self, view: &VaultView, target: NavigationTarget) -> bool {
        self.request(view, target, true)
    }

    /// Like [`Space::navigate`], with the end state applied at once.
    pub fn navigate_now(&mut self, view: &VaultView, target: NavigationTarget) -> bool {
        self.request(view, target, false)
    }

    /// Esc on the graph: a live card move or resize snaps back with no
    /// write; otherwise the selection clears. The camera never moves.
    pub fn cancel(&mut self) {
        // In a note open to the window, Esc goes back to the board.
        if self.full.is_some() {
            let now = self.now;
            self.leave_full(now);
            return;
        }
        // On the board Esc lets go of the selection.
        if !self.picked.is_empty() {
            self.clear_picked();
            return;
        }
        // Esc precedence (UI-SPEC): the `[[` popup or description field
        // (the typed text stays), a live move or resize, then edit mode
        // (the save is flushed), then the selection. The research popover
        // closes first, like the other chrome at that level.
        if self.popover_open {
            self.popover_open = false;
            self.cap_draft = None;
            return;
        }
        if self.complete.take().is_some() {
            if let Some(editor) = &mut self.editor {
                editor.refocus();
            }
            return;
        }
        // An open context menu (edge or card) closes, the selection stays.
        if self.menu_open && (self.menu_edge.is_some() || self.menu_card.is_some()) {
            self.menu_edge = None;
            self.menu_card = None;
            self.menu_open = false;
            self.close_menu = true;
            return;
        }
        if self.interaction.cancel() {
            return;
        }
        if self.editor.is_some() {
            self.exit_edit();
            return;
        }
        self.selection = None;
    }

    #[cfg(test)]
    pub fn selection(&self) -> Option<&Selection> {
        self.selection.as_ref()
    }

    /// The card's rect in the last prepared visible list.
    pub fn card_screen_rect(&self, rel: &str) -> Option<egui::Rect> {
        self.items.iter().find_map(|d| match &d.item {
            Item::Card { rel: r } if r == rel => Some(d.rect),
            _ => None,
        })
    }

    /// Pans or zooms about the pointer in the focus frame; stops any fly
    /// where it is.
    pub fn apply_view_input(&mut self, input: ViewInput) {
        self.fly = None;
        let f = self.frames.frame(&self.camera.focus);
        match input {
            ViewInput::PanBy(delta) => {
                if delta.is_finite() {
                    self.camera.pan_by(delta);
                }
            }
            ViewInput::WheelAt { pos, scroll_y } => {
                if scroll_y != 0.0 {
                    let factor = (scroll_y as f64 * WHEEL_ZOOM_RATE).exp();
                    self.camera.zoom_at(f, pos, self.canvas, factor);
                }
            }
            ViewInput::PinchAt { pos, factor } => {
                self.camera.zoom_at(f, pos, self.canvas, factor as f64);
            }
        }
    }

    fn pick(&self, pos: egui::Pos2) -> Hit {
        pick::footer_hit(&self.items, &self.footers, pos).unwrap_or_else(|| {
            pick::pick(&self.items, &self.rows, &self.edges, &self.frames, &self.camera, self.canvas, pos)
        })
    }

    /// How `rel` is drawn: a Keep on its way shows the kept look at once.
    fn look_of(&self, rel: &str) -> CardLook {
        match (self.source_overlay.get(rel), self.sources.look(rel)) {
            (Some(SourceOverlay::Kept), CardLook::Suggested) => CardLook::Kept,
            (_, look) => look,
        }
    }

    /// Feeds one pointer gesture to the state machine, picking against the
    /// last prepared visible list. Writes go to the outbox for `pump`.
    pub fn apply_gesture(&mut self, view: &VaultView, gesture: Gesture, now: f64) {
        self.now = now;
        let Some(index) = self.sync(view) else {
            return;
        };
        // While a card is edited, a press inside it is the editor's, and one
        // outside ends edit mode before the canvas handles it.
        let pressed_at = match gesture {
            Gesture::Press { pos, .. } | Gesture::DoubleClick { pos } => Some(pos),
            #[cfg(test)]
            Gesture::Click { pos } => Some(pos),
            Gesture::Move { .. } | Gesture::Release { .. } => None,
        };
        if let (Some(pos), Some(edited)) = (pressed_at, self.edited_rect()) {
            match interact::press_while_editing(pos, edited) {
                None => return,
                Some(intent) => self.apply_intent(&index, intent),
            }
        }
        let place = SpacePlace {
            index: &index,
            frames: &self.frames,
            camera: &self.camera,
            canvas: self.canvas,
            memo: &self.memo,
            items: &self.items,
            rows: &self.rows,
            edges: &self.edges,
            footers: &self.footers,
        };
        let intents = match gesture {
            Gesture::Press { pos, button, .. } => {
                self.fly = None;
                let hit = place.hit(pos);
                // A right-click on a connection selects it for its menu.
                if button == interact::PointerButton::Secondary {
                    self.menu_edge = match &hit {
                        Hit::Edge { link } | Hit::EdgeLabel { link } => place.edge(*link),
                        _ => None,
                    };
                    self.menu_open = false;
                    if let Some(edge) = &self.menu_edge {
                        self.selection = Some(Selection::Edge {
                            source: edge.source.clone(),
                            span: edge.span.clone(),
                        });
                    }
                    // Only source cards have a card menu; it selects them.
                    self.menu_card = match &hit {
                        Hit::Card { rel, .. } if self.look_of(rel).is_source() => Some(rel.clone()),
                        _ => None,
                    };
                    if let Some(rel) = &self.menu_card {
                        self.selection = Some(Selection::Card(rel.clone()));
                        self.explorer_sync = Some(rel.clone());
                    }
                }
                self.interaction.on_press(hit, pos, button);
                Vec::new()
            }
            Gesture::Move { pos, .. } => self.interaction.on_move(pos, &place),
            Gesture::Release { pos, .. } => self.interaction.on_release(pos, &place),
            #[cfg(test)]
            Gesture::Click { pos } => {
                let hit = place.hit(pos);
                self.interaction.on_press(hit, pos, interact::PointerButton::Primary);
                self.interaction.on_release(pos, &place)
            }
            // A double-click on a label edits its description.
            Gesture::DoubleClick { pos }
                if let Hit::EdgeLabel { link } = place.hit(pos)
                    && let Some(edge) = place.edge(link) =>
            {
                self.selection = Some(Selection::Edge {
                    source: edge.source.clone(),
                    span: edge.span.clone(),
                });
                self.interaction
                    .on_edge_action(EdgeAction::EditDescription, &edge, &index)
            }
            Gesture::DoubleClick { pos } => {
                let hit = place.hit(pos);
                // The char under the pointer in last frame's painted body.
                let body_char = match &hit {
                    Hit::Card {
                        rel,
                        part: CardPart::Body { .. },
                    } => self
                        .bodies
                        .get(rel)
                        .map(|(galley, at)| galley.cursor_from_pos(pos - *at).index.0),
                    _ => None,
                };
                self.interaction.on_double_click(&hit, &index, body_char)
            }
        };
        for intent in intents {
            self.apply_intent(&index, intent);
        }
        self.focus_out_of_dragged_folder();
    }

    /// A folder dragged by its header must not hold the camera focus (the
    /// focus frame would move with it and nothing would appear to move):
    /// the focus goes up to the folder's parent, with nothing redrawn.
    fn focus_out_of_dragged_folder(&mut self) {
        let Some(folder) = self.interaction.dragged_folder() else {
            return;
        };
        let focus = &self.camera.focus;
        let inside = focus == folder || focus.starts_with(&format!("{folder}/"));
        if !inside {
            return;
        }
        let parent = self
            .frames
            .get(folder)
            .and_then(|f| f.parent.clone())
            .unwrap_or_default();
        let (f, g) = (self.frames.frame(focus), self.frames.frame(&parent));
        self.camera.reparent(f, g, &parent);
    }

    fn apply_intent(&mut self, index: &VaultIndex, intent: CanvasIntent) {
        match intent {
            CanvasIntent::Write(request) => self.outbox.push(Sent::new(request)),
            CanvasIntent::Select(selection) => {
                if let Some(Selection::Card(rel) | Selection::Folder(rel)) = &selection {
                    self.explorer_sync = Some(rel.clone());
                }
                self.selection = selection;
            }
            CanvasIntent::PanBy(delta) => self.apply_view_input(ViewInput::PanBy(delta)),
            CanvasIntent::Edit { rel, cursor } => self.request_edit(index, &rel, cursor),
            CanvasIntent::ExitEdit => self.exit_edit(),
            CanvasIntent::FlyFit { folder } => self.fly_fit(&folder),
            CanvasIntent::SourceAction { rel, action } => self.act_on_source(index, &rel, action),
        }
    }

    /// Keep, Dismiss or Open link on the source card `rel`: the one entry
    /// point of the footer, the card menu and the palette.
    pub fn source_action(&mut self, view: &VaultView, rel: &str, action: SourceAction) {
        let Some(index) = self.sync(view) else {
            return;
        };
        self.act_on_source(&index, rel, action);
    }

    fn act_on_source(&mut self, index: &VaultIndex, rel: &str, action: SourceAction) {
        // Keep or Dismiss on the card being written in: edit mode ends and
        // the write goes once its save has settled, so the frontmatter
        // write never conflicts with the editor.
        if action != SourceAction::OpenLink && self.held(rel) {
            if self.editing() == Some(rel) {
                self.exit_edit();
            }
            self.pending_sources.push(PendingSource::Action { rel: rel.to_owned(), action });
            return;
        }
        match action {
            SourceAction::Keep => self.keep_source(index, rel),
            SourceAction::Dismiss => self.dismiss_source(index, rel),
            SourceAction::OpenLink => self.open_link(rel),
        }
    }

    /// Dismiss (CR-2): one CardDismissed for a suggested card; the card and
    /// its provenance edge go at once and its selection clears. The vault
    /// thread trashes it and adds its key to the dismissed ledger.
    fn dismiss_source(&mut self, index: &VaultIndex, rel: &str) {
        if self.look_of(rel) != CardLook::Suggested {
            return;
        }
        let Some(note) = index.notes.get(rel) else {
            return;
        };
        self.outbox.push(Sent::new(WriteRequest {
            kind: WriteKind::Edit(Op::DismissSource),
            cmds: vec![VaultCmd::CardDismissed {
                rel: rel.to_owned(),
                base_hash: Some(note.hash),
            }],
        }));
        self.source_overlay.insert(rel.to_owned(), SourceOverlay::Dismissed);
        if self.selection == Some(Selection::Card(rel.to_owned())) {
            self.selection = None;
        }
        if self.menu_card.as_deref() == Some(rel) {
            self.menu_card = None;
        }
    }

    /// Open link: a source card's URL, only when it is http or https; any
    /// other scheme has nothing to open. It never keeps the card.
    fn open_link(&mut self, rel: &str) {
        if !self.look_of(rel).is_source() {
            return;
        }
        if let Some(url) = self.sources.get(rel).and_then(sources::openable_url) {
            self.open_url = Some(url.to_owned());
        }
    }

    /// Keep (CR-1): one CardKept for a suggested card, anchoring its
    /// provenance on the prompting line (`sources::keep_line`); the card
    /// looks kept at once.
    fn keep_source(&mut self, index: &VaultIndex, rel: &str) {
        if self.look_of(rel) != CardLook::Suggested {
            return;
        }
        let (Some(note), Some(meta)) = (index.notes.get(rel), self.sources.get(rel)) else {
            return;
        };
        let (path, _) = tapestry_source_meta::prompted_target(&meta.prompted_by);
        let prompting = index.notes.get(path).filter(|p| !p.rel.eq_ignore_ascii_case(rel));
        // An editor holds the prompting note: keep now, anchor later.
        let deferred = prompting.filter(|p| self.held(&p.rel)).map(|p| p.rel.clone());
        let anchor = match deferred {
            Some(_) => None,
            None => prompting.and_then(|p| self.anchor_in(p, &meta.query)),
        };
        self.outbox.push(Sent::new(WriteRequest {
            kind: WriteKind::Edit(Op::KeepSource),
            cmds: vec![VaultCmd::CardKept {
                rel: rel.to_owned(),
                base_hash: Some(note.hash),
                anchor,
            }],
        }));
        self.source_overlay.insert(rel.to_owned(), SourceOverlay::Kept);
        if let Some(prompting) = deferred {
            self.pending_sources.push(PendingSource::Anchor {
                card: rel.to_owned(),
                prompting,
            });
        }
    }

    /// Where Keep anchors in the prompting note `p` (its current text).
    fn anchor_in(&self, p: &NoteMeta, query: &str) -> Option<KeptAnchor> {
        let line = sources::keep_line(p, query, self.remembered.get(&p.rel).copied())?;
        Some(KeptAnchor {
            prompting_rel: p.rel.clone(),
            line,
            base_hash: Some(p.hash),
        })
    }

    /// An editor, open or parked, holds `rel`, or its save is on its way.
    fn held(&self, rel: &str) -> bool {
        self.editor.as_ref().is_some_and(|e| e.rel == rel)
            || self.parked.iter().any(|e| e.rel == rel)
            || self
                .outbox
                .iter()
                .chain(self.in_flight.values())
                .any(|s| matches!(&s.request.kind, WriteKind::SaveBody { rel: r } if r == rel))
    }

    /// A write naming the source card `rel` is queued or in flight.
    fn source_in_flight(&self, rel: &str) -> bool {
        let names = |cmd: &VaultCmd| match cmd {
            VaultCmd::CardKept { rel: r, .. } | VaultCmd::CardDismissed { rel: r, .. } => r == rel,
            VaultCmd::Restore { files } => files.iter().any(|f| f.rel == rel),
            _ => false,
        };
        self.outbox
            .iter()
            .chain(self.in_flight.values())
            .any(|s| s.request.cmds.iter().any(names))
    }

    /// Sends each waiting source write whose note no editor holds any
    /// more: an action runs as if just asked; an anchor goes as a second
    /// CardKept once the keep has settled, and is dropped when the card is
    /// no longer a kept source card waiting for its line.
    fn flush_pending_sources(&mut self, index: &VaultIndex) {
        for pending in std::mem::take(&mut self.pending_sources) {
            match pending {
                PendingSource::Action { rel, action } => {
                    if self.held(&rel) {
                        self.pending_sources.push(PendingSource::Action { rel, action });
                    } else {
                        self.act_on_source(index, &rel, action);
                    }
                }
                PendingSource::Anchor { card, prompting } => {
                    if self.held(&prompting) || self.source_in_flight(&card) {
                        self.pending_sources.push(PendingSource::Anchor { card, prompting });
                        continue;
                    }
                    let (Some(note), Some(meta), Some(p)) =
                        (index.notes.get(&card), self.sources.get(&card), index.notes.get(&prompting))
                    else {
                        continue;
                    };
                    let (path, id) = tapestry_source_meta::prompted_target(&meta.prompted_by);
                    if meta.suggested || id.is_some() || path != prompting {
                        continue;
                    }
                    let Some(anchor) = self.anchor_in(p, &meta.query) else {
                        continue;
                    };
                    self.outbox.push(Sent::new(WriteRequest {
                        kind: WriteKind::Anchor { card: card.clone() },
                        cmds: vec![VaultCmd::CardKept {
                            rel: card,
                            base_hash: Some(note.hash),
                            anchor: Some(anchor),
                        }],
                    }));
                }
            }
        }
    }

    /// Drops the deferred anchors of `card` (its keep failed or was undone).
    fn drop_pending_anchors(&mut self, card: &str) {
        self.pending_sources
            .retain(|p| !matches!(p, PendingSource::Anchor { card: c, .. } if c == card));
    }

    /// Flies to `folder` fitted to FOLDER_FIT of the canvas (the root fits
    /// all top-level content).
    fn fly_fit(&mut self, folder: &str) {
        if self.frames.get(folder).is_none() || !self.canvas.is_finite() {
            return;
        }
        let to = Camera::fit_folder(&self.frames, folder, self.canvas, FOLDER_FIT);
        self.fly = Some(Fly::new(&self.frames, &self.camera, to, self.now));
    }

    /// The edited card's screen rect in the last prepared visible list.
    fn edited_rect(&self) -> Option<egui::Rect> {
        self.editor.as_ref().and_then(|e| self.card_screen_rect(&e.rel))
    }

    /// The note being written in, if any (its ports are not offered).
    pub fn editing(&self) -> Option<&str> {
        self.editor.as_ref().map(|e| e.rel.as_str())
    }

    /// Opens `rel`'s card for writing, with the cursor at `cursor`, and
    /// selects it. When its body would be quantized under READABLE_EDIT_PT,
    /// the camera first flies its folder to one px per local unit with the
    /// card centred, and the editor opens when the fly lands.
    fn request_edit(&mut self, index: &VaultIndex, rel: &str, cursor: EditCursor) {
        let Some(note) = index.notes.get(rel) else {
            return;
        };
        if frames::is_folder_note(rel) {
            return;
        }
        self.selection = Some(Selection::Card(rel.to_owned()));
        let ppl = self.camera.px_per_local(
            self.frames.frame(&self.camera.focus),
            self.frames.frame(&note.folder),
        );
        let readable = cards::quantize_pt(cards::BODY_PT * ppl as f32)
            .is_some_and(|q| q >= READABLE_EDIT_PT);
        if readable {
            self.pending_edit = None;
            self.open_editor(note, cursor);
            return;
        }
        let r = drawn_rect(&self.interaction.overlay, &self.memo, note);
        let center = DVec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0);
        let to = Camera::centered_on(&self.frames, &note.folder, center, 1.0);
        self.fly = Some(Fly::new(&self.frames, &self.camera, to, self.now));
        self.pending_edit = Some((rel.to_owned(), cursor));
    }

    /// The editor of `note`, now: the same card keeps its buffer and moves
    /// its cursor; a buffer parked for this card comes back; another card's
    /// editor closes first.
    fn open_editor(&mut self, note: &NoteMeta, cursor: EditCursor) {
        let char_index = match cursor {
            EditCursor::End => None,
            EditCursor::Char(c) => Some(c),
        };
        let place = |editor: &mut CardEditor| {
            let end = editor.text.chars().count();
            editor.cursor = Some(char_index.map_or(end, |c| c.min(end)));
        };
        self.selection = Some(Selection::Card(note.rel.clone()));
        if let Some(editor) = &mut self.editor
            && editor.rel == note.rel
        {
            place(editor);
            return;
        }
        self.exit_edit();
        let editor = match self.parked.iter().position(|e| e.rel == note.rel) {
            Some(i) => {
                let mut editor = self.parked.remove(i);
                editor.on_snapshot(note);
                place(&mut editor);
                editor
            }
            None => CardEditor::open(note, char_index),
        };
        self.editor = Some(editor);
    }

    /// Leaves edit mode: the pending save is flushed. An editor whose save
    /// is still in flight waits in `parked` for its report; one with an open
    /// conflict keeps its buffer there until its card is opened again.
    fn exit_edit(&mut self) {
        self.complete = None;
        let Some(mut editor) = self.editor.take() else {
            return;
        };
        if let Some(request) = editor.exit() {
            self.outbox.push(Sent::new(request));
        }
        if editor.conflict.is_some() {
            self.notice = Some(Notice::error(edit::COPY_CONFLICT_STRIP, self.now));
            self.parked.push(editor);
        } else if editor.saving {
            self.parked.push(editor);
        }
    }

    /// A body save settled: the editor that sent it, open or parked, takes
    /// the result.
    fn settle_save(&mut self, rel: &str, request: &WriteRequest, outcomes: &[Outcome], failure: Option<WriteFailureKind>) {
        let sent = request.cmds.iter().find_map(|cmd| match cmd {
            VaultCmd::WriteBody { body, .. } => Some(body.as_str()),
            _ => None,
        });
        let after = outcomes
            .iter()
            .flat_map(|o| &o.files)
            .find(|f| f.rel == rel)
            .and_then(|f| f.after.as_deref());
        // Research reads each saved body once, as the file now is.
        if failure.is_none()
            && let Some(after) = after
        {
            self.saved.push((rel.to_owned(), after.to_owned()));
        }
        let open = self.editor.as_ref().is_some_and(|e| e.rel == rel && e.saving);
        let parked = if open {
            None
        } else {
            self.parked.iter().position(|e| e.rel == rel && e.saving)
        };
        let editor = match (self.editor.as_mut(), parked) {
            (Some(editor), _) if open => editor,
            (_, Some(i)) => &mut self.parked[i],
            _ => return,
        };
        match (failure, sent) {
            (None, Some(sent)) => {
                // Keep's first choice of line: where the caret was.
                if let Some(after) = after
                    && let Some(line) = caret_line(after, sent, editor.caret)
                {
                    let hash = layout::fnv1a64(after.as_bytes());
                    self.remembered.insert(rel.to_owned(), (hash, line));
                }
                editor.on_saved(sent, after)
            }
            // The file changed: the strip opens with the disk text.
            (Some(WriteFailureKind::Conflict), _) => {
                let note = self.index.as_ref().and_then(|i| i.notes.get(rel));
                editor.on_save_conflict(note);
            }
            _ => {
                editor.on_save_failed();
                self.notice = Some(Notice::error(notice::COPY_WRITE_FAILED, self.now));
            }
        }
        // A parked editor flushes what was typed after its last save; a
        // buffer that could not be saved waits for its card to open again.
        if let Some(i) = parked {
            if let Some(request) = self.parked[i].flush() {
                self.outbox.push(Sent::new(request));
            } else if !self.parked[i].is_dirty() {
                self.parked.remove(i);
            }
        }
    }

    /// Re-reads the pointer after the camera moved under a card drag.
    fn refresh_drag(&mut self) {
        let Some(index) = self.index.clone() else {
            return;
        };
        let place = SpacePlace {
            index: &index,
            frames: &self.frames,
            camera: &self.camera,
            canvas: self.canvas,
            memo: &self.memo,
            items: &self.items,
            rows: &self.rows,
            edges: &self.edges,
            footers: &self.footers,
        };
        self.interaction.refresh(&place);
    }

    /// One auto-pan step at `now` while a card or link drag sits in the
    /// edge band.
    fn auto_pan(&mut self, now: f64) -> bool {
        let dragging = self.interaction.dragged().is_some()
            || self.interaction.dragged_folder().is_some()
            || self.interaction.link_drag().is_some();
        let pos = match (dragging, self.interaction.pointer()) {
            (true, Some(pos)) => pos,
            _ => {
                self.last_tick = None;
                return false;
            }
        };
        let v = interact::auto_pan_velocity(pos, self.canvas);
        let dt = self.last_tick.map_or(0.0, |t| (now - t).clamp(0.0, 0.1)) as f32;
        self.last_tick = Some(now);
        if v == egui::Vec2::ZERO {
            return false;
        }
        if dt > 0.0 {
            self.apply_view_input(ViewInput::PanBy(v * dt));
            self.refresh_drag();
        }
        true
    }

    /// Sends queued writes to the worker, then takes every report that has
    /// arrived. Returns those reports (tests wait on them).
    pub fn pump(&mut self, host: &crate::vault_host::VaultHost) -> Vec<WriteReport> {
        for sent in std::mem::take(&mut self.outbox) {
            // Each job names the vault it was made for, so one queued just
            // before a vault switch is refused rather than applied to the
            // new vault.
            let cmds = sent.request.cmds.clone();
            let ticket = match &self.root {
                Some(root) => host.write_to(root, cmds),
                None => host.write(cmds),
            };
            match ticket {
                Ok(ticket) => {
                    self.in_flight.insert(ticket, sent);
                }
                // No worker: nothing was written.
                Err(_) => self.settle(sent, &[], Some(WriteFailureKind::Stopped)),
            }
        }
        let reports = host.drain_reports();
        for report in &reports {
            self.on_report(report);
        }
        reports
    }

    /// What became of a sent write: an edit pushes its undo entry, an undo
    /// or redo moves its entry across, and a failure shows its notice.
    pub fn on_report(&mut self, report: &WriteReport) {
        let Some(sent) = self.in_flight.remove(&report.ticket) else {
            return;
        };
        let failure = report.failure.as_ref().map(|f| f.kind);
        self.settle(sent, &report.outcomes, failure);
    }

    fn settle(&mut self, sent: Sent, outcomes: &[Outcome], failure: Option<WriteFailureKind>) {
        let now = self.now;
        let Sent { request, entry } = sent;
        if matches!(
            request.kind,
            WriteKind::Edit(Op::DismissSource) | WriteKind::Undo(Op::DismissSource) | WriteKind::Redo(Op::DismissSource)
        ) {
            // The ledger may have changed: read it again on the next batch.
            self.dismissed = None;
        }
        match (&request.kind, failure) {
            (WriteKind::Edit(op), failure) => {
                // Commands before a failed one stay applied; they undo too.
                if let Some(entry) = undo::entry_from(*op, outcomes) {
                    self.undo.push(entry);
                }
                match failure {
                    None => {
                        if let Some(VaultCmd::CreateNote { rel, .. }) = request.cmds.first()
                            && *op == Op::CreateNote
                        {
                            self.pending_select = Some(rel.clone());
                        }
                        if *op == Op::EditDescription {
                            self.follow_described_edge(&request, outcomes);
                        }
                        if *op == Op::RemoveConnection {
                            let removed = Notice::info(notice::COPY_REMOVED, now);
                            self.notice = Some(removed.with_action(NoticeAction::Undo));
                        }
                        if *op == Op::KeepSource {
                            let kept = Notice::info(notice::COPY_SOURCE_KEPT, now);
                            self.notice = Some(kept.with_action(NoticeAction::Undo));
                        }
                        if *op == Op::DismissSource {
                            let dismissed = Notice::info(notice::COPY_SOURCE_DISMISSED, now);
                            self.notice = Some(dismissed.with_action(NoticeAction::Undo));
                        }
                    }
                    Some(kind) => {
                        self.snap_back(&request);
                        self.notice = Some(Notice::error(edit_failure_copy(*op, kind), now));
                    }
                }
            }
            (WriteKind::Undo(op), None) => {
                if let Some(entry) = entry {
                    self.clear_overlays(&entry);
                    self.undo.push_redo(entry);
                }
                self.notice = Some(Notice::info(notice::undid(*op), now));
            }
            (WriteKind::Redo(op), None) => {
                if let Some(entry) = entry {
                    self.clear_overlays(&entry);
                    self.undo.push_undo_keep_redo(entry);
                }
                self.notice = Some(Notice::info(notice::redid(*op), now));
            }
            // A file changed since: nothing was written and the entry goes.
            (WriteKind::Undo(_) | WriteKind::Redo(_), Some(WriteFailureKind::Conflict)) => {
                self.notice = Some(Notice::error(notice::COPY_UNDO_CONFLICT, now));
            }
            // Any other failure keeps the entry where it was for another try.
            (WriteKind::Undo(_), Some(_)) => {
                if let Some(entry) = entry {
                    self.undo.push_undo_keep_redo(entry);
                }
                self.notice = Some(Notice::error(notice::COPY_WRITE_FAILED, now));
            }
            (WriteKind::Redo(_), Some(_)) => {
                if let Some(entry) = entry {
                    self.undo.push_redo(entry);
                }
                self.notice = Some(Notice::error(notice::COPY_WRITE_FAILED, now));
            }
            (WriteKind::SaveBody { rel }, failure) => {
                self.settle_save(rel, &request, outcomes, failure);
            }
            // A deferred Keep anchor: it joins the keep's undo entry while
            // that is on top, else it is its own keep source entry. No
            // notice on success; a failure leaves the card kept.
            (WriteKind::Anchor { card }, failure) => {
                let files: Vec<_> = outcomes.iter().flat_map(|o| o.files.iter().cloned()).collect();
                if !files.is_empty()
                    && !self.undo.merge_top(Op::KeepSource, card, &files)
                    && let Some(entry) = undo::entry_from(Op::KeepSource, outcomes)
                {
                    self.undo.push(entry);
                }
                if let Some(kind) = failure {
                    self.notice = Some(Notice::error(edit_failure_copy(Op::KeepSource, kind), now));
                }
                // A Cmd-Z that waited for this anchor runs now, unless the
                // keep is no longer the last edit.
                if self.undo_after_anchor.as_ref() == Some(card) {
                    self.undo_after_anchor = None;
                    if self.undo.top_is(Op::KeepSource, card) {
                        self.undo();
                    }
                }
            }
            // Research arrives quietly: no undo entry, selection or fly,
            // and a failed card is never retried. Each card is its own job,
            // so one collision never drops the rest of its batch; cards
            // that land within the Found window add up.
            (WriteKind::Research { .. }, failure) => {
                let created = request
                    .cmds
                    .iter()
                    .zip(outcomes)
                    .filter(|(cmd, outcome)| {
                        matches!(cmd, VaultCmd::CreateNote { .. })
                            && outcome.files.iter().any(|f| f.after.is_some())
                    })
                    .count();
                if created > 0 {
                    let earlier = match self.found {
                        Some((n, at)) if now - at < chip::FOUND_SECONDS => n,
                        _ => 0,
                    };
                    self.found = Some((earlier + created, now));
                }
                match failure {
                    None | Some(WriteFailureKind::Exists) => {}
                    Some(_) => {
                        self.notice = Some(Notice::error(notice::COPY_RESEARCH_FAILED, now));
                    }
                }
            }
        }
    }

    /// A selected connection whose description was rewritten keeps its
    /// selection: its span now ends elsewhere in the written text.
    fn follow_described_edge(&mut self, request: &WriteRequest, outcomes: &[Outcome]) {
        let Some(VaultCmd::SetLinkDescription { rel, span, .. }) = request.cmds.first() else {
            return;
        };
        if self.selection != Some(Selection::Edge { source: rel.clone(), span: span.clone() }) {
            return;
        }
        let after = outcomes
            .iter()
            .flat_map(|o| &o.files)
            .find(|f| f.rel == *rel)
            .and_then(|f| f.after.as_deref());
        if let Some(link) = after.and_then(|text| {
            tapestry_vault::links::parse(text)
                .into_iter()
                .find(|l| l.span.start == span.start)
        }) {
            self.selection = Some(Selection::Edge {
                source: rel.clone(),
                span: link.span,
            });
        }
    }

    /// The selected connection, as the snapshot names it.
    fn selected_edge(&self) -> Option<EdgeRef> {
        let Some(Selection::Edge { source, span }) = &self.selection else {
            return None;
        };
        let index = self.index.as_ref()?;
        let link = index.links.iter().find(|l| l.source == *source && l.span == *span)?;
        Some(EdgeRef {
            source: source.clone(),
            span: span.clone(),
            description: link.description.clone(),
        })
    }

    /// An edit or removal of `edge`, from a key or its context menu.
    fn act_on_edge(&mut self, action: EdgeAction, edge: &EdgeRef) {
        let Some(index) = self.index.clone() else {
            return;
        };
        for intent in self.interaction.on_edge_action(action, edge, &index) {
            self.apply_intent(&index, intent);
        }
    }

    /// A write that failed or was never sent: its cards snap back to their
    /// last written rect.
    fn snap_back(&mut self, request: &WriteRequest) {
        for cmd in &request.cmds {
            match cmd {
                VaultCmd::SetLayout { rel, .. } => {
                    self.interaction.overlay.remove(rel);
                }
                VaultCmd::SetFolderWorld { folder, .. } => {
                    self.interaction.folder_overlay.remove(folder);
                }
                // A Keep or Dismiss that failed: the card looks as it was.
                VaultCmd::CardKept { rel, .. } | VaultCmd::CardDismissed { rel, .. } => {
                    self.source_overlay.remove(rel);
                    self.drop_pending_anchors(rel);
                }
                _ => {}
            }
        }
    }

    fn clear_overlays(&mut self, entry: &UndoEntry) {
        for file in &entry.files {
            self.interaction.overlay.remove(&file.rel);
            self.source_overlay.remove(&file.rel);
            if frames::is_folder_note(&file.rel)
                && let Some((folder, _)) = file.rel.rsplit_once('/')
            {
                self.interaction.folder_overlay.remove(folder);
            }
        }
    }

    /// Cmd-Z on the graph: restores the last create, move or resize from
    /// the bytes the Store reported. Nothing to undo does nothing.
    pub fn undo(&mut self) {
        // On a page, or with the pen down, Cmd-Z takes back ink first
        // (strokes, erasing, lasso moves).
        if (self.ink.pen || self.full.is_some()) && self.ink.undo() {
            self.page_tools.picked.clear();
            return;
        }
        if self.undo_after_anchor.is_some() {
            // Already waiting for an anchor; that undo runs when it lands.
            return;
        }
        if let Some(entry) = self.undo.take_undo() {
            // An undone keep drops the anchor it was still waiting to write,
            // queued or not yet sent. One already on its way would land
            // first and make the restore conflict, so the undo waits for it.
            if entry.op == Op::KeepSource {
                let names = |card: &str| entry.files.iter().any(|f| f.rel == card);
                self.outbox
                    .retain(|s| !matches!(&s.request.kind, WriteKind::Anchor { card } if names(card)));
                for file in &entry.files {
                    self.drop_pending_anchors(&file.rel);
                }
                let flying = self.in_flight.values().find_map(|s| match &s.request.kind {
                    WriteKind::Anchor { card } if names(card) => Some(card.clone()),
                    _ => None,
                });
                if let Some(card) = flying {
                    self.undo.push_undo_keep_redo(entry);
                    self.undo_after_anchor = Some(card);
                    return;
                }
            }
            let request = WriteRequest {
                kind: WriteKind::Undo(entry.op),
                cmds: vec![undo::undo_cmd(&entry)],
            };
            self.outbox.push(Sent {
                request,
                entry: Some(entry),
            });
        }
    }

    /// Cmd-Shift-Z on the graph: puts the last undone edit back.
    pub fn redo(&mut self) {
        if let Some(entry) = self.undo.take_redo() {
            let request = WriteRequest {
                kind: WriteKind::Redo(entry.op),
                cmds: vec![undo::redo_cmd(&entry)],
            };
            self.outbox.push(Sent {
                request,
                entry: Some(entry),
            });
        }
    }

    /// Every body saved since the last call, as (rel, whole file text):
    /// one entry per successful save, none for a failed one.
    pub fn take_saved(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.saved)
    }

    /// The count and time of the last research batch that created cards.
    #[cfg(test)]
    pub fn research_found(&self) -> Option<(usize, f64)> {
        self.found
    }

    /// What the research chip and popover show: the worker's last status
    /// and counters, in arrival order. A pause or cap sent from the popover
    /// shows until the worker's answer matches it.
    pub fn set_research(&mut self, ui: ResearchUi) {
        if let (Some(sent), Some(status)) = (self.pause_sent, &ui.status)
            && (*status == tapestry_research::ResearchStatus::Paused) == sent
        {
            self.pause_sent = None;
        }
        if self.cap_sent == Some(ui.cap) {
            self.cap_sent = None;
        }
        self.research_ui = ui;
    }

    /// The pause and cap requests made since the last call, for the app to
    /// send to the research worker.
    pub fn take_research_intents(&mut self) -> Vec<ResearchIntent> {
        std::mem::take(&mut self.intents)
    }

    /// Cmd-K Research settings…: opens the popover (while the chip shows).
    pub fn open_research_popover(&mut self) {
        self.popover_open = true;
    }

    /// The selected source card, for the palette: its rel, look, and
    /// whether it has an http(s) link to open.
    pub fn selected_source(&self) -> Option<(String, CardLook, bool)> {
        let Some(Selection::Card(rel)) = &self.selection else {
            return None;
        };
        let look = self.look_of(rel);
        if !look.is_source() || self.source_overlay.get(rel) == Some(&SourceOverlay::Dismissed) {
            return None;
        }
        let openable = self.sources.get(rel).and_then(sources::openable_url).is_some();
        Some((rel.clone(), look, openable))
    }

    /// The suggested source cards of the snapshot (a dismiss on its way
    /// excluded), with their found times.
    fn suggested_sources(&self) -> Vec<(&str, Option<i64>)> {
        let Some(index) = &self.index else {
            return Vec::new();
        };
        self.sources
            .iter()
            .filter(|(rel, _)| {
                index.notes.contains_key(*rel)
                    && self.look_of(rel) == CardLook::Suggested
                    && self.source_overlay.get(*rel) != Some(&SourceOverlay::Dismissed)
            })
            .map(|(rel, meta)| (rel.as_str(), sources::found_ms(&meta.found)))
            .collect()
    }

    /// Show: flies to the suggested card found last, and selects it.
    fn show_latest(&mut self, view: &VaultView) {
        let latest = self
            .suggested_sources()
            .into_iter()
            .max_by_key(|(rel, found)| (*found, *rel))
            .map(|(rel, _)| rel.to_owned());
        if let Some(rel) = latest {
            self.navigate(view, NavigationTarget::new(NavigationKind::Note, &rel));
        }
    }

    /// The research chip and, while open, its popover. A press outside
    /// both closes the popover; a press on them never reaches the canvas
    /// (their own foreground layer) and leaves the in-card editor its
    /// keyboard unless it lands in the cap field.
    fn show_research(&mut self, ui: &egui::Ui, view: &VaultView, canvas: egui::Rect, face: &(chip::Dot, String, Color32), counter: &str) {
        let buttons: Vec<(egui::Pos2, bool)> = ui.input(|i| {
            i.events
                .iter()
                .filter_map(|e| match e {
                    egui::Event::PointerButton { pos, pressed, .. } => Some((*pos, *pressed)),
                    _ => None,
                })
                .collect()
        });
        let presses: Vec<egui::Pos2> = buttons.iter().filter(|(_, down)| *down).map(|(p, _)| *p).collect();
        let chip_rect = chip::chip_rect(canvas, chip::chip_width(ui.painter(), &face.1, counter));
        let popover = self.popover_rect.filter(|_| self.popover_open);
        let field = self.cap_field.filter(|_| self.popover_open);
        let in_chrome = |p: &egui::Pos2| chip_rect.contains(*p) || popover.is_some_and(|r| r.contains(*p));
        if self.popover_open && presses.iter().any(|p| !in_chrome(p)) {
            self.popover_open = false;
            self.cap_draft = None;
        }
        // egui gives up the editor's focus on a press or click elsewhere; one
        // on the chip or popover gives it straight back.
        if buttons.iter().any(|(p, _)| in_chrome(p) && field.is_none_or(|f| !f.contains(*p)))
            && let Some(editor) = &mut self.editor
        {
            editor.refocus();
        }
        let (rect, clicked) = chip::show_chip(ui, canvas, face, counter, self.popover_open);
        self.chip_at = Some(rect);
        if clicked {
            self.popover_open = !self.popover_open;
            self.cap_draft = None;
        }
        if !self.popover_open {
            self.popover_rect = None;
            self.cap_field = None;
            return;
        }
        let Some(status) = self.research_ui.status.clone() else {
            return;
        };
        let model = chip::PopoverModel {
            status: &status,
            today: self.research_ui.today,
            cap: self.cap_sent.unwrap_or(self.research_ui.cap),
            paused: self
                .pause_sent
                .unwrap_or(status == tapestry_research::ResearchStatus::Paused),
            waiting: self.suggested_sources().len(),
            tavily: self.research_ui.tavily,
        };
        let out = chip::show_popover(ui.ctx(), rect, &model, &mut self.cap_draft);
        self.popover_rect = Some(out.rect);
        self.cap_field = Some(out.field);
        for intent in out.intents {
            match intent {
                ResearchIntent::ShowLatest => {
                    self.show_latest(view);
                    self.popover_open = false;
                }
                ResearchIntent::Pause(paused) => {
                    self.pause_sent = Some(paused);
                    self.intents.push(intent);
                }
                ResearchIntent::SetCap(cap) => {
                    self.cap_sent = Some(cap);
                    self.intents.push(intent);
                }
            }
        }
    }

    /// Queues the source cards research found for the one vault writer.
    /// Their report comes back here like any write.
    pub fn queue_research(&mut self, view: &VaultView, batch: ResearchBatch, now: f64) {
        if self.sync(view).is_none() {
            return;
        }
        let Some(root) = self.root.clone() else {
            return;
        };
        self.now = self.now.max(now);
        let ResearchBatch { prompting_rel, cmds } = batch;
        // Source keys of research cards already on their way.
        let pending: std::collections::HashSet<String> = self
            .outbox
            .iter()
            .chain(self.in_flight.values())
            .filter(|s| matches!(s.request.kind, WriteKind::Research { .. }))
            .flat_map(|s| &s.request.cmds)
            .filter_map(|cmd| match cmd {
                VaultCmd::CreateNote { body, .. } => tapestry_source_meta::read(body),
                _ => None,
            })
            .map(|m| tapestry_source_meta::source_key(&m))
            .collect();
        let dismissed = self
            .dismissed
            .get_or_insert_with(|| tapestry_research::dismissed::load(&root));
        let known = crate::research_host::Known {
            cards: self.sources.keys(),
            rels_lower: self.sources.rels_lower(),
            dismissed,
            pending: &pending,
        };
        // One job per card: the vault thread stops a job at its first
        // failing command, and a name collision (`Exists`, silent) must not
        // drop the cards after it for good.
        for cmd in crate::research_host::fresh_sources(&known, &prompting_rel, cmds) {
            self.outbox.push(Sent::new(WriteRequest {
                kind: WriteKind::Research { prompting_rel: prompting_rel.clone() },
                cmds: vec![cmd],
            }));
        }
    }

    /// The Cmd-K New note command: a note at the canvas centre in the
    /// focus folder.
    pub fn new_note(&mut self, view: &VaultView) {
        let Some(index) = self.sync(view) else {
            return;
        };
        let folder = self.frames.nearest(&self.camera.focus).to_owned();
        let f = self.frames.frame(&self.camera.focus);
        let mut center = if self.canvas.is_finite() {
            self.camera
                .from_screen(f, self.frames.frame(&folder), self.canvas.center(), self.canvas)
        } else {
            self.camera.center
        };
        if !center.is_finite() {
            center = DVec2::ZERO;
        }
        let request = interact::create_note_request(&index, &folder, center);
        self.outbox.push(Sent::new(request));
    }

    /// The board's New drawing: a drawing note at the canvas centre, with
    /// the pen down to draw on it.
    pub fn new_drawing(&mut self, view: &VaultView) {
        let now = self.now;
        self.create_and_open(view, now);
    }



    /// The selected own notes the delete ball would delete.
    fn deletable(&self) -> Vec<String> {
        let Some(index) = &self.index else {
            return Vec::new();
        };
        self.picked
            .iter()
            .filter(|rel| !self.look_of(rel).is_source() && index.notes.contains_key(*rel))
            .cloned()
            .collect()
    }

    #[cfg(test)]
    fn notice_text(&self) -> Option<&str> {
        self.notice.as_ref().map(|n| n.text.as_str())
    }

    /// The graph destination: input, then `prepare`, then the cards.
    /// No keys are bound here; Cmd-plus, Cmd-minus and Cmd-0 stay egui's UI zoom.
    pub fn show(&mut self, ui: &mut egui::Ui, view: &VaultView) -> SpaceOutput {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(board::GROUND))
            .show(ui, |ui| self.show_inside(ui, view))
            .inner
    }

    fn show_inside(&mut self, ui: &mut egui::Ui, view: &VaultView) -> SpaceOutput {
        let canvas = ui.max_rect();
        let now = ui.input(|i| i.time);
        let response = ui.interact(canvas, ui.id().with("space"), egui::Sense::click_and_drag());
        self.canvas = canvas;
        self.ink.set_root(view.snapshot.as_ref().map(|s| s.root.as_path()));
        self.ink.reload_changed();
        self.drop_empty_notes();
        // A note open to the whole window is all there is.
        self.now = now;
        // The pen's events since the last frame (taken every frame, so none
        // are left over for the next stroke).
        let pen = crate::tablet::Frame::take(ui.ctx());
        // A pinch's fingers moving together, as a pan (taken every frame so
        // none is left over).
        let pinch_pan = crate::tablet::take_pinch_pan(ui.ctx().content_rect().size());
        // A Wacom tablet's two fingers: pan, zoom and turn together. While
        // they're down, the driver's own gestures would move the view twice.
        let wacom = crate::wacom::take();
        let pinch_pan = if wacom.active { egui::Vec2::ZERO } else { pinch_pan };
        if self.full.is_some() {
            if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
                self.leave_full(now);
            } else {
                self.prepare(view, canvas, now);
                self.show_full(ui, canvas, now, pen, pinch_pan, wacom);
                if self.full.is_some() {
                    return SpaceOutput {
                        canvas,
                        select_in_explorer: self.explorer_sync.take(),
                        open_url: self.open_url.take(),
                    };
                }
            }
        }
        let ball_at = board::ball_center(canvas);
        let delete_at = board::right_ball_center(canvas);

        // Any press or key stops a fly where it is.
        let (pressed, keyed) = ui.input(|i| {
            (
                i.pointer.any_pressed(),
                i.events
                    .iter()
                    .any(|e| matches!(e, egui::Event::Key { pressed: true, .. })),
            )
        });
        if pressed || keyed {
            self.fly = None;
        }

        // Esc while writing in a card: the space's own precedence. (In the
        // app the shell routes it here through `cancel` when egui has
        // already dropped the editor's focus.)
        if self.editor.is_some()
            && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
        {
            self.cancel();
        }
        // With the keyboard free, Enter edits a selected connection's
        // description and Delete or Backspace removes it.
        if self.editor.is_none()
            && self.interaction.describe.is_none()
            && !ui.ctx().egui_wants_keyboard_input()
            && let Some(edge) = self.selected_edge()
        {
            let keys = [egui::Key::Enter, egui::Key::Delete, egui::Key::Backspace];
            let pressed = keys
                .into_iter()
                .find(|k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, *k)));
            if let Some(action) = pressed.and_then(interact::edge_key_action) {
                self.act_on_edge(action, &edge);
            }
        }
        // With the keyboard free, Delete or Backspace dismisses a selected
        // suggested source card; on a kept card or an own note they do nothing.
        if self.editor.is_none()
            && self.interaction.describe.is_none()
            && !ui.ctx().egui_wants_keyboard_input()
            && let Some(Selection::Card(rel)) = self.selection.clone()
            && self.look_of(&rel) == CardLook::Suggested
            && let Some(index) = self.index.clone()
        {
            let pressed = [egui::Key::Delete, egui::Key::Backspace]
                .into_iter()
                .any(|k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k)));
            if pressed {
                self.act_on_source(&index, &rel, SourceAction::Dismiss);
            }
        }
        // With the keyboard free, Delete or Backspace moves a selected own
        // note to the trash (Cmd-Z brings it back).
        if self.editor.is_none()
            && self.interaction.describe.is_none()
            && !ui.ctx().egui_wants_keyboard_input()
            && let Some(Selection::Card(rel)) = self.selection.clone()
            && !self.look_of(&rel).is_source()
        {
            let pressed = [egui::Key::Delete, egui::Key::Backspace]
                .into_iter()
                .any(|k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k)));
            if pressed {
                let picked = self.deletable();
                self.confirm_delete = Some(if picked.is_empty() { vec![rel] } else { picked });
            }
        }
        // Enter with the keyboard free edits the selected card.
        if self.editor.is_none()
            && self.interaction.describe.is_none()
            && !ui.ctx().egui_wants_keyboard_input()
            && let Some(index) = self.index.clone()
        {
            let intents = interact::on_enter(self.selection.as_ref());
            if !intents.is_empty()
                && ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Enter))
            {
                for intent in intents {
                    self.apply_intent(&index, intent);
                }
            }
        }

        // Pointer gestures in event order. A press counts only where the
        // canvas is the top layer (not under a popup, notice or window).
        let layer = ui.layer_id();
        let ours = |pos: egui::Pos2| {
            canvas.contains(pos)
                && ui
                    .ctx()
                    .layer_id_at(pos)
                    .is_none_or(|l| l == layer || l.order == egui::Order::Background)
        };
        let (events, any_down) = ui.input(|i| (i.events.clone(), i.pointer.any_down()));
        for event in events {
            // The + ball makes a note on the press; the delete ball asks
            // before it deletes the selected one.
            match &event {
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, .. }
                    if ours(*pos) && self.zoom.is_none() =>
                {
                    if self.ball.contains(ball_at, *pos) {
                        self.ball.press();
                        // With a selection the ball is ✓: done selecting.
                        if self.picked.is_empty() {
                            self.create_and_open(view, now);
                            break;
                        }
                        self.clear_picked();
                        continue;
                    }
                    let deletable = self.deletable();
                    if !deletable.is_empty() && self.delete_ball.contains(delete_at, *pos) {
                        self.delete_ball.press();
                        self.confirm_delete = Some(deletable);
                        continue;
                    }
                    // A note's title or body: tap opens, hold selects.
                    match self.pick(*pos) {
                        Hit::Card { rel, part: CardPart::Title | CardPart::Body { .. } } => {
                            self.card_press(rel, *pos, now);
                            continue;
                        }
                        // Empty board: a drag pans as before; a tap (see the
                        // release) lets go of the selection.
                        Hit::Empty { .. } => self.empty_tap = Some(*pos),
                        _ => self.empty_tap = None,
                    }
                }
                egui::Event::PointerMoved(pos) if self.hold.is_some() => {
                    self.hold_move(*pos);
                    continue;
                }
                egui::Event::PointerButton { pos, pressed: false, .. } => {
                    self.ball.release();
                    self.delete_ball.release();
                    if self.hold.is_some() {
                        self.hold_release(now);
                        continue;
                    }
                    if let Some(at) = self.empty_tap.take()
                        && (*pos - at).length() <= select::SLOP
                    {
                        self.clear_picked();
                    }
                }
                _ => {}
            }
            let gesture = match event {
                egui::Event::PointerButton {
                    pos,
                    button,
                    pressed: true,
                    ..
                } if ours(pos) => interact::PointerButton::from_egui(button).map(|button| {
                    Gesture::Press {
                        pos,
                        button,
                        time: now,
                    }
                }),
                egui::Event::PointerMoved(pos) if self.interaction.is_armed() => {
                    Some(Gesture::Move { pos, time: now })
                }
                egui::Event::PointerButton {
                    pos,
                    pressed: false,
                    ..
                } if self.interaction.is_armed() => Some(Gesture::Release { pos, time: now }),
                _ => None,
            };
            if let Some(gesture) = gesture {
                self.apply_gesture(view, gesture, now);
            }
        }
        // A release egui never reported (the pointer left the window).
        if self.interaction.is_armed()
            && !any_down
            && let Some(pos) = self.interaction.pointer()
        {
            self.apply_gesture(view, Gesture::Release { pos, time: now }, now);
        }
        // A hold that has lasted long enough selects, even with the
        // pointer still.
        self.hold_tick(now);
        // On the board a double-click only edits a connection's label (a
        // tap opens a note; the + ball makes one).
        if response.double_clicked()
            && let Some(pos) = response.interact_pointer_pos()
            && matches!(self.pick(pos), Hit::EdgeLabel { .. })
        {
            self.apply_gesture(view, Gesture::DoubleClick { pos }, now);
        }

        // Fingers move the view: two-finger scroll pans, a pinch zooms about
        // the pointer, and a mouse wheel zooms too. Over the edited card
        // they scroll its text instead.
        let over_editor = |pos: egui::Pos2| self.edited_rect().is_some_and(|r| r.contains(pos));
        if let Some(pos) = response.hover_pos()
            && !over_editor(pos)
        {
            // While a Wacom tablet's two fingers are down, its driver's own
            // zoom and scroll would double them: the fingers lead.
            let mut g = if wacom.active { board::Gestures::NONE } else { board::Gestures::read(ui.ctx()) };
            g.pan += pinch_pan;
            if wacom.active {
                let size = canvas.size();
                let at = canvas.min + egui::vec2(wacom.center[0] * size.x, wacom.center[1] * size.y);
                g.pan += egui::vec2(wacom.pan[0] * size.x, wacom.pan[1] * size.y);
                if wacom.zoom != 1.0 {
                    self.apply_view_input(ViewInput::PinchAt { pos: at, factor: wacom.zoom });
                }
            }
            if g.pinch != 1.0 {
                self.apply_view_input(ViewInput::PinchAt { pos, factor: g.pinch });
            }
            if g.pan != egui::Vec2::ZERO {
                self.apply_view_input(ViewInput::PanBy(g.pan));
            }
            if g.wheel != 0.0 {
                self.apply_view_input(ViewInput::WheelAt { pos, scroll_y: g.wheel });
            }
        }

        let panning_edge = self.auto_pan(now);

        self.prepare(view, canvas, now);
        if self.fly.is_some()
            || self.pending.is_some()
            || !self.in_flight.is_empty()
            || panning_edge
        {
            ui.ctx().request_repaint();
        }
        // An unsaved buffer saves itself without further input.
        if let Some(editor) = &self.editor
            && editor.is_dirty()
        {
            let wait = (editor.changed_at + edit::AUTOSAVE_SECONDS - now).max(0.0);
            ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(wait + 0.01));
        }

        let hover = response
            .hover_pos()
            .filter(|p| self.edited_rect().is_none_or(|r| !r.contains(*p)))
            .map(|p| self.pick(p));
        let over_ball = response.hover_pos().is_some_and(|p| self.ball.contains(ball_at, p));
        let over_delete =
            !self.deletable().is_empty() && response.hover_pos().is_some_and(|p| self.delete_ball.contains(delete_at, p));
        let cursor = if over_ball || over_delete {
            Some(egui::CursorIcon::PointingHand)
        } else if self.interaction.is_resizing() {
            Some(egui::CursorIcon::ResizeNwSe)
        } else if self.interaction.link_drag().is_some() {
            Some(egui::CursorIcon::Crosshair)
        } else if self.interaction.is_panning()
            || self.interaction.dragged().is_some()
            || self.interaction.dragged_folder().is_some()
        {
            Some(egui::CursorIcon::Grabbing)
        } else {
            match &hover {
                Some(Hit::Card {
                    part: CardPart::Resize,
                    ..
                }) => Some(egui::CursorIcon::ResizeNwSe),
                Some(Hit::Card {
                    part: CardPart::Footer { .. },
                    ..
                }) => Some(egui::CursorIcon::PointingHand),
                Some(Hit::Card {
                    part: CardPart::Port { .. },
                    ..
                }) => Some(egui::CursorIcon::Crosshair),
                Some(Hit::Card { .. } | Hit::FolderHeader { .. }) => Some(egui::CursorIcon::Grab),
                _ => None,
            }
        };
        if let Some(cursor) = cursor {
            ui.ctx().set_cursor_icon(cursor);
        }

        // A header shows its folder's full name.
        if let Some(Hit::FolderHeader { folder }) = &hover
            && !self.interaction.is_armed()
        {
            response.clone().on_hover_text_at_pointer(folders::folder_name(folder));
        }
        // The title row holds one ellipsized line; its tooltip has the rest.
        if let Some(Hit::Card { rel, part: CardPart::Title }) = &hover
            && let Some(note) = self.index.as_ref().and_then(|i| i.notes.get(rel))
        {
            response.clone().on_hover_text_at_pointer(&note.title);
        }

        // Draw order (research Pattern 2): frames, edges, cards, ports and
        // labels, the editor. The edges' slot is filled once the cards have
        // recorded this frame's rows.
        let painter = ui.painter_at(canvas);
        board::paint_ground(&painter, canvas);
        if view.snapshot.is_some() {
            self.paint_frames(&painter, hover.as_ref());
        }
        let edge_slot = painter.add(egui::Shape::Noop);
        self.bodies.clear();
        self.rows.clear();
        self.footers.clear();
        let editing = self.editor.as_ref().map(|e| e.rel.clone());
        if let Some(index) = &self.index
            && view.snapshot.is_some()
        {
            let hovered = match &hover {
                Some(Hit::Card { rel, .. }) => Some(rel.as_str()),
                _ => None,
            };
            // Every visible card's ink, loaded once (then kept).
            for d in &self.items {
                if let Item::Card { rel } = &d.item {
                    self.ink.doc(rel);
                }
            }
            for d in &self.items {
                let Item::Card { rel } = &d.item else {
                    continue;
                };
                let Some(note) = index.notes.get(rel) else {
                    continue;
                };
                let picked = self.is_picked(rel);
                let state = if picked || self.selection.as_ref() == Some(&Selection::Card(rel.clone())) {
                    cards::CardState::Selected
                } else if hovered == Some(rel.as_str()) {
                    cards::CardState::Hover
                } else {
                    cards::CardState::Idle
                };
                let edited = editing.as_deref() == Some(rel.as_str());
                let look = self.look_of(rel);
                // A card is its page in small: shadow, sheet, text, and the
                // page's ink over them.
                if d.lod != pick::Lod::Block {
                    let radius = (12.0 * d.px_per_local).clamp(2.0, 14.0);
                    painter.add(board::card_shadow(1.0).as_shape(d.rect, radius));
                }
                if let Some(body) = cards::paint_card(&painter, d, note, index, state, edited, look) {
                    if let Some(area) = cards::body_area_with(d, look.footer_local()) {
                        let area = area.intersect(canvas);
                        let rows = cards::card_rows(note, d.rect, area, &body.0, body.1);
                        self.rows.insert(rel.clone(), rows);
                    }
                    self.bodies.insert(rel.clone(), body);
                }
                if d.lod != pick::Lod::Block
                    && let Some(doc) = self.ink.doc_get(rel)
                {
                    // Every visible layer at the frame the note shows.
                    let place = full::page_place(d.rect, d.rect.width() as f64 / d.px_per_local as f64);
                    let cels = doc.stack(doc.frame).0;
                    let ctx = painter.ctx().clone();
                    full::paint_cels(&mut self.tiles, &self.ink, &ctx, &painter, rel, &cels, place, d.rect, self.now);
                }
                // Selected: a blue line just outside the black border.
                if picked {
                    let radius = (12.0 * d.px_per_local).clamp(2.0, 14.0);
                    painter.rect_stroke(
                        d.rect.expand(4.0),
                        radius + 4.0,
                        egui::Stroke::new(2.5, board::SELECT_BLUE),
                        egui::StrokeKind::Middle,
                    );
                }
                let lit = match &hover {
                    Some(Hit::Card {
                        rel: r,
                        part: CardPart::Footer { button },
                    }) if r == rel && !self.interaction.is_armed() => Some(*button),
                    _ => None,
                };
                if let Some(meta) = self.sources.get(rel)
                    && let Some(footer) = sources::paint_footer(&painter, d, meta, look, lit)
                {
                    self.footers.insert(rel.clone(), footer);
                }
            }
        }
        self.paint_edges(&painter, edge_slot, hover.as_ref());
        // A source card's footer text tells where it came from.
        if let Some(pos) = response.hover_pos()
            && !self.interaction.is_armed()
            && let Some(lines) = self.provenance_tooltip(pos)
        {
            response.clone().on_hover_ui_at_pointer(|ui| {
                let mut lines = lines.into_iter();
                if let Some(first) = lines.next() {
                    ui.label(egui::RichText::new(first).size(cards::BODY_PT).color(crate::INK));
                }
                for line in lines {
                    ui.label(egui::RichText::new(line).size(cards::LABEL_PT).color(crate::MUTED));
                }
            });
        }
        // A hovered connection shows its whole description.
        if let Some(Hit::Edge { link } | Hit::EdgeLabel { link }) = &hover
            && !self.interaction.is_armed()
            && let Some(full) = self.edges.iter().find(|e| e.link == *link).and_then(|e| {
                let index = self.index.as_ref()?;
                index.links.get(e.link)?.description.clone()
            })
        {
            response.clone().on_hover_text_at_pointer(full);
        }
        self.paint_link_feedback(&painter, hover.as_ref());
        if let Some(Hit::Card {
            part: CardPart::Port { .. },
            ..
        }) = &hover
            && !self.interaction.is_armed()
        {
            response.clone().on_hover_text_at_pointer(cards::COPY_PORT_TOOLTIP);
        }
        // The editor over its card's body, after every card so it gets the
        // pointer (research Pattern 2 draw order).
        self.show_editor(ui, view, now);
        self.show_describe(ui);
        if std::mem::take(&mut self.close_menu) {
            egui::Popup::close_id(ui.ctx(), egui::Popup::context_menu(&response).get_id());
        }
        self.show_edge_menu(ui, &response);
        self.show_card_menu(ui, &response);
        // The ball, over everything on the board.
        let hover_pos = response.hover_pos();
        let over = hover_pos.is_some_and(|p| self.ball.contains(ball_at, p));
        self.ball.hover(over, hover_pos.map_or(0.0, |p| (p - ball_at).angle()));
        self.ball.step(now);
        let glyph = if self.picked.is_empty() { board::Glyph::Plus } else { board::Glyph::Check };
        self.ball.paint(&painter, ball_at, glyph, board::NEW_BALL);
        // The delete ball, and how many are selected, while own notes are.
        let deletable = self.deletable();
        if !deletable.is_empty() {
            let n = deletable.len();
            let label = if n == 1 { "1 note selected".to_owned() } else { format!("{n} notes selected") };
            painter.text(
                delete_at - egui::vec2(board::BALL_RADIUS * 1.35 + 14.0, 0.0),
                egui::Align2::RIGHT_CENTER,
                label,
                egui::FontId::proportional(20.0),
                crate::INK,
            );
            let over = hover_pos.is_some_and(|p| self.delete_ball.contains(delete_at, p));
            self.delete_ball.hover(over, hover_pos.map_or(0.0, |p| (p - delete_at).angle()));
            self.delete_ball.step(now);
            self.delete_ball.paint(&painter, delete_at, board::Glyph::Cross, board::DELETE_BALL);
        } else {
            self.delete_ball = board::Ball::default();
        }
        self.show_zoom(ui, canvas, now);
        self.show_confirm_delete(ui);
        ui.ctx().request_repaint();

        // The Phase 2 status lines.
        match &view.status {
            VaultStatus::Loading if view.snapshot.is_none() => {
                painter.text(
                    canvas.center(),
                    egui::Align2::CENTER_CENTER,
                    COPY_LOADING,
                    egui::FontId::proportional(14.0),
                    crate::FAINT,
                );
            }
            VaultStatus::Error(_) if view.snapshot.is_none() => {
                painter.text(
                    canvas.center(),
                    egui::Align2::CENTER_CENTER,
                    COPY_OPEN_FAILED,
                    egui::FontId::proportional(14.0),
                    crate::FAINT,
                );
            }
            VaultStatus::Error(_) => {
                let (line, _) = workspace_overlay_rects(canvas, true, false);
                painter.text(
                    line.map_or(canvas.left_top(), |r| r.left_top()),
                    egui::Align2::LEFT_TOP,
                    COPY_OPEN_FAILED,
                    egui::FontId::proportional(12.0),
                    crate::FAINT,
                );
            }
            VaultStatus::Loading | VaultStatus::Ready => {}
        }
        if view.status == VaultStatus::Ready
            && let Some(index) = &self.index
            && index.notes.keys().all(|rel| frames::is_folder_note(rel))
        {
            // The board is a blank green page until the first note.
        }

        // The research chip, once the vault has a snapshot and the worker
        // has reported (never while loading, with no vault, or research off).
        // The board shows no chrome: no research chip, no breadcrumb.
        let chip = match (&view.snapshot, &self.research_ui.status) {
            (Some(_), Some(status)) if SHOW_CHROME => {
                let face = chip::chip_face(status, self.found, now);
                let counter = chip::counter(self.research_ui.today, self.research_ui.cap);
                let width = chip::chip_width(&painter, &face.1, &counter);
                Some((face, counter, width))
            }
            _ => None,
        };
        if chip.is_none() {
            self.popover_open = false;
            self.chip_at = None;
            self.popover_rect = None;
            self.cap_field = None;
            self.cap_draft = None;
        }

        // The breadcrumb takes the Phase 2 title slot, below the
        // partial-error line when that shows; a click flies to its folder.
        // While the chip shows it stops 16 short of it.
        if SHOW_CHROME && let Some(snapshot) = &view.snapshot {
            let partial = matches!(view.status, VaultStatus::Error(_));
            if let (_, Some(slot)) = workspace_overlay_rects(canvas, partial, true) {
                let room = chip.as_ref().map_or(0.0, |(_, _, w)| w + chip::CRUMB_CLEARANCE);
                let slot = egui::Rect::from_min_size(slot.min, egui::vec2((slot.width() - room).max(0.0), slot.height()));
                let vault = snapshot.root.file_name().map_or_else(
                    || snapshot.root.display().to_string(),
                    |name| name.to_string_lossy().into_owned(),
                );
                let font = egui::FontId::proportional(folders::CRUMB_PT);
                let measure = |text: &str| {
                    painter.layout_no_wrap(text.to_owned(), font.clone(), crate::INK).size().x
                };
                let crumbs = folders::breadcrumb_segments(&vault, &self.camera.focus, slot.width(), &measure);
                if let Some(target) = folders::show_breadcrumb(ui, slot, &crumbs) {
                    self.fly_fit(&target);
                    ui.ctx().request_repaint();
                }
            }
        }
        if let Some((face, counter, _)) = &chip {
            self.show_research(ui, view, canvas, face, counter);
        }

        // The notice, over the canvas; its Undo button undoes.
        if self.notice.as_ref().is_some_and(|n| n.expired(now)) {
            self.notice = None;
        }
        let action = self.notice.as_mut().and_then(|n| n.paint(ui, canvas, now));
        if action == Some(NoticeAction::Undo) {
            self.undo();
        }
        SpaceOutput {
            canvas,
            select_in_explorer: self.explorer_sync.take(),
            open_url: self.open_url.take(),
        }
    }
}

impl Space {
    /// The provenance tooltip of the source-card footer text under `pos`
    /// (this frame's footers), with the prompting note's title when
    /// `prompted-by` still resolves.
    fn provenance_tooltip(&self, pos: egui::Pos2) -> Option<Vec<String>> {
        let index = self.index.as_ref()?;
        let (rel, _) = self.footers.iter().find(|(_, f)| f.label.contains(pos))?;
        let meta = self.sources.get(rel)?;
        let (path, _) = tapestry_source_meta::prompted_target(&meta.prompted_by);
        let title = index.notes.get(path).map(|n| n.title.as_str());
        Some(sources::tooltip_lines(meta, title, sources::local_offset(meta)))
    }

    /// Every drawn folder frame, parents before children, under the edges
    /// and cards. A selected or dragged folder is drawn heavier, a hovered
    /// header lighter.
    fn paint_frames(&self, painter: &egui::Painter, hover: Option<&Hit>) {
        let dragged = self.interaction.dragged_folder();
        for d in &self.items {
            if !matches!(d.item, Item::Frame { .. }) {
                continue;
            }
            let folder = &d.folder;
            let Some(frame) = self.frames.get(folder) else {
                continue;
            };
            let selected = self.selection.as_ref() == Some(&Selection::Folder(folder.clone()));
            let state = if selected || dragged == Some(folder.as_str()) {
                folders::FrameState::Selected
            } else if matches!(hover, Some(Hit::FolderHeader { folder: f }) if f == folder) {
                folders::FrameState::HeaderHover
            } else {
                folders::FrameState::Idle
            };
            folders::paint_frame(painter, d, frame, state);
        }
    }

    /// The in-card editor of the edited card, when its body is on screen
    /// at a drawable size, with its conflict strip and `[[` autocomplete.
    fn show_editor(&mut self, ui: &mut egui::Ui, view: &VaultView, now: f64) {
        let (Some(editor), Some(index)) = (self.editor.as_mut(), self.index.clone()) else {
            return;
        };
        let Some(note) = index.notes.get(&editor.rel) else {
            return;
        };
        let Some(d) = self.items.iter().find(|d| matches!(&d.item, Item::Card { rel } if *rel == editor.rel)) else {
            return;
        };
        let (Some(area), Some(q)) = (
            // Kept or suggested, a source card's body ends at the footer.
            cards::body_area_with(d, self.sources.look(&editor.rel).footer_local()),
            cards::quantize_pt(cards::BODY_PT * d.px_per_local),
        ) else {
            return;
        };
        let wrap_local = area.width() / d.px_per_local;
        // The conflict strip takes the top of the body while it shows.
        let (strip, write) = edit::show_conflict_strip(ui, editor, area, d.px_per_local, now);
        if let Some(write) = write {
            self.outbox.push(Sent::new(write));
        }
        let text_area = egui::Rect::from_min_max(egui::pos2(area.min.x, area.min.y + strip), area.max);
        if text_area.height() <= 0.0 {
            return;
        }

        // The popup's keys never reach the TextEdit.
        if let Some(complete) = &mut self.complete
            && complete.stage == CompleteStage::Pick
        {
            complete.refresh(view, &editor.rel);
            for key in edit::take_popup_keys(ui) {
                match key {
                    egui::Key::ArrowUp => complete.step(-1),
                    egui::Key::ArrowDown => complete.step(1),
                    egui::Key::Enter => {
                        complete.pick(complete.selected);
                    }
                    _ => {
                        self.complete = None;
                        editor.refocus();
                        break;
                    }
                }
            }
        }

        let mut layouter = cards::body_layouter(note, &index, q, wrap_local, crate::MUTED);
        let output = edit::show_editor(ui, editor, text_area, q, &mut layouter, now);

        // `[[` before the caret opens the popup as it is typed, and its
        // query follows the typing; anything else closes it.
        let query = edit::link_query(&editor.text, editor.caret);
        match (&mut self.complete, query) {
            (None, Some((start, query))) if output.response.changed() => {
                let mut complete = LinkComplete::new(start, query);
                complete.refresh(view, &editor.rel);
                self.complete = Some(complete);
            }
            (Some(complete), Some((start, query)))
                if complete.stage == CompleteStage::Pick && complete.start == start =>
            {
                if complete.query != query {
                    complete.query = query;
                    complete.refresh(view, &editor.rel);
                }
            }
            (Some(complete), _) if complete.stage == CompleteStage::Pick => self.complete = None,
            _ => {}
        }
        let Some(complete) = &mut self.complete else {
            return;
        };
        if complete.stage == CompleteStage::Pick {
            let caret = output.galley.pos_from_cursor(CCursor::new(editor.text[..editor.caret.min(editor.text.len())].chars().count()));
            complete.anchor = egui::pos2(
                output.galley_pos.x + caret.min.x,
                output.galley_pos.y + caret.max.y + 4.0,
            );
        }
        let root = self.root.clone().unwrap_or_default();
        let popup = egui::Id::new(("space-link-complete", &editor.rel));
        match &mut complete.stage {
            CompleteStage::Pick => {
                if let Some(row) = edit::show_popup(ui.ctx(), popup, complete, &root) {
                    complete.pick(row);
                }
            }
            CompleteStage::Describe { target, field } => {
                let target = target.clone();
                match field.show(ui.ctx(), popup.with("describe"), complete.anchor) {
                    Some(describe::DescribeOutcome::Submit(description)) => {
                        let done = edit::insert_link(editor, complete, &index, &target, &description, now);
                        if done.is_err() {
                            self.notice = Some(Notice::error(notice::COPY_LINK_REFUSED, now));
                            editor.refocus();
                        }
                        self.complete = None;
                    }
                    Some(describe::DescribeOutcome::Cancel) => {
                        self.complete = None;
                        editor.refocus();
                    }
                    None => {}
                }
            }
        }
        ui.ctx().request_repaint();
    }
}

impl Space {
    /// The geometry the edges of this frame are built against.
    fn scene<'a>(
        &'a self,
        index: &'a VaultIndex,
        rect_of: &'a dyn Fn(&NoteMeta) -> layout::Rect,
    ) -> edges::Scene<'a> {
        edges::Scene {
            index,
            items: &self.items,
            rows: &self.rows,
            frames: &self.frames,
            camera: &self.camera,
            canvas: self.canvas,
            rect_of,
        }
    }

    /// Links whose description edit or removal is on its way, by source
    /// and span: drawn at half alpha until the write reports.
    fn links_in_flight(&self) -> Vec<(String, std::ops::Range<usize>)> {
        let sent = self.outbox.iter().chain(self.in_flight.values());
        sent.flat_map(|s| &s.request.cmds)
            .filter_map(|cmd| match cmd {
                VaultCmd::SetLinkDescription { rel, span, .. }
                | VaultCmd::RemoveLink { rel, span, .. } => Some((rel.clone(), span.clone())),
                _ => None,
            })
            .collect()
    }

    /// Connections not written yet: a drop being described and Connect
    /// writes in flight, as (source, line, target, target line).
    fn pending_connects(&self) -> Vec<(String, usize, String, Option<usize>)> {
        let mut out = Vec::new();
        if let Some(interact::Describe::Connect {
            source_rel,
            line,
            target,
            ..
        }) = &self.interaction.describe
        {
            out.push((source_rel.clone(), *line, target.rel.clone(), target.line));
        }
        let sent = self.outbox.iter().chain(self.in_flight.values());
        for cmd in sent.flat_map(|s| &s.request.cmds) {
            if let VaultCmd::AddLink {
                source_rel,
                line,
                target_rel,
                target_line,
                ..
            } = cmd
            {
                out.push((source_rel.clone(), *line, target_rel.clone(), *target_line));
            }
        }
        out
    }

    /// Builds this frame's edges from the rows the cards just recorded and
    /// fills the edge slot under the cards; labels and source dots go on
    /// top of the cards.
    fn paint_edges(
        &mut self,
        painter: &egui::Painter,
        slot: egui::layers::ShapeIdx,
        hover: Option<&Hit>,
    ) {
        let Some(index) = self.index.clone() else {
            self.edges.clear();
            return;
        };
        // Hover names last frame's edge; edges are matched by source and span.
        let hovered = match hover {
            Some(Hit::Edge { link } | Hit::EdgeLabel { link }) => self
                .edges
                .iter()
                .find(|e| e.link == *link)
                .map(|e| (e.source.clone(), e.span.clone())),
            _ => None,
        };
        let selected = match &self.selection {
            Some(Selection::Edge { source, span }) => Some((source.clone(), span.clone())),
            _ => None,
        };
        let in_flight = self.links_in_flight();
        let is = |e: &EdgeGeom, which: &Option<(String, std::ops::Range<usize>)>| {
            which.as_ref().is_some_and(|(s, r)| *s == e.source && *r == e.span)
        };
        let (overlay, memo) = (&self.interaction.overlay, &self.memo);
        let rect_of = |n: &NoteMeta| drawn_rect(overlay, memo, n);
        let scene = self.scene(&index, &rect_of);
        let measure = |text: &str, q: f32| {
            painter
                .layout_no_wrap(text.to_owned(), egui::FontId::proportional(q), crate::MUTED)
                .size()
        };
        let built = edges::build_edges(&scene, &measure);
        // Provenance edges share the slot under the cards but never join
        // `self.edges`, so pick, hover and menus only know connections.
        let provenance = self.provenance_geoms(&scene, &index);
        let pending: Vec<[egui::Pos2; 4]> = self
            .pending_connects()
            .into_iter()
            .filter_map(|(source, line, target, target_line)| {
                scene.pending(&source, line, &target, target_line)
            })
            .collect();
        let alpha = |e: &EdgeGeom| {
            let flying = in_flight.iter().any(|(s, r)| *s == e.source && *r == e.span);
            e.alpha * if flying { edges::IN_FLIGHT_ALPHA } else { 1.0 }
        };
        let mut curves = sources::provenance_shapes(&provenance);
        for e in &built {
            let width = if is(e, &selected) {
                edges::SELECTED_PX
            } else if is(e, &hovered) {
                edges::HOVER_PX
            } else {
                e.stroke
            };
            curves.push(egui::Shape::from(edges::curve(e.points, width, alpha(e))));
        }
        for points in &pending {
            curves.push(egui::Shape::from(edges::curve(*points, edges::IDLE_PX, edges::IN_FLIGHT_ALPHA)));
        }
        painter.set(slot, egui::Shape::Vec(curves));
        for e in &built {
            edges::paint_dot(painter, e.points[0], alpha(e));
        }
        for g in &provenance {
            if let Some(dot) = g.dot {
                edges::paint_dot(painter, dot, g.alpha);
            }
        }
        for points in &pending {
            edges::paint_dot(painter, points[0], edges::IN_FLIGHT_ALPHA);
        }
        for e in &built {
            edges::paint_label(painter, e, is(e, &selected), alpha(e));
        }
        self.edges = built;
    }

    /// The port on the hovered line, and while a link drag is live: the
    /// source row tint, the curve to the pointer, the target outline and
    /// the bar beside the snapped block.
    fn paint_link_feedback(&self, painter: &egui::Painter, hover: Option<&Hit>) {
        let link = self.interaction.link_drag();
        if link.is_none()
            && !self.interaction.is_armed()
            && let Some(Hit::Card {
                rel,
                part: CardPart::Port { line } | CardPart::Body { line: Some(line) },
            }) = hover
            && self.editing() != Some(rel.as_str())
            && let Some(rows) = self.rows.get(rel)
            && let Some(row) = rows.row(*line).filter(|r| r.linkable)
        {
            cards::paint_port(painter, rows.port_pos(row));
        }
        let Some((source, line, from, over)) = link else {
            return;
        };
        let visible = self
            .rows
            .get(source)
            .and_then(|r| Some((r, r.row(line).filter(|row| row.visible)?)));
        let start = match visible {
            Some((rows, row)) => {
                let tint = egui::Rect::from_x_y_ranges(rows.body.x_range(), row.y_min..=row.y_max);
                painter.rect_filled(tint, 0.0, LINK.gamma_multiply(0.12));
                rows.port_pos(row)
            }
            None => self.card_screen_rect(source).map_or(from, |r| r.center()),
        };
        if let Some(pointer) = self.interaction.pointer() {
            painter.add(edges::curve(edges::edge_points(start, pointer), edges::IDLE_PX, 1.0));
        }
        cards::paint_port(painter, start);
        let Some(target) = over else {
            return;
        };
        let target_card = |d: &&Drawn| matches!(&d.item, Item::Card { rel } if *rel == target.rel);
        let Some(d) = self.items.iter().find(target_card) else {
            return;
        };
        let radius = (12.0 * d.px_per_local).clamp(2.0, 14.0);
        painter.rect_stroke(d.rect, radius, egui::Stroke::new(2.0, LINK), egui::StrokeKind::Inside);
        let (Some(first), Some(rows), Some(note)) = (
            target.line,
            self.rows.get(&target.rel),
            self.index.as_ref().and_then(|i| i.notes.get(&target.rel)),
        ) else {
            return;
        };
        let block = tapestry_vault::blocks::segment(&note.text)
            .into_iter()
            .find(|b| b.lines.contains(&first));
        let spans: Vec<_> = block
            .iter()
            .flat_map(|b| b.lines.clone())
            .filter_map(|l| rows.row(l).filter(|r| r.visible))
            .collect();
        if let (Some(top), Some(bottom)) = (
            spans.iter().map(|r| r.y_min).reduce(f32::min),
            spans.iter().map(|r| r.y_max).reduce(f32::max),
        ) {
            let x = d.rect.min.x + 2.0;
            let bar = egui::Rect::from_x_y_ranges(x..=x + 3.0, top..=bottom);
            painter.rect_filled(bar, 0.0, LINK);
        }
    }

    /// The context menu of a right-clicked connection: Edit description and
    /// Remove connection, mapped to the same actions as Enter and Delete.
    fn show_edge_menu(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let Some(edge) = self.menu_edge.clone() else {
            return;
        };
        let mut picked = None;
        let shown = response.context_menu(|ui| {
            let items = interact::edge_menu_items();
            for (label, action) in items.into_iter().zip(interact::EDGE_MENU_ACTIONS) {
                if ui.button(label).clicked() {
                    picked = Some(action);
                    ui.close();
                }
            }
        });
        if shown.is_some() {
            self.menu_open = true;
        } else if self.menu_open || !ui.input(|i| i.pointer.secondary_down()) {
            self.menu_edge = None;
            self.menu_open = false;
        }
        if let Some(action) = picked {
            self.menu_edge = None;
            self.menu_open = false;
            self.act_on_edge(action, &edge);
        }
    }

    /// The card menu of a right-clicked source card: Keep source, Dismiss
    /// source and Open link, as available (the same actions as the footer).
    fn show_card_menu(&mut self, ui: &egui::Ui, response: &egui::Response) {
        let Some(rel) = self.menu_card.clone() else {
            return;
        };
        let items = self.card_menu_items(&rel);
        if items.is_empty() {
            self.menu_card = None;
            return;
        }
        let mut picked = None;
        let shown = response.context_menu(|ui| {
            for (label, action) in &items {
                if ui.button(*label).clicked() {
                    picked = Some(*action);
                    ui.close();
                }
            }
        });
        if shown.is_some() {
            self.menu_open = true;
        } else if self.menu_open || !ui.input(|i| i.pointer.secondary_down()) {
            self.menu_card = None;
            self.menu_open = false;
        }
        if let Some(action) = picked {
            self.menu_card = None;
            self.menu_open = false;
            if let Some(index) = self.index.clone() {
                self.act_on_source(&index, &rel, action);
            }
        }
    }

    /// The card menu items of `rel` as it looks now.
    fn card_menu_items(&self, rel: &str) -> Vec<(&'static str, SourceAction)> {
        let openable = self.sources.get(rel).and_then(sources::openable_url).is_some();
        interact::source_menu_items(self.look_of(rel), openable)
    }

    /// This frame's provenance edges, as the pending overlays show them: a
    /// Keep on its way draws solid, a Dismiss on its way draws nothing.
    fn provenance_geoms(&self, scene: &edges::Scene, index: &VaultIndex) -> Vec<sources::ProvenanceGeom> {
        let mut geoms = sources::build_provenance(scene, &self.sources, index);
        geoms.retain(|g| self.source_overlay.get(&g.card) != Some(&SourceOverlay::Dismissed));
        for g in &mut geoms {
            if self.source_overlay.get(&g.card) == Some(&SourceOverlay::Kept) {
                g.dashed = false;
            }
        }
        geoms
    }

    /// The description field of a connection being made, at its curve's
    /// midpoint, or of one being described again, at its label; Enter
    /// writes it, Esc closes it.
    fn show_describe(&mut self, ui: &egui::Ui) {
        let Some(index) = self.index.clone() else {
            return;
        };
        let at = match &self.interaction.describe {
            None => return,
            Some(interact::Describe::Connect {
                source_rel,
                line,
                target,
                ..
            }) => {
                let (overlay, memo) = (&self.interaction.overlay, &self.memo);
                let rect_of = |n: &NoteMeta| drawn_rect(overlay, memo, n);
                self.scene(&index, &rect_of)
                    .pending(source_rel, *line, &target.rel, target.line)
                    .map(|p| edges::curve(p, 1.0, 1.0).sample(0.5))
            }
            Some(interact::Describe::Edit { source, span, .. }) => self
                .edges
                .iter()
                .find(|e| e.source == *source && e.span == *span)
                .map(|e| {
                    let mid = || edges::curve(e.points, 1.0, 1.0).sample(0.5);
                    e.label_rect.map_or_else(mid, |r| r.left_bottom())
                }),
        };
        let at = at
            .or(self.interaction.pointer())
            .unwrap_or(self.canvas.center());
        let id = egui::Id::new("space-link-describe");
        let Some(describe) = &mut self.interaction.describe else {
            return;
        };
        let outcome = describe.field_mut().show(ui.ctx(), id, at);
        if let Some(outcome) = outcome {
            for intent in self.interaction.on_describe(outcome, &index) {
                self.apply_intent(&index, intent);
            }
        }
        ui.ctx().request_repaint();
    }
}

/// The 0-based file line of `caret` (a byte offset into the typed body)
/// in `after`, the whole file a save of `sent` left: the Store keeps the
/// frontmatter bytes before the body, so they are `after`'s first
/// `after.len() - sent.len()` bytes. `None` when `after` does not end
/// with `sent`.
fn caret_line(after: &str, sent: &str, caret: usize) -> Option<usize> {
    let front = after.strip_suffix(sent)?;
    let mut at = caret.min(sent.len());
    while !sent.is_char_boundary(at) {
        at -= 1;
    }
    Some(front.matches('\n').count() + sent[..at].matches('\n').count())
}

/// The space's view of the canvas for the gesture state machine.
struct SpacePlace<'a> {
    index: &'a VaultIndex,
    frames: &'a Frames,
    camera: &'a Camera,
    canvas: egui::Rect,
    memo: &'a HashMap<String, layout::Rect>,
    items: &'a [Drawn],
    rows: &'a HashMap<String, cards::CardRows>,
    edges: &'a [EdgeGeom],
    footers: &'a HashMap<String, SourceFooter>,
}

impl Place for SpacePlace<'_> {
    fn card(&self, rel: &str) -> Option<CardAt> {
        let note = self.index.notes.get(rel)?;
        Some(CardAt {
            folder: note.folder.clone(),
            rect: placed_rect(self.memo, note),
            computed: note.rect.is_none(),
        })
    }

    fn folder(&self, rel: &str) -> Option<FolderAt> {
        Some(FolderAt {
            parent: self.frames.get(rel)?.parent.clone()?,
            origin: self.frames.origin_in_parent(rel)?,
            level_scale: self.frames.level_scale(rel),
        })
    }

    fn local(&self, folder: &str, pos: egui::Pos2) -> DVec2 {
        let f = self.frames.frame(&self.camera.focus);
        self.camera.from_screen(f, self.frames.frame(folder), pos, self.canvas)
    }

    fn hit(&self, pos: egui::Pos2) -> Hit {
        pick::footer_hit(self.items, self.footers, pos).unwrap_or_else(|| {
            pick::pick(self.items, self.rows, self.edges, self.frames, self.camera, self.canvas, pos)
        })
    }

    fn index(&self) -> &VaultIndex {
        self.index
    }

    fn edge(&self, link: usize) -> Option<interact::EdgeRef> {
        let e = self.edges.iter().find(|e| e.link == link)?;
        let description = self
            .index
            .links
            .iter()
            .find(|l| l.source == e.source && l.span == e.span)
            .and_then(|l| l.description.clone());
        Some(interact::EdgeRef {
            source: e.source.clone(),
            span: e.span.clone(),
            description,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::{
        ExplorerRow, PaletteAction, explorer_navigation_target, explorer_rows, palette_entries,
    };
    use crate::vault_host::{VaultHost, VaultSnapshot, WriteFailure, WriteFailureKind};
    use interact::PointerButton;
    use tapestry_vault::frontmatter;
    use test_support::{
        Headless, canvas, edit_outside, fixture_root, index_of, nested_view, nested_view_with,
        paint, pump_until_report, temp_nested_vault, view_of, wait_snapshot,
    };

    fn assert_near(actual: egui::Pos2, expected: egui::Pos2, tolerance: f32) {
        assert!(
            (actual - expected).length() <= tolerance,
            "expected {expected:?}, got {actual:?}"
        );
    }

    impl Space {
        /// Screen px per local unit of `folder` under the current camera.
        fn ppl(&self, folder: &str) -> f64 {
            self.camera.px_per_local(
                self.frames.frame(&self.camera.focus),
                self.frames.frame(folder),
            )
        }

        /// Where the port of file line `line` of `rel` was last painted.
        pub fn port_pos(&self, rel: &str, line: usize) -> Option<egui::Pos2> {
            let rows = self.rows.get(rel)?;
            Some(rows.port_pos(rows.row(line)?))
        }

        /// The middle of the body at the centre of file line `line`'s row.
        pub fn line_row_center(&self, rel: &str, line: usize) -> Option<egui::Pos2> {
            let rows = self.rows.get(rel)?;
            Some(egui::pos2(rows.body.center().x, rows.row(line)?.center))
        }
    }

    fn pointer(pos: egui::Pos2, pressed: Option<bool>) -> Vec<egui::Event> {
        let mut events = vec![egui::Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            events.push(egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            });
        }
        events
    }

    fn beziers(shapes: &[egui::epaint::Shape]) -> Vec<egui::epaint::CubicBezierShape> {
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::epaint::Shape::CubicBezier(c) => Some(c.clone()),
                _ => None,
            })
            .collect()
    }

    fn link_dots(shapes: &[egui::epaint::Shape]) -> Vec<egui::Pos2> {
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::epaint::Shape::Circle(c) if c.fill == LINK && c.radius == edges::DOT_RADIUS => {
                    Some(c.center)
                }
                _ => None,
            })
            .collect()
    }

    /// Folder A/B/C at two px per local unit, centred on Gamma, from the
    /// next frame.
    fn at_gamma(space: &mut Space, view: &VaultView) {
        let index = index_of(view);
        let gamma = center_of(placed_rect(&space.memo, &index.notes["A/B/C/Gamma.md"]));
        space.camera = Camera::centered_on(&space.frames, "A/B/C", gamma, 2.0);
    }

    /// Where a point of `folder` (local units) is on screen now.
    fn screen_of(space: &Space, folder: &str, local: DVec2) -> egui::Pos2 {
        space.camera.to_screen(
            space.frames.frame(&space.camera.focus),
            space.frames.frame(folder),
            local,
            space.canvas,
        )
    }

    fn center_of(r: layout::Rect) -> DVec2 {
        DVec2::new(r.x + r.w / 2.0, r.y + r.h / 2.0)
    }

    /// Folder A with Alpha at `alpha_x` (or without Alpha) and Beta at 300.
    fn ab_view(alpha_x: Option<f64>) -> VaultView {
        let alpha = alpha_x.map(|x| format!("---\nx: {x}\ny: 0\n---\nAlpha\n"));
        let mut notes = vec![("A/Beta.md", "---\nx: 300\ny: 0\n---\nBeta\n")];
        if let Some(text) = &alpha {
            notes.push(("A/Alpha.md", text.as_str()));
        }
        view_of(&["A"], notes)
    }

    /// `ab_view(Some(0.0))` with Beta's body replaced.
    fn ab_view_with_beta(body: &str) -> VaultView {
        let beta = format!("---\nx: 300\ny: 0\n---\n{body}");
        let view = view_of(
            &["A"],
            vec![("A/Beta.md", beta.as_str()), ("A/Alpha.md", "---\nx: 0\ny: 0\n---\nAlpha\n")],
        );
        // Synthetic scans carry hash 0; this one is a real change.
        let snapshot = view.snapshot.unwrap();
        let mut index = (*snapshot.index).clone();
        index.notes.get_mut("A/Beta.md").unwrap().hash = layout::fnv1a64(beta.as_bytes());
        VaultView {
            status: VaultStatus::Ready,
            snapshot: Some(VaultSnapshot {
                root: snapshot.root,
                index: Arc::new(index),
            }),
        }
    }

    fn note_target(rel: &str) -> NavigationTarget {
        NavigationTarget::new(NavigationKind::Note, rel)
    }

    fn rects(shapes: &[egui::epaint::Shape]) -> Vec<egui::epaint::RectShape> {
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::epaint::Shape::Rect(r) => Some(r.clone()),
                _ => None,
            })
            .collect()
    }

    fn round1(v: f64) -> f64 {
        (v * 10.0).round() / 10.0
    }

    /// Every text shape's string with its screen rect.
    fn text_shapes(shapes: &[egui::epaint::Shape]) -> Vec<(&egui::epaint::TextShape, egui::Rect)> {
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::epaint::Shape::Text(t) => Some((t, t.galley.rect.translate(t.pos.to_vec2()))),
                _ => None,
            })
            .collect()
    }

    /// A host on a fresh copy of the nested fixture, once its first
    /// snapshot is ready.
    fn host_on_copy(label: &str) -> (PathBuf, VaultHost, VaultView) {
        let root = temp_nested_vault(label);
        let host = VaultHost::start_at(root.clone(), egui::Context::default());
        let view = wait_snapshot(&host, |v| {
            v.status == VaultStatus::Ready && v.snapshot.is_some()
        });
        (root, host, view)
    }

    fn has_note(rel: &str) -> impl FnMut(&VaultView) -> bool + '_ {
        move |v| v.snapshot.as_ref().is_some_and(|s| s.index.notes.contains_key(rel))
    }

    /// A screen point in `folder`'s frame on no card or header.
    fn empty_point_in(space: &Space, folder: &str) -> egui::Pos2 {
        let frame = space.frames.screen_rect(&space.camera, folder, canvas()).unwrap();
        for fy in 1..20 {
            for fx in 1..20 {
                let p = frame.lerp_inside(egui::vec2(fx as f32 / 20.0, fy as f32 / 20.0));
                if canvas().contains(p)
                    && matches!(space.pick(p), Hit::Empty { folder: f, .. } if f == folder)
                {
                    return p;
                }
            }
        }
        panic!("no empty point in {folder}'s frame")
    }

    /// Folder A at one px per local unit, centred on `center` (A-local).
    fn at_a(space: &mut Space, view: &VaultView, center: DVec2) {
        space.prepare(view, canvas(), 0.0);
        space.camera = Camera {
            focus: "A".into(),
            center,
            zoom: 1.0,
        };
        space.prepare(view, canvas(), 0.0);
        assert!((space.ppl("A") - 1.0).abs() < 1e-9);
    }

    /// Press at `from`, ten moves to `from + by`, release; no write before
    /// the release.
    fn drag(space: &mut Space, view: &VaultView, from: egui::Pos2, by: egui::Vec2) {
        let press = Gesture::Press {
            pos: from,
            button: PointerButton::Primary,
            time: 0.0,
        };
        space.apply_gesture(view, press, 0.0);
        for step in 1..=10 {
            let t = step as f64 * 0.016;
            let pos = from + by * (step as f32 / 10.0);
            space.apply_gesture(view, Gesture::Move { pos, time: t }, t);
            assert!(space.outbox.is_empty(), "a write during the drag");
        }
        space.apply_gesture(view, Gesture::Release { pos: from + by, time: 0.2 }, 0.2);
    }

    /// Moves the outbox to in-flight under made-up tickets.
    fn send_fake(space: &mut Space) -> Vec<u64> {
        let mut tickets = Vec::new();
        for sent in std::mem::take(&mut space.outbox) {
            let ticket = 1000 + space.in_flight.len() as u64 + tickets.len() as u64;
            space.in_flight.insert(ticket, sent);
            tickets.push(ticket);
        }
        tickets
    }

    fn failed(ticket: u64, kind: WriteFailureKind) -> WriteReport {
        WriteReport {
            ticket,
            outcomes: Vec::new(),
            failure: Some(WriteFailure {
                index: 0,
                kind,
                message: String::new(),
            }),
        }
    }

    fn read(path: &std::path::Path) -> String {
        std::fs::read_to_string(path).unwrap()
    }

    /// Pumps until a report arrives and asserts it succeeded.
    fn pump_ok(space: &mut Space, host: &VaultHost) -> WriteReport {
        let report = pump_until_report(space, host);
        assert_eq!(report.failure, None, "{report:?}");
        report
    }

    /// A root camera at `zoom` on `folder`'s frame: centred across, its
    /// top (the header) 40 px below the canvas top.
    fn root_on(space: &mut Space, view: &VaultView, folder: &str, zoom: f64) {
        space.prepare(view, canvas(), 0.0);
        let ff = space.frames.get(folder).unwrap();
        let b = ff.bounds;
        let (x, top) = ff.frame.to_root((b.x + b.w / 2.0, b.y));
        space.camera = Camera {
            focus: String::new(),
            center: DVec2::new(x, top + (canvas().center().y as f64 - 40.0) / zoom),
            zoom,
        };
        space.prepare(view, canvas(), 0.0);
        assert_eq!(space.camera.focus, "", "the root keeps the focus");
    }

    /// The drawn header band of `folder`.
    fn header_of(space: &Space, folder: &str) -> egui::Rect {
        space
            .items
            .iter()
            .find_map(|d| match &d.item {
                Item::Header { folder: f } if f == folder => Some(d.rect),
                _ => None,
            })
            .unwrap_or_else(|| panic!("{folder}'s header is not drawn"))
    }

    /// Where every card and frame of `folder`'s subtree is on screen now
    /// (drawn or culled), by item.
    fn subtree_rects(space: &Space, view: &VaultView, folder: &str) -> Vec<(Item, egui::Rect)> {
        let prefix = format!("{folder}/");
        let index = index_of(view);
        let f = space.frames.frame(&space.camera.focus);
        let mut out = Vec::new();
        for ff in space.frames.by_rel.values() {
            if ff.rel == folder || ff.rel.starts_with(&prefix) {
                let r = space.frames.screen_rect(&space.camera, &ff.rel, canvas()).unwrap();
                out.push((Item::Frame { folder: ff.rel.clone() }, r));
            }
        }
        for note in index.notes.values() {
            if note.rel.starts_with(&prefix) && !frames::is_folder_note(&note.rel) {
                let local = drawn_rect(&space.interaction.overlay, &space.memo, note);
                let g = space.frames.frame(&note.folder);
                let r = frames::local_rect_on_screen(&space.camera, f, g, local, canvas()).unwrap();
                out.push((Item::Card { rel: note.rel.clone() }, r));
            }
        }
        out
    }

    /// Press on `folder`'s header, move by `by` in ten steps (no write),
    /// and check the subtree moved exactly `by` on screen before release.
    fn drag_header(space: &mut Space, view: &VaultView, folder: &str, by: egui::Vec2) {
        let from = header_of(space, folder).center();
        assert!(canvas().contains(from), "{from:?}");
        let before = subtree_rects(space, view, folder);
        assert!(before.len() >= 2, "{before:?}");
        let press = Gesture::Press {
            pos: from,
            button: PointerButton::Primary,
            time: 0.0,
        };
        space.apply_gesture(view, press, 0.0);
        for step in 1..=10 {
            let t = step as f64 * 0.016;
            let pos = from + by * (step as f32 / 10.0);
            space.apply_gesture(view, Gesture::Move { pos, time: t }, t);
            assert!(space.outbox.is_empty(), "a write during the drag");
        }
        space.prepare(view, canvas(), 0.17);
        let during = subtree_rects(space, view, folder);
        assert_eq!(during.len(), before.len(), "{during:?}");
        for ((item, was), (now_item, now)) in before.iter().zip(&during) {
            assert_eq!(item, now_item);
            assert_near(now.min, was.min + by, 1e-3);
            assert_near(now.max, was.max + by, 1e-3);
        }
        space.apply_gesture(view, Gesture::Release { pos: from + by, time: 0.2 }, 0.2);
        assert_eq!(space.outbox.len(), 1, "one write on release");
    }

    #[test]
    fn moving_a_folder_region_writes_folder_md_end_to_end() {
        let (root, host, view) = host_on_copy("space-move-folder");
        let mut space = Space::default();
        root_on(&mut space, &view, "A", 0.1);
        let old = space.frames.frame("A");
        assert!(!root.join("A/A.md").exists());
        drag_header(&mut space, &view, "A", egui::vec2(200.0, 100.0));
        let report = pump_ok(&mut space, &host);
        assert_eq!(report.outcomes[0].files.len(), 1);
        let text = read(&root.join("A/A.md"));
        let layout = frontmatter::read_layout(&frontmatter::split(&text));
        let (x, y) = (round1(old.x + 2000.0), round1(old.y + 1000.0));
        assert_eq!(
            (layout.world_x, layout.world_y, layout.world_scale),
            (Some(x), Some(y), Some(1.0)),
            "{text}"
        );
        assert!(layout.created.is_some(), "{text}");
        assert_eq!(space.selection(), Some(&Selection::Folder("A".into())));
        // The rebuilt frame sits at the written point; the overlay is gone.
        let view = wait_snapshot(&host, |v| {
            v.snapshot
                .as_ref()
                .is_some_and(|s| s.index.folders["A"].world_xy == Some((x, y)))
        });
        space.prepare(&view, canvas(), 1.0);
        assert!(space.interaction.folder_overlay.is_empty());
        let a = space.frames.frame("A");
        assert_eq!((a.x, a.y, a.scale), (x, y, 1.0));

        // Topic.md has world-x/world-y only: those change, world-scale is
        // added, and every other byte stays.
        let fixture_topic = read(&fixture_root().join("Topic/Topic.md"));
        root_on(&mut space, &view, "Topic", 0.1);
        drag_header(&mut space, &view, "Topic", egui::vec2(200.0, 100.0));
        pump_ok(&mut space, &host);
        let expected = fixture_topic
            .replace("world-x: 12000", "world-x: 14000")
            .replace("world-y: -6000\n", "world-y: -5000\nworld-scale: 1\n");
        assert_ne!(expected, fixture_topic);
        assert_eq!(read(&root.join("Topic/Topic.md")), expected);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn dragging_the_focus_folder_moves_it_and_not_the_rest() {
        let view = nested_view();
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        // A/B over-fills the canvas, its header 40 px below the top.
        let b = space.frames.get("A/B").unwrap().bounds;
        let zoom = 1.2 * (canvas().width() as f64 / b.w).max(canvas().height() as f64 / b.h);
        space.camera = Camera {
            focus: "A/B".into(),
            center: DVec2::new(b.x + b.w / 2.0, b.y + 260.0 / zoom),
            zoom,
        };
        space.prepare(&view, canvas(), 0.0);
        assert_eq!(space.camera.focus, "A/B");
        let header = header_of(&space, "A/B").center();
        let before = space.frames.screen_rect(&space.camera, "A/B", canvas()).unwrap();
        let parent = space.frames.screen_rect(&space.camera, "A", canvas()).unwrap();
        let press = Gesture::Press {
            pos: header,
            button: PointerButton::Primary,
            time: 0.0,
        };
        space.apply_gesture(&view, press, 0.0);
        let by = egui::vec2(50.0, 30.0);
        space.apply_gesture(&view, Gesture::Move { pos: header + by, time: 0.1 }, 0.1);
        space.prepare(&view, canvas(), 0.1);
        // The focus went up to A without a visual change; A/B moved, A did not.
        assert_eq!(space.camera.focus, "A");
        let now = space.frames.screen_rect(&space.camera, "A/B", canvas()).unwrap();
        assert_near(now.min, before.min + by, 1e-3);
        let parent_now = space.frames.screen_rect(&space.camera, "A", canvas()).unwrap();
        assert_near(parent_now.min, parent.min, 1e-3);
        // Esc snaps it back with no write.
        space.cancel();
        space.prepare(&view, canvas(), 0.2);
        assert!(space.outbox.is_empty() && space.interaction.folder_overlay.is_empty());
        let back = space.frames.screen_rect(&space.camera, "A/B", canvas()).unwrap();
        assert_near(back.min, before.min, 1e-3);
    }

    #[test]
    fn subfolders_draw_inside_their_parent_at_their_slot() {
        let view = nested_view();
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        space.camera = Camera::fit_folder(&space.frames, "A", canvas(), 0.9);
        space.prepare(&view, canvas(), 0.0);
        let a = space.frames.screen_rect(&space.camera, "A", canvas()).unwrap();
        let ab = space.frames.screen_rect(&space.camera, "A/B", canvas()).unwrap();
        assert!(a.contains_rect(ab), "{ab:?} not inside {a:?}");
        assert!(space.items.iter().any(|d| d.item == Item::Frame { folder: "A/B".into() }));
        // B.md's world-scale 0.5: half A's px per local.
        assert!((space.ppl("A/B") - 0.5 * space.ppl("A")).abs() < 1e-12);
        // In A-local units the slot clears Alpha and Beta.
        let index = index_of(&view);
        let slot = space.frames.rect_in_parent("A/B").unwrap();
        let overlaps = |p: layout::Rect, q: layout::Rect| {
            p.x < q.x + q.w && q.x < p.x + p.w && p.y < q.y + q.h && q.y < p.y + p.h
        };
        for rel in ["A/Alpha.md", "A/Beta.md"] {
            let card = placed_rect(&space.memo, &index.notes[rel]);
            assert!(!overlaps(slot, card), "{rel} {card:?} overlaps A/B {slot:?}");
        }
        // Moving Beta 300 local units leaves A/B where it was.
        let origin = space.frames.origin_in_parent("A/B").unwrap();
        let beta = index.notes["A/Beta.md"].placed;
        space.interaction.overlay.insert(
            "A/Beta.md".into(),
            layout::Rect {
                x: beta.x + 300.0,
                ..beta
            },
        );
        space.prepare(&view, canvas(), 0.1);
        assert_eq!(space.frames.origin_in_parent("A/B"), Some(origin));
        let moved = space.card_screen_rect("A/Beta.md").unwrap();
        assert!(a.contains_rect(ab) && moved.is_positive());
    }

    #[test]
    fn zooming_into_a_subfolder_switches_focus_with_no_visual_change() {
        let view = nested_view();
        let index = index_of(&view);
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        space.camera = Camera::fit_folder(&space.frames, "", canvas(), 0.9);
        space.prepare(&view, canvas(), 0.0);
        let target = |space: &Space| {
            let ff = space.frames.get("A/B/C").unwrap();
            let b = ff.bounds;
            screen_of(space, "A/B/C", DVec2::new(b.x + b.w / 2.0, b.y + b.h / 2.0))
        };
        let cards = |items: &[Drawn]| -> Vec<(String, egui::Rect)> {
            items
                .iter()
                .filter_map(|d| match &d.item {
                    Item::Card { rel } => Some((rel.clone(), d.rect)),
                    _ => None,
                })
                .collect()
        };
        // A/B/C's centre to the canvas centre, then zoom in on it.
        let d = canvas().center() - target(&space);
        space.apply_view_input(ViewInput::PanBy(d));
        space.prepare(&view, canvas(), 0.0);
        assert_near(target(&space), canvas().center(), 1e-2);
        let mut switches = Vec::new();
        for _ in 0..400 {
            let pos = target(&space);
            space.apply_view_input(ViewInput::WheelAt { pos, scroll_y: 60.0 });
            // What the frame shows before the focus can move...
            let (overlay, memo) = (&space.interaction.overlay, &space.memo);
            let rect_of = |n: &NoteMeta| drawn_rect(overlay, memo, n);
            let before = pick::visible(&index, &space.frames, &space.camera, canvas(), &rect_of, None);
            let focus = space.camera.focus.clone();
            space.prepare(&view, canvas(), 0.0);
            if space.camera.focus != focus {
                // ...and after: the same cards at the same place.
                let (was, now) = (cards(&before), cards(&space.items));
                assert_eq!(was.len(), now.len(), "{focus} -> {}", space.camera.focus);
                for ((rel, r), (rel2, r2)) in was.iter().zip(&now) {
                    assert_eq!(rel, rel2);
                    assert_near(r2.min, r.min, 1e-3);
                    assert_near(r2.max, r.max, 1e-3);
                }
                switches.push(space.camera.focus.clone());
            }
            if space.camera.focus == "A/B/C" {
                break;
            }
        }
        assert_eq!(space.camera.focus, "A/B/C", "{switches:?}");
        assert!(switches.iter().any(|f| f == "A"), "{switches:?}");
        // Wheel ±1% around the switch zoom: the focus changes at most once.
        let step = (1.01f64).ln() / WHEEL_ZOOM_RATE;
        let mut changes = 0;
        for i in 0..50 {
            let focus = space.camera.focus.clone();
            let scroll_y = if i % 2 == 0 { -step } else { step } as f32;
            let pos = target(&space);
            space.apply_view_input(ViewInput::WheelAt { pos, scroll_y });
            space.prepare(&view, canvas(), 0.0);
            if space.camera.focus != focus {
                changes += 1;
            }
        }
        assert!(changes <= 1, "{changes} focus changes");
    }

    #[test]
    fn empty_folder_shows_the_hint_and_double_click_creates_there() {
        let (root, host, view) = host_on_copy("space-empty-folder");
        let mut space = Space::default();
        assert!(space.navigate_now(&view, NavigationTarget::new(NavigationKind::Folder, "Empty")));
        let shapes = paint(&mut space, &view, canvas(), 0.0);
        let (hint, rect) = text_shapes(&shapes)
            .into_iter()
            .find(|(t, _)| t.galley.text() == folders::COPY_EMPTY_FOLDER)
            .expect("the empty-folder hint");
        assert_eq!(hint.galley.job.sections[0].format.color, crate::FAINT);
        let ppl = space.ppl("Empty") as f32;
        let q = cards::quantize_pt(cards::BODY_PT * ppl).unwrap();
        assert_eq!(hint.galley.job.sections[0].format.font_id.size, q);
        let frame = space.frames.screen_rect(&space.camera, "Empty", canvas()).unwrap();
        let content = folders::content_rect(frame, ppl);
        assert_near(rect.center(), content.center(), 1.0);
        // A folder with something in it shows no hint.
        assert!(!text_shapes(&shapes).iter().any(|(t, r)| {
            t.galley.text() == folders::COPY_EMPTY_FOLDER && !frame.contains_rect(*r)
        }));

        let pos = rect.center();
        assert!(matches!(space.pick(pos), Hit::Empty { ref folder, .. } if folder == "Empty"));
        space.apply_gesture(&view, Gesture::DoubleClick { pos }, 0.5);
        pump_ok(&mut space, &host);
        assert!(root.join("Empty/Untitled.md").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn header_double_click_fits_the_folder() {
        let view = nested_view();
        let mut space = Space::default();
        assert!(space.navigate_now(&view, NavigationTarget::new(NavigationKind::Folder, "A")));
        space.prepare(&view, canvas(), 0.0);
        let header = header_of(&space, "A/B");
        assert!(canvas().contains(header.center()));
        assert_eq!(space.pick(header.center()), Hit::FolderHeader { folder: "A/B".into() });
        space.apply_gesture(&view, Gesture::DoubleClick { pos: header.center() }, 1.0);
        let fly = space.fly.clone().expect("a fly");
        assert_eq!(fly.to, Camera::fit_folder(&space.frames, "A/B", canvas(), 0.9));
        assert_eq!(fly.start, 1.0);
        space.prepare(&view, canvas(), 1.0 + camera::FLY_SECONDS);
        assert!(space.fly.is_none());
        let r = space.frames.screen_rect(&space.camera, "A/B", canvas()).unwrap();
        assert_near(r.center(), canvas().center(), 1e-2);
        // Esc never moves the camera.
        let before = space.camera.clone();
        space.cancel();
        space.prepare(&view, canvas(), 2.0);
        assert_eq!(space.camera, before);
    }

    #[test]
    fn undo_move_folder_restores_or_trashes_folder_md_end_to_end() {
        let (root, host, view) = host_on_copy("space-undo-folder");
        let mut space = Space::default();
        root_on(&mut space, &view, "A", 0.1);
        let hashed = space.frames.frame("A");
        drag_header(&mut space, &view, "A", egui::vec2(200.0, 100.0));
        pump_ok(&mut space, &host);
        let a_md = root.join("A/A.md");
        let created = read(&a_md);
        assert_eq!(space.undo.undo_len(), 1);

        space.undo();
        pump_ok(&mut space, &host);
        assert!(!a_md.exists(), "undo of a created Folder.md trashes it");
        let trash: Vec<_> = std::fs::read_dir(root.join(".tapestry/trash")).unwrap().collect();
        assert_eq!(trash.len(), 1);
        assert_eq!(space.notice_text(), Some("Undid move folder."));
        assert!(space.interaction.folder_overlay.is_empty());
        let view = wait_snapshot(&host, |v| {
            v.snapshot.as_ref().is_some_and(|s| s.index.folders["A"].world_xy.is_none())
        });
        space.prepare(&view, canvas(), 1.0);
        assert_eq!(space.frames.frame("A"), hashed, "A is back in its hashed region");

        space.redo();
        pump_ok(&mut space, &host);
        assert_eq!(read(&a_md), created, "redo recreates the same bytes");
        assert_eq!(space.notice_text(), Some("Redid move folder."));

        // Topic.md existed: undo puts its exact bytes back.
        let view = wait_snapshot(&host, |v| {
            v.snapshot.as_ref().is_some_and(|s| s.index.folders["A"].world_xy.is_some())
        });
        let topic = root.join("Topic/Topic.md");
        let fixture_topic = read(&topic);
        root_on(&mut space, &view, "Topic", 0.1);
        drag_header(&mut space, &view, "Topic", egui::vec2(-150.0, 80.0));
        pump_ok(&mut space, &host);
        assert_ne!(read(&topic), fixture_topic);
        space.undo();
        pump_ok(&mut space, &host);
        assert_eq!(read(&topic), fixture_topic);
        assert_eq!(space.notice_text(), Some("Undid move folder."));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The painted breadcrumb segment `label` in the title slot.
    fn crumb_at(shapes: &[egui::epaint::Shape], slot: egui::Rect, label: &str) -> egui::Rect {
        text_shapes(shapes)
            .into_iter()
            .find(|(t, r)| t.galley.text() == label && slot.expand(2.0).contains_rect(*r))
            .map(|(_, r)| r)
            .unwrap_or_else(|| panic!("no breadcrumb segment {label:?}"))
    }

    fn click_at(pos: egui::Pos2, pressed: bool) -> Vec<egui::Event> {
        pointer(pos, Some(pressed))
    }

    #[test]
    fn breadcrumb_click_flies_to_that_folder() {
        let view = nested_view();
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        at_gamma(&mut space, &view);
        space.prepare(&view, canvas(), 0.0);
        assert_eq!(space.camera.focus, "A/B/C");
        let (_, slot) = workspace_overlay_rects(canvas(), false, true);
        let slot = slot.unwrap();
        let mut h = Headless::new();
        h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        let shapes = h.frame(&mut space, &view, canvas(), 0.02, Vec::new());
        for label in ["nested-vault", "A", "B", "C"] {
            crumb_at(&shapes, slot, label);
        }
        let a = crumb_at(&shapes, slot, "A").center();
        h.frame(&mut space, &view, canvas(), 0.04, click_at(a, true));
        h.frame(&mut space, &view, canvas(), 0.06, click_at(a, false));
        let fly = space.fly.clone().expect("a fly to A");
        assert_eq!(fly.to, Camera::fit_folder(&space.frames, "A", canvas(), 0.9));
        assert!(space.outbox.is_empty() && space.selection().is_none(), "the canvas saw no click");

        // The vault segment fits the root bounds.
        let shapes = h.frame(&mut space, &view, canvas(), 0.08, Vec::new());
        let vault = crumb_at(&shapes, slot, "nested-vault").center();
        h.frame(&mut space, &view, canvas(), 0.10, click_at(vault, true));
        h.frame(&mut space, &view, canvas(), 0.12, click_at(vault, false));
        let fly = space.fly.clone().expect("a fly to the root");
        assert_eq!(fly.to, Camera::fit_folder(&space.frames, "", canvas(), 0.9));
    }

    #[test]
    fn breadcrumb_sits_in_the_title_slot_below_the_error_line() {
        let ready = nested_view();
        let partial = VaultView {
            status: VaultStatus::Error("a partial scan".into()),
            snapshot: ready.snapshot.clone(),
        };
        let place = egui::Rect::from_min_size(egui::pos2(0.0, 40.0), egui::vec2(800.0, 600.0));
        let first = |view: &VaultView| {
            let mut space = Space::default();
            let mut h = Headless::new();
            h.frame(&mut space, view, place, 0.0, Vec::new());
            let shapes = h.frame(&mut space, view, place, 0.02, Vec::new());
            text_shapes(&shapes)
                .into_iter()
                .find(|(t, _)| t.galley.text() == "nested-vault")
                .map(|(_, r)| r)
                .expect("the breadcrumb names the vault")
        };
        let (error, _) = workspace_overlay_rects(place, true, true);
        let below = first(&partial);
        assert!(below.min.y >= error.unwrap().max.y, "{below:?} overlaps {error:?}");
        let alone = first(&ready);
        assert_near(alone.min, place.left_top() + egui::vec2(16.0, 16.0), 1.0);
        // No snapshot, no breadcrumb.
        let loading = VaultView {
            status: VaultStatus::Loading,
            snapshot: None,
        };
        let mut space = Space::default();
        let mut h = Headless::new();
        h.frame(&mut space, &loading, place, 0.0, Vec::new());
        let shapes = h.frame(&mut space, &loading, place, 0.02, Vec::new());
        assert!(!text_shapes(&shapes).iter().any(|(t, _)| t.galley.text() == "nested-vault"));
    }

    #[test]
    fn link_drag_across_folders_writes_a_described_block_link_end_to_end() {
        let (root, host, view) = host_on_copy("space-link-drag");
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        let mut h = Headless::new();
        let mut t = 1.0;
        let mut frame = |space: &mut Space, view: &VaultView, events: Vec<egui::Event>| {
            t += 0.05;
            h.frame(space, view, canvas(), t, events)
        };
        // Paint once so the rows exist; hovering line 0 shows its port.
        frame(&mut space, &view, Vec::new());
        let line0 = space.line_row_center("A/Alpha.md", 0);
        frame(&mut space, &view, pointer(line0.expect("Alpha's line 0 row"), None));
        let port = space.port_pos("A/Alpha.md", 0).expect("a port on Alpha's line 0");
        let alpha = space.card_screen_rect("A/Alpha.md").unwrap();
        assert_eq!(port.x, alpha.max.x);
        let shapes = frame(&mut space, &view, pointer(port, None));
        assert!(
            shapes.iter().any(|s| matches!(s, egui::epaint::Shape::Circle(c)
                if c.center == port && c.radius == cards::PORT_RADIUS && c.fill == crate::SHEET)),
            "the hollow port is painted"
        );
        assert_eq!(
            space.pick(port),
            Hit::Card {
                rel: "A/Alpha.md".into(),
                part: CardPart::Port { line: 0 }
            }
        );

        // Press on the port and drag; then the camera goes down to Gamma,
        // two folders deeper, while the button is held.
        frame(&mut space, &view, pointer(port, Some(true)));
        assert!(space.interaction.link_drag().is_some());
        let shapes = frame(&mut space, &view, pointer(port + egui::vec2(60.0, 40.0), None));
        assert!(!beziers(&shapes).is_empty(), "the live curve follows the pointer");
        at_gamma(&mut space, &view);
        frame(&mut space, &view, pointer(egui::pos2(20.0, 20.0), None));
        assert!(space.interaction.link_drag().is_some(), "still dragging");
        let drop = space.line_row_center("A/B/C/Gamma.md", 0).expect("Gamma's line 0 row");
        frame(&mut space, &view, pointer(drop, None));
        let (_, _, _, over) = space.interaction.link_drag().unwrap();
        assert_eq!(
            over,
            Some(&interact::LinkTarget {
                rel: "A/B/C/Gamma.md".into(),
                line: Some(0)
            })
        );
        frame(&mut space, &view, pointer(drop, Some(false)));
        assert!(space.interaction.link_drag().is_none());
        assert!(space.interaction.describe.is_some(), "the description field opens");
        assert!(space.outbox.is_empty(), "nothing is written before the description");

        // Describe it: the field has the keyboard from its second frame.
        frame(&mut space, &view, Vec::new());
        frame(&mut space, &view, vec![egui::Event::Text("goes deeper".into())]);
        frame(&mut space, &view, vec![key(egui::Key::Enter)]);
        assert!(space.interaction.describe.is_none());
        assert_eq!(space.outbox.len(), 1, "one AddLink");
        let gamma_before = read(&root.join("A/B/C/Gamma.md"));
        pump_ok(&mut space, &host);
        let alpha_text = read(&root.join("A/Alpha.md"));
        assert_eq!(
            alpha_text.lines().next(),
            Some("Alpha opens the A folder. [[Gamma#^g1|goes deeper]]"),
            "{alpha_text}"
        );
        assert_eq!(read(&root.join("A/B/C/Gamma.md")), gamma_before, "the existing ^g1 is reused");
        let view = wait_snapshot(&host, |v| {
            v.snapshot.as_ref().is_some_and(|s| {
                s.index.links.iter().any(|l| {
                    l.source == "A/Alpha.md"
                        && l.source_line == 0
                        && l.target.target() == Some("A/B/C/Gamma.md")
                        && l.description.as_deref() == Some("goes deeper")
                })
            })
        });

        // Back at Alpha: the curve leaves Alpha's right edge at line 0's
        // row, with a LINK dot there and the label at the midpoint.
        space.camera = Camera {
            focus: "A".into(),
            center: DVec2::new(415.0, 75.0),
            zoom: 1.0,
        };
        frame(&mut space, &view, Vec::new());
        let shapes = frame(&mut space, &view, Vec::new());
        let row = space.port_pos("A/Alpha.md", 0).unwrap();
        let curve = beziers(&shapes)
            .into_iter()
            .find(|c| (c.points[0] - row).length() <= 0.5)
            .expect("a curve from Alpha's line 0");
        assert_eq!(curve.points[0].x, space.card_screen_rect("A/Alpha.md").unwrap().max.x);
        assert!(link_dots(&shapes).iter().any(|d| (*d - row).length() <= 0.5), "a LINK dot");
        let mid = curve.sample(0.5);
        let (_, label) = text_shapes(&shapes)
            .into_iter()
            .find(|(t, _)| t.galley.text() == "goes deeper")
            .expect("the label is painted");
        assert!((label.center() - mid).length() < 1.0, "{label:?} vs {mid:?}");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Headless frames at a running time.
    struct Frames2 {
        h: Headless,
        t: f64,
    }

    impl Frames2 {
        fn new() -> Self {
            Frames2 {
                h: Headless::new(),
                t: 1.0,
            }
        }

        fn run(
            &mut self,
            space: &mut Space,
            view: &VaultView,
            events: Vec<egui::Event>,
        ) -> Vec<egui::epaint::Shape> {
            self.t += 0.05;
            self.h.frame(space, view, canvas(), self.t, events)
        }
    }

    /// The link written in `source` on file line `line` in this snapshot.
    fn link_on(view: &VaultView, source: &str, line: usize) -> tapestry_vault::index::LinkRec {
        index_of(view)
            .links
            .iter()
            .find(|l| l.source == source && l.source_line == line)
            .unwrap_or_else(|| panic!("no link on {source} line {line}"))
            .clone()
    }

    fn select_link(space: &mut Space, view: &VaultView, source: &str, line: usize) {
        let link = link_on(view, source, line);
        space.selection = Some(Selection::Edge {
            source: source.into(),
            span: link.span,
        });
    }

    /// The selected edge's description field: Enter opens it prefilled;
    /// `text` replaces it and Enter saves; the report is pumped.
    fn describe_selected(
        space: &mut Space,
        f: &mut Frames2,
        view: &VaultView,
        host: &VaultHost,
        text: &str,
    ) {
        f.run(space, view, vec![key(egui::Key::Enter)]);
        assert!(
            matches!(&space.interaction.describe, Some(interact::Describe::Edit { .. })),
            "Enter opens the field: {:?}",
            space.interaction.describe
        );
        f.run(space, view, Vec::new());
        f.run(space, view, Vec::new());
        // The prefilled text is all selected: typing replaces it.
        f.run(space, view, vec![egui::Event::Text(text.into())]);
        f.run(space, view, vec![key(egui::Key::Enter)]);
        assert!(space.interaction.describe.is_none());
        assert_eq!(space.outbox.len(), 1);
        pump_ok(space, host);
    }

    /// Drags from line `line` of Alpha to file line `target_line` of
    /// Gamma (flying there mid-drag), describes it and pumps the report.
    fn connect_alpha_to_gamma(
        space: &mut Space,
        f: &mut Frames2,
        view: &VaultView,
        host: &VaultHost,
        line: usize,
        target_line: usize,
        description: &str,
    ) {
        space.camera = Camera {
            focus: "A".into(),
            center: DVec2::new(415.0, 75.0),
            zoom: 1.0,
        };
        f.run(space, view, Vec::new());
        let port = space.port_pos("A/Alpha.md", line).expect("Alpha's port");
        f.run(space, view, pointer(port, None));
        f.run(space, view, pointer(port, Some(true)));
        f.run(space, view, pointer(port + egui::vec2(50.0, 30.0), None));
        at_gamma(space, view);
        f.run(space, view, pointer(egui::pos2(30.0, 30.0), None));
        let drop = space.line_row_center("A/B/C/Gamma.md", target_line).expect("Gamma's row");
        f.run(space, view, pointer(drop, None));
        f.run(space, view, pointer(drop, Some(false)));
        assert!(space.interaction.describe.is_some());
        f.run(space, view, Vec::new());
        f.run(space, view, vec![egui::Event::Text(description.into())]);
        f.run(space, view, vec![key(egui::Key::Enter)]);
        assert_eq!(space.outbox.len(), 1);
        pump_ok(space, host);
    }

    fn snapshot_where(host: &VaultHost, rel: &'static str, want: impl Fn(&str) -> bool) -> VaultView {
        wait_snapshot(host, |v| {
            v.snapshot
                .as_ref()
                .is_some_and(|s| s.index.notes.get(rel).is_some_and(|n| want(&n.text)))
        })
    }

    #[test]
    fn enter_on_a_selected_edge_edits_its_description_end_to_end() {
        let (root, host, view) = host_on_copy("space-edge-describe");
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        let mut f = Frames2::new();
        f.run(&mut space, &view, Vec::new());
        select_link(&mut space, &view, "A/Alpha.md", 5);
        f.run(&mut space, &view, vec![key(egui::Key::Enter)]);
        let Some(interact::Describe::Edit { field, .. }) = &space.interaction.describe else {
            panic!("{:?}", space.interaction.describe);
        };
        assert_eq!(field.mode, describe::DescribeMode::Edit);
        assert_eq!(field.text, "the deep note", "prefilled");
        assert!(space.editor.is_none(), "Enter on an edge does not open a card");
        f.run(&mut space, &view, Vec::new());
        f.run(&mut space, &view, Vec::new());
        f.run(&mut space, &view, vec![egui::Event::Text("a deeper note".into())]);
        f.run(&mut space, &view, vec![key(egui::Key::Enter)]);
        assert_eq!(space.outbox.len(), 1);
        pump_ok(&mut space, &host);
        let alpha = read(&root.join("A/Alpha.md"));
        assert_eq!(
            alpha.lines().nth(5),
            Some("Alpha links down to [[Gamma#^g1|a deeper note]]."),
            "{alpha}"
        );
        let view = snapshot_where(&host, "A/Alpha.md", |t| t.contains("a deeper note"));
        f.run(&mut space, &view, Vec::new());
        let edge = space
            .edges
            .iter()
            .find(|e| e.source == "A/Alpha.md")
            .expect("the edge is still drawn");
        assert_eq!(edge.label.as_ref().map(|l| l.1.as_str()), Some("a deeper note"));
        // It stays selected under its new span.
        assert_eq!(
            space.selection(),
            Some(&Selection::Edge {
                source: "A/Alpha.md".into(),
                span: link_on(&view, "A/Alpha.md", 5).span
            })
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_removes_the_connection_and_keeps_the_text_end_to_end() {
        let (root, host, view) = host_on_copy("space-edge-remove");
        let original = read(&root.join("A/Alpha.md"));
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        let mut f = Frames2::new();
        f.run(&mut space, &view, Vec::new());
        select_link(&mut space, &view, "A/Alpha.md", 5);
        f.run(&mut space, &view, vec![key(egui::Key::Delete)]);
        assert_eq!(space.outbox.len(), 1, "one RemoveLink");
        pump_ok(&mut space, &host);
        let alpha = read(&root.join("A/Alpha.md"));
        assert_eq!(alpha.lines().nth(5), Some("Alpha links down to the deep note."), "{alpha}");
        let notice = space.notice.as_ref().expect("a notice");
        assert_eq!(notice.text, "Connection removed.");
        assert_eq!(notice.action, Some(NoticeAction::Undo));
        let view = snapshot_where(&host, "A/Alpha.md", |t| !t.contains("[["));
        f.run(&mut space, &view, Vec::new());
        let shapes = f.run(&mut space, &view, Vec::new());
        assert!(space.edges.iter().all(|e| e.source != "A/Alpha.md"), "the edge is gone");
        assert_eq!(space.selection(), None);
        // The notice's Undo puts the exact line back.
        let (_, undo) = text_shapes(&shapes)
            .into_iter()
            .find(|(t, _)| t.galley.text() == "Undo")
            .expect("the Undo button");
        let click = |pos: egui::Pos2| {
            let mut events = pointer(pos, Some(true));
            events.extend(pointer(pos, Some(false)));
            events
        };
        f.run(&mut space, &view, click(undo.center()));
        assert_eq!(space.outbox.len(), 1, "the undo is queued");
        pump_ok(&mut space, &host);
        assert_eq!(read(&root.join("A/Alpha.md")), original);
        assert_eq!(space.notice_text(), Some("Undid remove connection."));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn undo_and_redo_connect_describe_and_remove_end_to_end() {
        let (root, host, view) = host_on_copy("space-edge-undo");
        let (alpha_path, gamma_path) = (root.join("A/Alpha.md"), root.join("A/B/C/Gamma.md"));
        let (alpha0, gamma0) = (read(&alpha_path), read(&gamma_path));
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        let mut f = Frames2::new();

        // Connect to Gamma's second paragraph: a new ^id goes into Gamma.
        connect_alpha_to_gamma(&mut space, &mut f, &view, &host, 0, 2, "goes deeper");
        let gamma1 = read(&gamma_path);
        assert_ne!(gamma1, gamma0, "an anchor was inserted");
        assert!(gamma1.lines().nth(2).unwrap().starts_with("Another Gamma paragraph. ^"), "{gamma1}");
        let view = snapshot_where(&host, "A/Alpha.md", |t| t.contains("goes deeper"));

        // Describe it again.
        f.run(&mut space, &view, Vec::new());
        select_link(&mut space, &view, "A/Alpha.md", 0);
        describe_selected(&mut space, &mut f, &view, &host, "goes further");
        let view = snapshot_where(&host, "A/Alpha.md", |t| t.contains("goes further"));

        // Remove it.
        f.run(&mut space, &view, Vec::new());
        select_link(&mut space, &view, "A/Alpha.md", 0);
        f.run(&mut space, &view, vec![key(egui::Key::Backspace)]);
        pump_ok(&mut space, &host);
        let (alpha3, gamma3) = (read(&alpha_path), read(&gamma_path));
        assert_eq!(alpha3.lines().next(), Some("Alpha opens the A folder. goes further"), "{alpha3}");

        for copy in ["Undid remove connection.", "Undid edit description.", "Undid connect."] {
            space.undo();
            pump_ok(&mut space, &host);
            assert_eq!(space.notice_text(), Some(copy));
        }
        assert_eq!(read(&alpha_path), alpha0, "Alpha's exact bytes");
        assert_eq!(read(&gamma_path), gamma0, "Gamma's exact bytes, without the new ^id");
        for copy in ["Redid connect.", "Redid edit description.", "Redid remove connection."] {
            space.redo();
            pump_ok(&mut space, &host);
            assert_eq!(space.notice_text(), Some(copy));
        }
        assert_eq!((read(&alpha_path), read(&gamma_path)), (alpha3, gamma3));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn link_refused_and_conflict_show_their_copy() {
        let view = nested_view();
        let index = index_of(&view);
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        let mut f = Frames2::new();
        f.run(&mut space, &view, Vec::new());
        let curves = |shapes: &[egui::epaint::Shape]| beziers(shapes).len();
        let idle = curves(&f.run(&mut space, &view, Vec::new()));

        // A refused Connect: its copy, and its pending curve goes.
        let connect = WriteRequest {
            kind: WriteKind::Edit(Op::Connect),
            cmds: vec![VaultCmd::AddLink {
                source_rel: "A/Alpha.md".into(),
                line: 0,
                target_rel: "A/Beta.md".into(),
                target_line: Some(4),
                description: "beside".into(),
                link_path: index.link_path("A/Beta.md"),
                base_hash: Some(index.notes["A/Alpha.md"].hash),
            }],
        };
        space.in_flight.insert(7, Sent::new(connect));
        let shapes = f.run(&mut space, &view, Vec::new());
        assert_eq!(curves(&shapes), idle + 1, "the pending curve");
        let half = egui::epaint::ColorMode::Solid(LINK.gamma_multiply(edges::IN_FLIGHT_ALPHA));
        assert!(shapes.iter().any(|s| {
            matches!(s, egui::epaint::Shape::CubicBezier(c) if c.stroke.color == half)
        }));
        space.on_report(&failed(7, WriteFailureKind::LinkRefused));
        assert_eq!(
            space.notice_text(),
            Some("Couldn’t link there. Drop on another note’s paragraph, list item, quote, or table.")
        );
        assert_eq!(curves(&f.run(&mut space, &view, Vec::new())), idle, "the pending curve is gone");

        // A conflicting description edit: its copy; the edge is as it was.
        select_link(&mut space, &view, "A/Alpha.md", 5);
        let before = space.edges.iter().find(|e| e.source == "A/Alpha.md").cloned().unwrap();
        let link = link_on(&view, "A/Alpha.md", 5);
        let edit = WriteRequest {
            kind: WriteKind::Edit(Op::EditDescription),
            cmds: vec![VaultCmd::SetLinkDescription {
                rel: "A/Alpha.md".into(),
                span: link.span.clone(),
                description: "changed".into(),
                base_hash: 1,
            }],
        };
        space.in_flight.insert(8, Sent::new(edit));
        space.on_report(&failed(8, WriteFailureKind::Conflict));
        assert_eq!(
            space.notice_text(),
            Some("This note changed outside Tapestry. It has been reloaded; try again.")
        );
        f.run(&mut space, &view, Vec::new());
        let after = space.edges.iter().find(|e| e.source == "A/Alpha.md").cloned().unwrap();
        assert_eq!((after.points, &after.label, after.alpha), (before.points, &before.label, before.alpha));
        assert_eq!(after.label.unwrap().1, "the deep note");
        assert_eq!(space.undo.undo_len(), 0, "nothing was written");
    }

    #[test]
    fn escape_cancels_a_live_link_drag() {
        let view = nested_view();
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        let mut f = Frames2::new();
        f.run(&mut space, &view, Vec::new());
        let port = space.port_pos("A/Alpha.md", 0).unwrap();
        let beta = space.line_row_center("A/Beta.md", 4).expect("Beta's body row");
        let press = Gesture::Press {
            pos: port,
            button: PointerButton::Primary,
            time: 0.0,
        };
        space.apply_gesture(&view, press, 0.0);
        space.apply_gesture(&view, Gesture::Move { pos: beta, time: 0.1 }, 0.1);
        assert!(space.interaction.link_drag().unwrap().3.is_some(), "over Beta");
        space.cancel();
        assert!(space.interaction.link_drag().is_none());
        space.apply_gesture(&view, Gesture::Release { pos: beta, time: 0.2 }, 0.2);
        assert!(space.interaction.describe.is_none(), "no field");
        assert!(space.outbox.is_empty(), "no write");

        // Esc in an open description field closes it, writing nothing.
        space.apply_gesture(&view, press, 1.0);
        space.apply_gesture(&view, Gesture::Move { pos: beta, time: 1.1 }, 1.1);
        space.apply_gesture(&view, Gesture::Release { pos: beta, time: 1.2 }, 1.2);
        assert!(space.interaction.describe.is_some());
        f.run(&mut space, &view, vec![key(egui::Key::Escape)]);
        assert!(space.interaction.describe.is_none());
        assert!(space.outbox.is_empty());
    }

    #[test]
    fn undo_and_redo_create_move_and_resize_end_to_end() {
        let (root, host, view) = host_on_copy("space-undo");
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));

        // Create, well clear of Alpha and Beta.
        let request = interact::create_note_request(&index_of(&view), "A", DVec2::new(400.0, 700.0));
        space.outbox.push(Sent::new(request));
        pump_ok(&mut space, &host);
        let rel = root.join("A/Untitled.md");
        let created = read(&rel);
        assert_eq!(space.undo.undo_len(), 1);
        space.undo();
        pump_ok(&mut space, &host);
        assert!(!rel.exists(), "undo of create removes the note");
        let trash: Vec<_> = std::fs::read_dir(root.join(".tapestry/trash"))
            .unwrap()
            .collect();
        assert_eq!(trash.len(), 1, "it sits in the vault trash");
        assert_eq!(space.notice_text(), Some("Undid create note."));
        space.redo();
        pump_ok(&mut space, &host);
        assert_eq!(read(&rel), created, "redo puts the same bytes back");
        assert_eq!(space.notice_text(), Some("Redid create note."));
        assert_eq!((space.undo.undo_len(), space.undo.redo_len()), (1, 0));

        // Move the never-positioned Alpha, then undo: x/y are gone again.
        let view = wait_snapshot(&host, has_note("A/Untitled.md"));
        space.prepare(&view, canvas(), 1.0);
        let fixture_alpha = read(&fixture_root().join("A/Alpha.md"));
        let alpha = space.card_screen_rect("A/Alpha.md").unwrap();
        drag(&mut space, &view, alpha.center(), egui::vec2(60.0, 30.0));
        pump_ok(&mut space, &host);
        assert_ne!(read(&root.join("A/Alpha.md")), fixture_alpha);
        space.undo();
        pump_ok(&mut space, &host);
        assert_eq!(read(&root.join("A/Alpha.md")), fixture_alpha);
        assert_eq!(space.notice_text(), Some("Undid move card."));
        let view = wait_snapshot(&host, |v| {
            v.snapshot.as_ref().is_some_and(|s| {
                s.index.notes["A/Alpha.md"].rect.is_none() && s.index.notes.contains_key("A/Untitled.md")
            })
        });

        // Resize Beta from its grip, then undo: w/h are back.
        space.prepare(&view, canvas(), 2.0);
        let fixture_beta = read(&fixture_root().join("A/Beta.md"));
        let beta = space.card_screen_rect("A/Beta.md").unwrap();
        drag(&mut space, &view, beta.max - egui::vec2(4.0, 4.0), egui::vec2(50.0, 30.0));
        pump_ok(&mut space, &host);
        let resized = frontmatter::read_layout(&frontmatter::split(&read(&root.join("A/Beta.md"))));
        assert_eq!((resized.w, resized.h), (Some(280.0), Some(180.0)));
        space.undo();
        pump_ok(&mut space, &host);
        assert_eq!(read(&root.join("A/Beta.md")), fixture_beta);
        assert_eq!(space.notice_text(), Some("Undid resize card."));
        let view = wait_snapshot(&host, |v| {
            v.snapshot.as_ref().is_some_and(|s| s.index.notes["A/Beta.md"].layout.w.is_none())
        });
        space.prepare(&view, canvas(), 3.0);
        assert_eq!(space.card_screen_rect("A/Beta.md"), Some(beta));
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The body area of `rel`'s card as last prepared.
    fn body_of(space: &Space, rel: &str) -> egui::Rect {
        let d = space
            .items
            .iter()
            .find(|d| matches!(&d.item, Item::Card { rel: r } if r == rel))
            .expect("the card is drawn");
        cards::body_area_with(d, space.sources.look(rel).footer_local()).expect("the card shows its body")
    }

    #[test]
    fn typing_in_a_card_saves_the_body_end_to_end() {
        let (root, host, view) = host_on_copy("space-typing");
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        let path = root.join("A/Beta.md");
        let original = read(&path);
        let start = frontmatter::body_start(&original);
        let body = body_of(&space, "A/Beta.md");
        space.apply_gesture(&view, Gesture::DoubleClick { pos: body.center() }, 0.0);
        assert_eq!(space.editing(), Some("A/Beta.md"));
        assert_eq!(space.selection(), Some(&Selection::Card("A/Beta.md".into())));
        let editor = space.editor.as_mut().unwrap();
        assert_eq!(editor.text, &original[start..], "the body only");
        let t = 1.0;
        editor.text = "Beta now says more.\n".into();
        editor.edited(t);

        space.prepare(&view, canvas(), t + 0.2);
        assert!(space.outbox.is_empty(), "no write before the pause");
        assert!(space.pump(&host).is_empty());
        space.prepare(&view, canvas(), t + 0.5);
        assert_eq!(space.outbox.len(), 1);
        pump_ok(&mut space, &host);
        let expected = format!("{}Beta now says more.\n", &original[..start]);
        assert_eq!(read(&path), expected, "the frontmatter bytes are kept");
        let editor = space.editor.as_ref().unwrap();
        assert!(!editor.is_dirty() && !editor.saving);
        assert_eq!(editor.base_hash, layout::fnv1a64(expected.as_bytes()));
        // One write: nothing follows.
        space.prepare(&view, canvas(), t + 1.0);
        assert!(space.outbox.is_empty());

        // The snapshot with the new body leaves the buffer as it is, and
        // the card paints it once edit mode ends.
        let view = wait_snapshot(&host, |v| {
            v.snapshot
                .as_ref()
                .is_some_and(|s| s.index.notes["A/Beta.md"].text.contains("says more"))
        });
        space.prepare(&view, canvas(), t + 1.1);
        assert_eq!(space.editor.as_ref().unwrap().text, "Beta now says more.\n");
        space.exit_edit();
        assert!(space.outbox.is_empty(), "nothing left to flush");
        let shapes = Headless::new().frame(&mut space, &view, canvas(), t + 1.2, Vec::new());
        assert!(
            text_shapes(&shapes)
                .iter()
                .any(|(s, _)| s.galley.text() == "Beta now says more.\n"),
            "the card paints the new body"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    fn key(key: egui::Key) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        }
    }

    #[test]
    fn readable_before_edit_flies_first() {
        let view = nested_view();
        let index = index_of(&view);
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        space.camera = Camera {
            focus: String::new(),
            center: DVec2::ZERO,
            zoom: 0.05,
        };
        space.prepare(&view, canvas(), 0.0);
        space.now = 0.0;
        space.request_edit(&index, "A/B/C/Gamma.md", EditCursor::End);
        assert_eq!(space.editor, None, "not readable yet");
        let fly = space.fly.clone().expect("a fly first");
        let gamma = center_of(placed_rect(&space.memo, &index.notes["A/B/C/Gamma.md"]));
        assert_eq!(fly.to.focus, "A/B/C");
        assert_eq!(fly.to.center, gamma);
        let f = space.frames.frame(&fly.to.focus);
        assert!((fly.to.px_per_local(f, space.frames.frame("A/B/C")) - 1.0).abs() < 1e-9);
        assert_eq!(space.selection(), Some(&Selection::Card("A/B/C/Gamma.md".into())));

        space.prepare(&view, canvas(), 0.15);
        assert_eq!(space.editor, None, "mid-flight");
        space.prepare(&view, canvas(), 0.31);
        assert_eq!(space.editing(), Some("A/B/C/Gamma.md"));
        assert!((space.ppl("A/B/C") - 1.0).abs() < 1e-9);
        let card = space.card_screen_rect("A/B/C/Gamma.md").unwrap();
        assert_near(card.center(), canvas().center(), 1e-3);

        // At a readable zoom the editor opens at once.
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        space.request_edit(&index, "A/Beta.md", EditCursor::End);
        assert_eq!(space.editing(), Some("A/Beta.md"));
        assert!(space.fly.is_none());

        // Input that stops the fly drops the request.
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        space.camera.zoom = 0.05;
        space.prepare(&view, canvas(), 0.0);
        space.request_edit(&index, "A/B/C/Gamma.md", EditCursor::End);
        space.apply_view_input(ViewInput::PanBy(egui::vec2(5.0, 0.0)));
        space.prepare(&view, canvas(), 1.0);
        assert_eq!(space.editor, None);
        assert_eq!(space.pending_edit, None);
    }

    #[test]
    fn new_note_opens_in_edit_mode() {
        let (root, host, view) = host_on_copy("space-new-edit");
        let mut space = Space::default();
        assert!(space.navigate_now(&view, NavigationTarget::new(NavigationKind::Folder, "A/B")));
        space.prepare(&view, canvas(), 0.0);
        let pos = empty_point_in(&space, "A/B");
        space.apply_gesture(&view, Gesture::DoubleClick { pos }, 0.0);
        pump_ok(&mut space, &host);
        let view = wait_snapshot(&host, has_note("A/B/Untitled.md"));
        space.prepare(&view, canvas(), 0.1);
        // The folder fit leaves the text small: the camera flies it readable.
        assert!(space.ppl("A/B") < 0.6, "{}", space.ppl("A/B"));
        assert!(space.fly.is_some() && space.editor.is_none());
        space.prepare(&view, canvas(), 0.5);
        let editor = space.editor.as_ref().expect("the new note opens for writing");
        assert_eq!(editor.rel, "A/B/Untitled.md");
        assert_eq!(editor.text, "");
        assert_eq!(editor.cursor, Some(0));
        assert_eq!(space.selection(), Some(&Selection::Card("A/B/Untitled.md".into())));
        // The empty body shows the placeholder in FAINT.
        let shapes = Headless::new().frame(&mut space, &view, canvas(), 0.2, Vec::new());
        let body = body_of(&space, "A/B/Untitled.md");
        let placeholder = text_shapes(&shapes)
            .into_iter()
            .find(|(t, _)| t.galley.text() == edit::COPY_PLACEHOLDER)
            .expect("Start writing… is painted");
        assert_eq!(placeholder.0.galley.job.sections[0].format.color, crate::FAINT);
        assert!(body.contains(placeholder.1.min), "{:?} in {body:?}", placeholder.1);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn enter_edits_the_selected_card() {
        let view = nested_view();
        let mut space = Space::default();
        assert!(space.navigate_now(&view, note_target("A/Beta.md")));
        let mut h = Headless::new();
        h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        assert_eq!(space.selection(), Some(&Selection::Card("A/Beta.md".into())));
        assert_eq!(space.editor, None);
        h.frame(&mut space, &view, canvas(), 0.1, vec![key(egui::Key::Enter)]);
        let body = {
            let index = index_of(&view);
            let beta = &index.notes["A/Beta.md"];
            beta.text[beta.body_start..].to_owned()
        };
        let editor = space.editor.as_ref().expect("Enter opens Beta's editor");
        assert_eq!(editor.rel, "A/Beta.md");
        assert_eq!(editor.text, body, "the Enter is not typed");
        h.frame(&mut space, &view, canvas(), 0.2, Vec::new());
        let id = edit::editor_id("A/Beta.md");
        assert!(h.ctx.memory(|m| m.has_focus(id)), "the editor has the keyboard");
        let state = egui::TextEdit::load_state(&h.ctx, id).expect("editor state");
        let end = body.chars().count();
        assert_eq!(state.cursor.char_range().map(|r| r.primary.index.0), Some(end));
        // Typing goes into the card.
        h.frame(&mut space, &view, canvas(), 0.3, vec![egui::Event::Text("Hi".into())]);
        assert_eq!(space.editor.as_ref().unwrap().text, format!("{body}Hi"));
    }

    #[test]
    fn conflict_strip_paints_and_its_buttons_act_on_the_second_click() {
        let view = ab_view(Some(0.0));
        let index = index_of(&view);
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        space.request_edit(&index, "A/Beta.md", EditCursor::End);
        let editor = space.editor.as_mut().unwrap();
        editor.text = "Mine.\n".into();
        editor.edited(0.0);
        // Obsidian rewrote Beta meanwhile.
        let outside = ab_view_with_beta("Rewritten.\n");
        space.prepare(&outside, canvas(), 0.1);
        assert!(space.editor.as_ref().unwrap().conflict.is_some());

        let mut h = Headless::new();
        let find = |shapes: &[egui::epaint::Shape], copy: &str| {
            text_shapes(shapes)
                .into_iter()
                .find(|(t, _)| t.galley.text() == copy)
                .map(|(t, r)| (t.galley.job.sections[0].format.color, r))
        };
        let shapes = h.frame(&mut space, &outside, canvas(), 1.0, Vec::new());
        let body = body_of(&space, "A/Beta.md");
        let (color, strip) = find(&shapes, edit::COPY_CONFLICT_STRIP).expect("the strip copy");
        assert_eq!(color, crate::MUTED);
        assert!(body.contains(strip.min), "{strip:?} in {body:?}");
        assert!(
            rects(&shapes).iter().any(|r| r.fill == FRAME_FILL && body.contains(r.rect.center())),
            "a FRAME_FILL band in the body"
        );
        let (color, load) = find(&shapes, edit::COPY_LOAD_FILE).expect("Load the file");
        assert_eq!(color, crate::INK);
        let click = |pos: egui::Pos2| {
            let button = |pressed| egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            vec![egui::Event::PointerMoved(pos), button(true), button(false)]
        };
        h.frame(&mut space, &outside, canvas(), 1.1, click(load.center()));
        let shapes = h.frame(&mut space, &outside, canvas(), 1.2, Vec::new());
        let (color, armed) = find(&shapes, edit::COPY_LOAD_ARMED).expect("armed copy");
        assert_eq!(color, DESTRUCTIVE);
        assert_eq!(space.editor.as_ref().unwrap().text, "Mine.\n");
        h.frame(&mut space, &outside, canvas(), 1.5, click(armed.center()));
        let editor = space.editor.as_ref().expect("still editing");
        assert_eq!(editor.text, "Rewritten.\n");
        assert_eq!(editor.conflict, None);
        assert!(space.outbox.is_empty(), "loading the file writes nothing");
    }

    #[test]
    fn click_outside_or_esc_exits_edit_mode() {
        let view = ab_view(Some(0.0));
        let index = index_of(&view);
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        let dirty = |space: &mut Space| {
            space.request_edit(&index, "A/Beta.md", EditCursor::End);
            let editor = space.editor.as_mut().unwrap();
            editor.text.push_str("More.");
            editor.edited(space.now);
        };
        let saves = |space: &Space| {
            space
                .outbox
                .iter()
                .filter(|s| matches!(&s.request.kind, WriteKind::SaveBody { rel } if rel == "A/Beta.md"))
                .count()
        };

        // A press inside the card is the editor's.
        dirty(&mut space);
        let beta = space.card_screen_rect("A/Beta.md").unwrap();
        let press = |pos| Gesture::Press {
            pos,
            button: PointerButton::Primary,
            time: 0.0,
        };
        space.apply_gesture(&view, press(beta.center()), 0.0);
        assert_eq!(space.editing(), Some("A/Beta.md"));
        assert!(!space.interaction.is_armed());
        // A press outside ends edit mode and flushes the save at once.
        let alpha = space.card_screen_rect("A/Alpha.md").unwrap();
        space.apply_gesture(&view, press(alpha.center()), 0.0);
        assert_eq!(space.editor, None);
        assert_eq!(saves(&space), 1);
        space.apply_gesture(&view, Gesture::Release { pos: alpha.center(), time: 0.1 }, 0.1);
        assert_eq!(space.selection(), Some(&Selection::Card("A/Alpha.md".into())));
        // No worker here: drop the save and the editor parked for its report.
        assert_eq!(space.parked.len(), 1);
        space.outbox.clear();
        space.parked.clear();

        // Esc while the editor has focus, through the real view.
        let mut h = Headless::new();
        dirty(&mut space);
        h.frame(&mut space, &view, canvas(), 1.0, Vec::new());
        assert!(h.ctx.memory(|m| m.has_focus(edit::editor_id("A/Beta.md"))));
        h.frame(&mut space, &view, canvas(), 1.1, vec![key(egui::Key::Escape)]);
        assert_eq!(space.editor, None);
        assert_eq!(saves(&space), 1);
        assert_eq!(space.selection(), Some(&Selection::Card("A/Beta.md".into())));
        space.outbox.clear();
        space.parked.clear();

        // Esc precedence: edit mode first, then the selection.
        dirty(&mut space);
        space.cancel();
        assert_eq!(space.editor, None);
        assert_eq!(saves(&space), 1);
        assert_eq!(space.selection(), Some(&Selection::Card("A/Beta.md".into())));
        space.cancel();
        assert_eq!(space.selection(), None);
    }

    #[test]
    fn autocomplete_insert_is_saved_and_journaled_end_to_end() {
        let (root, host, view) = host_on_copy("space-autocomplete");
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        space.request_edit(&index_of(&view), "A/Beta.md", EditCursor::End);
        let mut h = Headless::new();
        let mut t = 1.0;
        let mut frame = |space: &mut Space, events: Vec<egui::Event>| {
            t += 0.05;
            h.frame(space, &view, canvas(), t, events);
            t
        };
        frame(&mut space, Vec::new());
        frame(&mut space, vec![egui::Event::Text("Links to [[gam".into())]);
        assert_eq!(space.complete.as_ref().unwrap().rows[0].0, "A/B/C/Gamma.md");
        frame(&mut space, vec![key(egui::Key::Enter)]);
        frame(&mut space, vec![egui::Event::Text("deep".into())]);
        let done = frame(&mut space, vec![key(egui::Key::Enter)]);
        assert!(space.complete.is_none(), "the link went in");
        let link = index_of(&view).build_link("A/B/C/Gamma.md", None, "deep", false).unwrap();
        let text = space.editor.as_ref().unwrap().text.clone();
        assert!(text.ends_with(&format!("Links to {link}")), "{text:?}");
        // The cursor sits after the link.
        frame(&mut space, Vec::new());
        assert_eq!(space.editor.as_ref().unwrap().caret, text.len());

        // The normal autosave writes it; the Store journals the new link.
        space.prepare(&view, canvas(), done + 0.5);
        assert_eq!(space.outbox.len(), 1);
        pump_ok(&mut space, &host);
        let file = read(&root.join("A/Beta.md"));
        assert!(file.ends_with(&format!("Links to {link}")), "{file}");
        let journal = tapestry_vault::journal::read(&root).unwrap();
        let last = journal.last().expect("a journal entry");
        match &last.event {
            tapestry_vault::journal::Event::LinkAdded {
                path,
                target,
                description,
                ..
            } => {
                assert_eq!(path, "A/Beta.md");
                assert!(target.contains("Gamma"), "{target}");
                assert_eq!(description, "deep");
            }
            other => panic!("not LinkAdded: {other:?}"),
        }
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn undo_conflict_drops_the_entry_and_writes_nothing() {
        let (root, host, view) = host_on_copy("space-undo-conflict");
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        let beta = space.card_screen_rect("A/Beta.md").unwrap();
        drag(&mut space, &view, beta.center(), egui::vec2(40.0, 0.0));
        pump_ok(&mut space, &host);
        let path = root.join("A/Beta.md");
        let edited = format!("{}Edited in Obsidian.\n", read(&path));
        edit_outside(&path, &edited);
        space.undo();
        let report = pump_until_report(&mut space, &host);
        assert_eq!(
            report.failure.map(|f| f.kind),
            Some(WriteFailureKind::Conflict)
        );
        assert_eq!(read(&path), edited, "the outside edit is kept");
        assert_eq!((space.undo.undo_len(), space.undo.redo_len()), (0, 0));
        assert_eq!(
            space.notice_text(),
            Some("Can’t undo: a note changed since. Your files were left as they are.")
        );
        assert_eq!(space.notice.as_ref().unwrap().kind, notice::NoticeKind::Error);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn nothing_to_undo_shows_no_notice() {
        let mut space = Space::default();
        space.undo();
        space.redo();
        assert!(space.outbox.is_empty());
        assert_eq!(space.notice, None);
        let view = ab_view(Some(0.0));
        space.prepare(&view, canvas(), 0.0);
        space.undo();
        space.redo();
        assert!(space.outbox.is_empty() && space.notice.is_none());
    }

    #[test]
    fn failed_create_and_move_show_their_copy() {
        let view = ab_view(Some(0.0));
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        let create = interact::create_note_request(&index_of(&view), "A", DVec2::ZERO);
        space.in_flight.insert(1, Sent::new(create));
        space.on_report(&failed(1, WriteFailureKind::Exists));
        assert_eq!(
            space.notice_text(),
            Some("Couldn’t create a note here. Check that the folder is writable, then try again.")
        );
        assert_eq!(space.pending_select, None);

        let old = space.card_screen_rect("A/Beta.md").unwrap();
        let cases = [
            (
                WriteFailureKind::Failed,
                "Couldn’t save that change. Check that the vault folder is writable, then try again.",
            ),
            (
                WriteFailureKind::Conflict,
                "This note changed outside Tapestry. It has been reloaded; try again.",
            ),
        ];
        for (kind, copy) in cases {
            drag(&mut space, &view, old.center(), egui::vec2(30.0, 0.0));
            let tickets = send_fake(&mut space);
            space.on_report(&failed(tickets[0], kind));
            assert_eq!(space.notice_text(), Some(copy));
            space.prepare(&view, canvas(), 1.0);
            assert_eq!(space.card_screen_rect("A/Beta.md"), Some(old), "snapped back");
        }
        // Nothing was written, so nothing can be undone.
        assert_eq!(space.undo.undo_len(), 0);
    }

    #[test]
    fn new_note_queues_a_create_at_the_canvas_centre_in_the_focus_folder() {
        for (view, center) in [
            (nested_view(), DVec2::new(300.0, 200.0)),
            (ab_view(Some(0.0)), DVec2::new(1000.0, 500.0)),
        ] {
            let mut space = Space::default();
            at_a(&mut space, &view, center);
            // The canvas centre is the camera centre, in the focus folder.
            let focus = space.camera.focus.clone();
            let c = space.camera.center;
            space.new_note(&view);
            let [Sent { request, entry: None }] = &space.outbox[..] else {
                panic!("{:?}", space.outbox);
            };
            assert_eq!(request.kind, WriteKind::Edit(Op::CreateNote));
            let [VaultCmd::CreateNote { rel, body }] = &request.cmds[..] else {
                panic!("{:?}", request.cmds);
            };
            let expected = if focus.is_empty() {
                "Untitled.md".to_owned()
            } else {
                format!("{focus}/Untitled.md")
            };
            assert_eq!(rel, &expected);
            let layout = frontmatter::read_layout(&frontmatter::split(body));
            assert_eq!(
                (layout.x, layout.y),
                (Some(round1(c.x - 115.0)), Some(round1(c.y - 75.0))),
                "{body}"
            );
        }
    }

    #[test]
    fn placement_memo_keeps_unpositioned_cards_still() {
        let unplaced = [("A/U1.md", "U1\n"), ("A/U2.md", "U2\n"), ("A/U3.md", "U3\n")];
        let before = nested_view_with(&unplaced);
        let mut space = Space::default();
        assert!(space.navigate_now(&before, NavigationTarget::new(NavigationKind::Folder, "A")));
        space.prepare(&before, canvas(), 0.0);
        let still = ["A/Alpha.md", "A/U2.md", "A/U3.md"];
        let seen: Vec<_> = still.iter().map(|r| space.card_screen_rect(r).unwrap()).collect();

        let after = nested_view_with(&[
            ("A/U1.md", "---\nx: 2000\ny: 2000\n---\nU1\n"),
            ("A/U2.md", "U2\n"),
            ("A/U3.md", "U3\n"),
        ]);
        // Without the memo U2 would take U1's old place.
        assert_ne!(
            index_of(&after).notes["A/U2.md"].placed,
            index_of(&before).notes["A/U2.md"].placed
        );
        space.prepare(&after, canvas(), 0.1);
        for (rel, r) in still.iter().zip(&seen) {
            assert_eq!(space.card_screen_rect(rel), Some(*r), "{rel} moved");
        }
        // U1 now draws at its own x/y.
        let u1 = space.card_screen_rect("A/U1.md");
        assert!(u1.is_none_or(|r| r != seen[0]));
    }

    #[test]
    fn overlay_holds_until_the_snapshot_or_snaps_back_on_failure() {
        let view = ab_view(Some(0.0));
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        let old = space.card_screen_rect("A/Beta.md").unwrap();
        drag(&mut space, &view, old.center(), egui::vec2(50.0, 20.0));
        assert_eq!(space.outbox.len(), 1);
        let tickets = send_fake(&mut space);
        // In flight: the card stays where it was dropped.
        space.prepare(&view, canvas(), 0.3);
        let moved = old.translate(egui::vec2(50.0, 20.0));
        assert_near(space.card_screen_rect("A/Beta.md").unwrap().min, moved.min, 1e-3);
        space.prepare(&view, canvas(), 0.4);
        assert_near(space.card_screen_rect("A/Beta.md").unwrap().min, moved.min, 1e-3);
        // A failed write snaps it back to its last written rect.
        space.on_report(&failed(tickets[0], WriteFailureKind::Conflict));
        assert!(space.interaction.overlay.is_empty());
        space.prepare(&view, canvas(), 0.5);
        assert_eq!(space.card_screen_rect("A/Beta.md"), Some(old));

        // A snapshot showing the written values clears the overlay.
        drag(&mut space, &view, old.center(), egui::vec2(50.0, 20.0));
        send_fake(&mut space);
        let written = view_of(
            &["A"],
            vec![
                ("A/Alpha.md", "---\nx: 0\ny: 0\n---\nAlpha\n"),
                ("A/Beta.md", "---\nx: 350\ny: 20\n---\nBeta\n"),
            ],
        );
        space.prepare(&written, canvas(), 0.6);
        assert!(space.interaction.overlay.is_empty());
        assert_near(space.card_screen_rect("A/Beta.md").unwrap().min, moved.min, 1e-3);
    }

    #[test]
    fn esc_snaps_a_live_move_back_then_clears_the_selection() {
        let view = ab_view(Some(0.0));
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        assert!(space.navigate_now(&view, note_target("A/Alpha.md")));
        space.prepare(&view, canvas(), 0.0);
        let camera = space.camera.clone();
        let old = space.card_screen_rect("A/Beta.md").unwrap();
        let press = Gesture::Press {
            pos: old.center(),
            button: PointerButton::Primary,
            time: 0.0,
        };
        space.apply_gesture(&view, press, 0.0);
        let pos = old.center() + egui::vec2(80.0, 0.0);
        space.apply_gesture(&view, Gesture::Move { pos, time: 0.1 }, 0.1);
        space.prepare(&view, canvas(), 0.1);
        assert_ne!(space.card_screen_rect("A/Beta.md"), Some(old));
        space.cancel();
        space.apply_gesture(&view, Gesture::Release { pos, time: 0.2 }, 0.2);
        space.prepare(&view, canvas(), 0.2);
        assert_eq!(space.card_screen_rect("A/Beta.md"), Some(old));
        assert!(space.outbox.is_empty());
        assert_eq!(space.selection(), Some(&Selection::Card("A/Alpha.md".into())));
        space.cancel();
        assert_eq!(space.selection(), None);
        assert_eq!(space.camera, camera);
    }

    #[test]
    fn on_a_page_the_lasso_moves_and_deletes_strokes_and_the_eraser_cuts_them() {
        let (_root, _host, view) = research_host("page-tools");
        let mut space = Space::default();
        let mut h = Headless::new();
        h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        space.full = Some(full::Full {
            rel: OWN.into(),
            tool: full::Tool::Brush,
            view: full::PageView::default(),
            drag: None,
            fresh: false,
        });
        let btn = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let key = |k: egui::Key| egui::Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let strokes = |space: &Space| space.ink.get(OWN).map_or(0, |d| d.strokes.len());
        // A stroke with the brush, 300..500 along y = 400.
        let (a, b) = (egui::pos2(300.0, 400.0), egui::pos2(500.0, 400.0));
        h.frame(&mut space, &view, canvas(), 0.1, vec![egui::Event::PointerMoved(a), btn(a, true)]);
        h.frame(&mut space, &view, canvas(), 0.2, vec![egui::Event::PointerMoved(b), btn(b, false)]);
        assert_eq!(strokes(&space), 1);
        let first_x = |space: &Space| {
            let d = space.ink.get(OWN).unwrap();
            d.strokes[0].samples(d.pressure_max())[0].pos.x
        };
        let x0 = first_x(&space);

        // L for the lasso; a loop round the stroke picks it.
        h.frame(&mut space, &view, canvas(), 0.3, vec![key(egui::Key::L)]);
        assert_eq!(space.full.as_ref().unwrap().tool, full::Tool::Lasso);
        let ring = [(280.0, 380.0), (520.0, 380.0), (520.0, 420.0), (280.0, 420.0), (281.0, 381.0)];
        let mut loop_events = vec![egui::Event::PointerMoved(egui::pos2(280.0, 380.0)), btn(egui::pos2(280.0, 380.0), true)];
        loop_events.extend(ring.iter().map(|(x, y)| egui::Event::PointerMoved(egui::pos2(*x, *y))));
        loop_events.push(btn(egui::pos2(281.0, 381.0), false));
        h.frame(&mut space, &view, canvas(), 0.4, loop_events);
        assert_eq!(space.page_tools.picked, [0]);
        // A drag from the picked stroke moves it, as one undoable change.
        let grab = egui::pos2(400.0, 400.0);
        let to = grab + egui::vec2(100.0, 0.0);
        h.frame(
            &mut space,
            &view,
            canvas(),
            0.5,
            vec![egui::Event::PointerMoved(grab), btn(grab, true), egui::Event::PointerMoved(grab + egui::vec2(40.0, 0.0)), egui::Event::PointerMoved(to), btn(to, false)],
        );
        assert!(first_x(&space) > x0 + 1.0, "{} vs {x0}", first_x(&space));
        assert_eq!(space.page_tools.picked, [0], "still picked after the move");
        // Delete takes it out; Cmd-Z brings it back, then puts it back where it was.
        h.frame(&mut space, &view, canvas(), 0.6, vec![key(egui::Key::Delete)]);
        assert_eq!(strokes(&space), 0);
        space.undo();
        assert_eq!(strokes(&space), 1);
        space.undo();
        assert!((first_x(&space) - x0).abs() < 1e-3);

        // E for the eraser, set to cut: a drag across the middle cuts the
        // stroke in two.
        h.frame(&mut space, &view, canvas(), 0.7, vec![key(egui::Key::E)]);
        space.ink.prefs.eraser.mode = ink::EraseMode::Partial;
        let (top, bottom) = (egui::pos2(400.0, 370.0), egui::pos2(400.0, 430.0));
        h.frame(
            &mut space,
            &view,
            canvas(),
            0.8,
            vec![egui::Event::PointerMoved(top), btn(top, true), egui::Event::PointerMoved(bottom), btn(bottom, false)],
        );
        assert_eq!(strokes(&space), 2);
        space.undo();
        assert_eq!(strokes(&space), 1, "one undo for the whole sweep");

        // Set to mask: the stroke stays as it was, and the sweep is one
        // eraser stroke on top of it, however many moves it took.
        space.ink.prefs.eraser.mode = ink::EraseMode::Mask;
        let before = space.ink.get(OWN).unwrap().strokes[0].clone();
        let mid = egui::pos2(400.0, 400.0);
        h.frame(
            &mut space,
            &view,
            canvas(),
            0.9,
            vec![
                egui::Event::PointerMoved(top),
                btn(top, true),
                egui::Event::PointerMoved(mid),
                egui::Event::PointerMoved(bottom),
                btn(bottom, false),
            ],
        );
        let d = space.ink.get(OWN).unwrap();
        assert_eq!(d.strokes.len(), 2);
        assert_eq!(d.strokes[0], before, "the stroke itself is untouched");
        assert!(d.brush(d.strokes[1].brush).is_eraser());
        assert_eq!(d.strokes[1].samples(d.pressure_max()).len(), 3, "its pieces became one stroke");
        assert_eq!(d.erased_by(1), [0]);
        space.undo();
        assert_eq!(strokes(&space), 1, "one undo for the mask too");
    }

    #[test]
    fn frames_step_and_play_at_their_speed_and_the_layers_panel_isnt_drawn_through() {
        let (_root, _host, view) = research_host("page-frames");
        let mut space = Space::default();
        let mut h = Headless::new();
        h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        space.full = Some(full::Full {
            rel: OWN.into(),
            tool: full::Tool::Brush,
            view: full::PageView::default(),
            drag: None,
            fresh: false,
        });
        let btn = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let key = |k: egui::Key| egui::Event::Key {
            key: k,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        space.ink.doc_edit(OWN, |d| {
            d.add_frame(false);
            d.add_frame(false);
            d.frame = 0;
            d.fps = 10.0;
        });
        let frame = |space: &Space| space.ink.doc_get(OWN).unwrap().frame;
        // . steps on, and wraps round.
        h.frame(&mut space, &view, canvas(), 0.1, vec![key(egui::Key::Period)]);
        assert_eq!(frame(&space), 1);
        h.frame(&mut space, &view, canvas(), 0.2, vec![key(egui::Key::Period)]);
        h.frame(&mut space, &view, canvas(), 0.3, vec![key(egui::Key::Period)]);
        assert_eq!(frame(&space), 0);
        // Playing from frame 0 at 10 fps: a quarter second on, frame 2.
        space.page_tools.playing = Some((1.0, 0));
        h.frame(&mut space, &view, canvas(), 1.25, Vec::new());
        assert_eq!(frame(&space), 2);
        // A stroke stops it, on the frame it's on, and is drawn there.
        let (a, b) = (egui::pos2(300.0, 300.0), egui::pos2(360.0, 300.0));
        h.frame(&mut space, &view, canvas(), 1.26, vec![egui::Event::PointerMoved(a), btn(a, true)]);
        h.frame(&mut space, &view, canvas(), 1.4, vec![egui::Event::PointerMoved(b), btn(b, false)]);
        assert!(space.page_tools.playing.is_none());
        let d = space.ink.doc_get(OWN).unwrap();
        assert_eq!(d.frame, 2);
        assert!(d.has_ink(d.layer, 2) && !d.has_ink(d.layer, 0));
        // A press on the layers panel draws nothing under it.
        let content = Space::page_content(canvas());
        let panel = egui::pos2(content.max.x - 100.0, content.max.y - 30.0);
        let before = space.ink.get(OWN).unwrap().strokes.len();
        h.frame(&mut space, &view, canvas(), 1.5, vec![egui::Event::PointerMoved(panel), btn(panel, true)]);
        h.frame(&mut space, &view, canvas(), 1.6, vec![egui::Event::PointerMoved(panel - egui::vec2(30.0, 0.0)), btn(panel, false)]);
        assert_eq!(space.ink.get(OWN).unwrap().strokes.len(), before);
    }

    #[test]
    fn a_pinch_zooms_a_page_with_either_tool() {
        let (_root, _host, view) = research_host("pinch-page");
        let mut space = Space::default();
        let mut h = Headless::new();
        h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        for (i, tool) in [full::Tool::Text, full::Tool::Brush].into_iter().enumerate() {
            space.full = Some(full::Full {
                rel: OWN.into(),
                tool,
                view: full::PageView::default(),
                drag: None,
                fresh: false,
            });
            let at = egui::pos2(400.0, 300.0);
            let t = 1.0 + i as f64;
            h.frame(&mut space, &view, canvas(), t, vec![egui::Event::PointerMoved(at)]);
            h.frame(&mut space, &view, canvas(), t + 0.1, vec![egui::Event::Zoom(1.5)]);
            h.frame(&mut space, &view, canvas(), t + 0.2, vec![egui::Event::Zoom(1.2)]);
            let zoom = space.full.as_ref().unwrap().view.zoom;
            assert!((zoom - 1.8).abs() < 1e-3, "{tool:?}: {zoom}");
        }
    }

    #[test]
    fn two_fingers_turn_a_page_with_either_tool_and_a_tap_on_text_sets_it_upright() {
        let (_root, _host, view) = research_host("turn-page");
        let mut space = Space::default();
        let mut h = Headless::new();
        h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        let btn = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        for (i, tool) in [full::Tool::Brush, full::Tool::Text].into_iter().enumerate() {
            space.full = Some(full::Full {
                rel: OWN.into(),
                tool,
                view: full::PageView::default(),
                drag: None,
                fresh: false,
            });
            let at = egui::pos2(400.0, 300.0);
            let t = 1.0 + i as f64;
            h.frame(&mut space, &view, canvas(), t, vec![egui::Event::PointerMoved(at)]);
            h.frame(&mut space, &view, canvas(), t + 0.1, vec![egui::Event::Rotate(0.3)]);
            h.frame(&mut space, &view, canvas(), t + 0.2, Vec::new());
            let angle = space.full.as_ref().unwrap().view.angle;
            assert!((angle - 0.3).abs() < 1e-4, "{tool:?} keeps its turn: {angle}");
        }
        // With Text, a tap on the turned page's text turns it upright.
        let text_at = space.full.as_ref().map(|f| {
            let content = Space::page_content(canvas());
            f.view.place(content, space.card_w(OWN)).to_screen(egui::vec2(60.0, 40.0))
        });
        let text_at = text_at.unwrap();
        h.frame(&mut space, &view, canvas(), 3.0, vec![egui::Event::PointerMoved(text_at), btn(text_at, true)]);
        h.frame(&mut space, &view, canvas(), 3.1, vec![btn(text_at, false)]);
        assert_eq!(space.full.as_ref().unwrap().view.angle, 0.0);
    }

    #[test]
    fn two_fingers_pan_a_page_mid_stroke_without_breaking_the_stroke() {
        let (root, host, view) = research_host("pan-mid-stroke");
        let mut space = Space::default();
        let mut h = Headless::new();
        h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        // Open a page and take the pen.
        space.full = Some(full::Full {
            rel: OWN.into(),
            tool: full::Tool::Brush,
            view: full::PageView::default(),
            drag: None,
            fresh: false,
        });
        let btn = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let scroll = |delta: egui::Vec2| egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta,
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        };
        let (a, b) = (egui::pos2(400.0, 300.0), egui::pos2(500.0, 300.0));
        h.frame(&mut space, &view, canvas(), 0.1, vec![egui::Event::PointerMoved(a), btn(a, true)]);
        assert!(space.ink.live.is_some(), "the pen is down");
        // The fingers pan the page 100 right while the pen holds still on
        // screen, then the pen moves 100 right on screen.
        h.frame(&mut space, &view, canvas(), 0.2, vec![scroll(egui::vec2(100.0, 0.0)), egui::Event::PointerMoved(a)]);
        h.frame(&mut space, &view, canvas(), 0.3, vec![egui::Event::PointerMoved(b)]);
        let live = space.ink.live.clone().expect("the stroke goes on through the pan");
        let xs: Vec<f32> = live.samples.iter().map(|s| s.pos.x).collect();
        // On the page: the pan moved the pen 100 screen px left of where it
        // started, then it came back to the start.
        assert!(xs[1] < xs[0], "{xs:?}");
        assert!((xs[2] - xs[0]).abs() < 0.2, "{xs:?}");
        h.frame(&mut space, &view, canvas(), 0.4, vec![btn(b, false)]);
        assert!(space.ink.live.is_none());
        let _ = (host, std::fs::remove_dir_all(&root));
    }

    #[test]
    fn a_drag_on_a_pages_margin_or_with_space_held_pans_it() {
        let (root, host, view) = research_host("page-drag-pan");
        let mut space = Space::default();
        let mut h = Headless::new();
        h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        let open = |tool| full::Full {
            rel: OWN.into(),
            tool,
            view: full::PageView::default(),
            drag: None,
            fresh: false,
        };
        let btn = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        // Text tool: the left margin, outside the text column.
        space.full = Some(open(full::Tool::Text));
        let a = egui::pos2(canvas().min.x + 10.0, 400.0);
        h.frame(&mut space, &view, canvas(), 0.1, vec![egui::Event::PointerMoved(a), btn(a, true)]);
        h.frame(&mut space, &view, canvas(), 0.2, vec![egui::Event::PointerMoved(a + egui::vec2(30.0, -20.0))]);
        h.frame(&mut space, &view, canvas(), 0.3, vec![btn(a + egui::vec2(30.0, -20.0), false)]);
        assert_eq!(space.full.as_ref().unwrap().view.offset, egui::vec2(30.0, -20.0));

        // Pen tool with Space held: a pan, not a stroke.
        space.full = Some(open(full::Tool::Brush));
        let space_key = |pressed| egui::Event::Key {
            key: egui::Key::Space,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let b = egui::pos2(400.0, 300.0);
        h.frame(&mut space, &view, canvas(), 1.0, vec![space_key(true), egui::Event::PointerMoved(b), btn(b, true)]);
        h.frame(&mut space, &view, canvas(), 1.1, vec![egui::Event::PointerMoved(b + egui::vec2(-50.0, 0.0))]);
        h.frame(&mut space, &view, canvas(), 1.2, vec![btn(b + egui::vec2(-50.0, 0.0), false), space_key(false)]);
        assert_eq!(space.full.as_ref().unwrap().view.offset, egui::vec2(-50.0, 0.0));
        assert!(space.ink.get(OWN).is_none_or(|l| l.strokes.is_empty()), "nothing was drawn");
        let _ = (host, std::fs::remove_dir_all(&root));
    }

    #[test]
    fn pressing_the_ball_makes_a_note_and_opens_it_blank() {
        let view = nested_view();
        let mut space = Space::default();
        let mut h = Headless::new();
        h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        let at = board::ball_center(canvas());
        let press = egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        };
        h.frame(&mut space, &view, canvas(), 0.1, vec![egui::Event::PointerMoved(at), press]);
        // Made on the press, not the release.
        let [VaultCmd::CreateNote { rel, .. }] = &space.outbox[0].request.cmds[..] else {
            panic!("{:?}", space.outbox);
        };
        let rel = rel.clone();
        assert!(space.ball.pressed);
        // Its page zooms out of the ball for a fifth of a second, then opens.
        assert!(space.zoom.as_ref().is_some_and(|z| z.opening && z.rel == rel));
        assert!(space.full.is_none());
        h.frame(&mut space, &view, canvas(), 0.35, Vec::new());
        let full = space.full.clone().expect("opened");
        assert_eq!((full.rel.as_str(), full.fresh), (rel.as_str(), true));
        // Left untouched, it is removed again once it exists.
        space.cancel();
        assert!(space.full.is_none());
        assert_eq!(space.drop_if_empty, vec![rel]);
    }

    #[test]
    fn tap_opens_hold_selects_taps_add_and_a_held_drag_moves_them_all() {
        let view = nested_view();
        let mut space = Space::default();
        assert!(space.navigate_now(&view, NavigationTarget::new(NavigationKind::Folder, "A")));
        let mut h = Headless::new();
        h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        h.frame(&mut space, &view, canvas(), 0.5, Vec::new());
        let btn = |pos: egui::Pos2, pressed: bool| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let tap = |pos: egui::Pos2| vec![egui::Event::PointerMoved(pos), btn(pos, true), btn(pos, false)];
        let order = |space: &Space| -> Vec<String> {
            space.items.iter().filter_map(|d| match &d.item { Item::Card { rel } => Some(rel.clone()), _ => None }).collect()
        };
        let alpha = space.card_screen_rect("A/Alpha.md").unwrap().center();
        let beta = space.card_screen_rect("A/Beta.md").unwrap().center();
        let stack = order(&space);

        // A tap opens.
        h.frame(&mut space, &view, canvas(), 1.0, tap(beta));
        assert!(space.zoom.as_ref().is_some_and(|z| z.opening && z.rel == "A/Beta.md"));
        assert!(space.picked.is_empty());
        space.zoom = None;
        space.full_next = None;

        // A hold selects, once a fifth of a second has passed.
        h.frame(&mut space, &view, canvas(), 2.0, vec![egui::Event::PointerMoved(alpha), btn(alpha, true)]);
        assert!(space.picked.is_empty(), "not yet");
        h.frame(&mut space, &view, canvas(), 2.25, Vec::new());
        assert_eq!(space.picked, ["A/Alpha.md"]);
        h.frame(&mut space, &view, canvas(), 2.3, vec![btn(alpha, false)]);
        assert!(space.zoom.is_none() && space.outbox.is_empty(), "a hold neither opens nor writes");

        // With a selection, a tap adds (and takes out); nothing comes forward.
        h.frame(&mut space, &view, canvas(), 3.0, tap(beta));
        assert_eq!(space.picked, ["A/Alpha.md", "A/Beta.md"]);
        assert!(space.zoom.is_none());
        h.frame(&mut space, &view, canvas(), 3.1, Vec::new());
        assert_eq!(order(&space), stack, "selection leaves the stack alone");

        // A held drag moves every selected card, as one write.
        h.frame(&mut space, &view, canvas(), 4.0, vec![egui::Event::PointerMoved(beta), btn(beta, true)]);
        h.frame(&mut space, &view, canvas(), 4.25, Vec::new());
        let to = beta + egui::vec2(60.0, 20.0);
        h.frame(&mut space, &view, canvas(), 4.3, vec![egui::Event::PointerMoved(to)]);
        h.frame(&mut space, &view, canvas(), 4.35, vec![btn(to, false)]);
        let moves: Vec<_> = space.outbox.iter().filter(|s| s.request.kind == WriteKind::Edit(Op::MoveCard)).collect();
        assert_eq!(moves.len(), 1);
        let rels: Vec<&str> = moves[0]
            .request
            .cmds
            .iter()
            .filter_map(|c| match c {
                VaultCmd::SetLayout { rel, .. } => Some(rel.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(rels, ["A/Alpha.md", "A/Beta.md"]);

        // From a selected note no hold is needed: the drag moves the group
        // at once, and the board stays put.
        space.outbox.clear();
        let camera = space.camera.clone();
        let alpha_now = space.card_screen_rect("A/Alpha.md").unwrap().center();
        let to = alpha_now + egui::vec2(-50.0, 30.0);
        let quick = vec![
            egui::Event::PointerMoved(alpha_now),
            btn(alpha_now, true),
            egui::Event::PointerMoved(alpha_now + egui::vec2(-20.0, 10.0)),
            egui::Event::PointerMoved(to),
            btn(to, false),
        ];
        h.frame(&mut space, &view, canvas(), 4.6, quick);
        let moves: Vec<_> = space.outbox.iter().filter(|s| s.request.kind == WriteKind::Edit(Op::MoveCard)).collect();
        assert_eq!(moves.len(), 1, "a quick drag from a selected note moves the group");
        assert_eq!(moves[0].request.cmds.len(), 2);
        assert_eq!(space.camera, camera, "and doesn't pan");
        assert_eq!(space.picked, ["A/Alpha.md", "A/Beta.md"], "nor change the selection");

        // Tapping a selected note takes it out; a tap on empty board lets
        // go of the rest, and a drag there only pans.
        let alpha = space.card_screen_rect("A/Alpha.md").unwrap().center();
        h.frame(&mut space, &view, canvas(), 5.0, tap(alpha));
        assert_eq!(space.picked, ["A/Beta.md"]);
        let empty = empty_point_in(&space, "A");
        let drag = vec![
            egui::Event::PointerMoved(empty),
            btn(empty, true),
            egui::Event::PointerMoved(empty + egui::vec2(40.0, 0.0)),
            btn(empty + egui::vec2(40.0, 0.0), false),
        ];
        h.frame(&mut space, &view, canvas(), 5.2, drag);
        assert_eq!(space.picked, ["A/Beta.md"], "a drag on empty board keeps the selection");
        let empty = empty_point_in(&space, "A");
        h.frame(&mut space, &view, canvas(), 5.4, tap(empty));
        assert!(space.picked.is_empty() && space.selection().is_none());
        // The ✓ ball clears too.
        let beta = space.card_screen_rect("A/Beta.md").unwrap().center();
        h.frame(&mut space, &view, canvas(), 5.5, vec![egui::Event::PointerMoved(beta), btn(beta, true)]);
        h.frame(&mut space, &view, canvas(), 5.75, vec![btn(beta, false)]);
        assert_eq!(space.picked, ["A/Beta.md"]);
        let ball = board::ball_center(canvas());
        h.frame(&mut space, &view, canvas(), 6.0, tap(ball));
        assert!(space.picked.is_empty() && space.selection().is_none());
        assert!(space.zoom.is_none(), "the ✓ makes no note");
    }

    #[test]
    fn move_card_end_to_end_writes_layout_once_on_release() {
        let (root, host, view) = host_on_copy("space-move");
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        let beta = space.card_screen_rect("A/Beta.md").unwrap();
        drag(&mut space, &view, beta.center(), egui::vec2(100.0, 40.0));
        assert_eq!(space.outbox.len(), 1);
        let report = pump_until_report(&mut space, &host);
        assert_eq!(report.failure, None, "{report:?}");
        assert_eq!(report.outcomes.len(), 1);
        assert_eq!(report.outcomes[0].files.len(), 1, "a single file change");
        let text = std::fs::read_to_string(root.join("A/Beta.md")).unwrap();
        let layout = frontmatter::read_layout(&frontmatter::split(&text));
        assert_eq!((layout.x, layout.y), (Some(400.0), Some(40.0)), "{text}");
        assert_eq!((layout.w, layout.h), (None, None), "{text}");
        assert_eq!(report.outcomes[0].files[0].after.as_deref(), Some(text.as_str()));
        // The journal holds at most Beta's one creation estimate.
        let journal = tapestry_vault::journal::read(&root).unwrap_or_default();
        let about_beta = journal
            .iter()
            .filter(|e| format!("{:?}", e.event).contains("A/Beta.md"))
            .count();
        assert!(about_beta <= 1, "{journal:?}");
        // No second write follows.
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert!(space.pump(&host).is_empty());
        assert!(space.in_flight.is_empty());
        // The next snapshot shows the card where it was dropped; the overlay is gone.
        let view = wait_snapshot(&host, |v| {
            v.snapshot
                .as_ref()
                .is_some_and(|s| s.index.notes["A/Beta.md"].rect.is_some_and(|r| r.x == 400.0))
        });
        space.prepare(&view, canvas(), 1.0);
        assert!(space.interaction.overlay.is_empty());
        let now = space.card_screen_rect("A/Beta.md").unwrap();
        assert_near(now.min, beta.min + egui::vec2(100.0, 40.0), 1e-2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn double_click_on_empty_canvas_creates_a_note_end_to_end() {
        let (root, host, view) = host_on_copy("space-create");
        let mut space = Space::default();
        assert!(space.navigate_now(&view, NavigationTarget::new(NavigationKind::Folder, "A/B")));
        space.prepare(&view, canvas(), 0.0);
        let pos = empty_point_in(&space, "A/B");
        let Hit::Empty { local, .. } = space.pick(pos) else {
            unreachable!()
        };
        space.apply_gesture(&view, Gesture::DoubleClick { pos }, 0.0);
        assert_eq!(space.outbox.len(), 1);
        let report = pump_until_report(&mut space, &host);
        assert_eq!(report.failure, None, "{report:?}");
        assert!(space.outbox.is_empty() && space.in_flight.is_empty());

        let text = std::fs::read_to_string(root.join("A/B/Untitled.md")).unwrap();
        let layout = frontmatter::read_layout(&frontmatter::split(&text));
        assert!(layout.created.is_some(), "{text}");
        assert_eq!(layout.x, Some(round1(local.x - 115.0)), "{text}");
        assert_eq!(layout.y, Some(round1(local.y - 75.0)), "{text}");
        assert_eq!(text.matches("---").count(), 2, "one frontmatter block: {text}");

        let view = wait_snapshot(&host, has_note("A/B/Untitled.md"));
        space.prepare(&view, canvas(), 0.1);
        assert_eq!(
            space.selection(),
            Some(&Selection::Card("A/B/Untitled.md".into()))
        );
        let card = space.card_screen_rect("A/B/Untitled.md").expect("the new card is drawn");
        let k = space.ppl("A/B") as f32;
        assert_near(card.center(), pos, 0.1 * k + 1e-3);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn an_empty_vault_is_a_blank_green_page() {
        let view = view_of(&[], Vec::new());
        let mut space = Space::default();
        let shapes = paint(&mut space, &view, canvas(), 0.0);
        assert!(text_shapes(&shapes).is_empty(), "no copy on the board");
    }

    #[test]
    fn camera_explorer_and_palette_note_targets_land_at_the_canvas_center() {
        let view = nested_view();
        let index = index_of(&view);
        let rows = explorer_rows(&view);
        let row = rows
            .iter()
            .find(|r| matches!(r, ExplorerRow::Note { key, .. } if key == "A/Alpha.md"))
            .expect("Alpha has an explorer row");
        let target = explorer_navigation_target(&view, row).unwrap();

        let mut space = Space::default();
        assert!(space.navigate_now(&view, target));
        space.prepare(&view, canvas(), 0.0);
        let alpha = space.card_screen_rect("A/Alpha.md").expect("Alpha is drawn");
        assert_near(alpha.center(), canvas().center(), 1e-3);
        assert_eq!(
            space.selection(),
            Some(&Selection::Card("A/Alpha.md".into()))
        );
        let beta = space.card_screen_rect("A/Beta.md").expect("Beta is drawn");
        let (a, b) = (index.notes["A/Alpha.md"].placed, index.notes["A/Beta.md"].placed);
        let k = space.ppl("A") as f32;
        let offset = egui::vec2((b.x - a.x) as f32, (b.y - a.y) as f32) * k;
        assert_near(beta.min, alpha.min + offset, 1e-3);

        // The palette's entry for Delta does the same.
        let delta = note_target("A/B/Delta.md");
        let entries = palette_entries(&view, &[]);
        let entry = entries
            .iter()
            .find(|e| e.action == PaletteAction::Navigate(delta.clone()))
            .expect("Delta has a palette entry");
        let PaletteAction::Navigate(target) = entry.action.clone() else {
            unreachable!()
        };
        assert!(space.navigate_now(&view, target));
        space.prepare(&view, canvas(), 0.0);
        let rect = space.card_screen_rect("A/B/Delta.md").expect("Delta is drawn");
        assert_near(rect.center(), canvas().center(), 1e-3);
        assert_eq!(
            space.selection(),
            Some(&Selection::Card("A/B/Delta.md".into()))
        );
    }

    #[test]
    fn camera_selected_card_is_painted_at_the_canvas_center() {
        let view = nested_view();
        let mut space = Space::default();
        assert!(space.navigate_now(&view, note_target("A/Alpha.md")));
        let shapes = paint(&mut space, &view, canvas(), 0.0);
        let rects = rects(&shapes);
        let selected: Vec<_> = rects
            .iter()
            .filter(|r| r.stroke.width == 2.0 && r.stroke.color == crate::INK)
            .collect();
        assert_eq!(selected.len(), 1, "{rects:?}");
        assert_near(selected[0].rect.center(), egui::pos2(400.0, 300.0), 0.5);
        // Every other card is idle: 1.2 MUTED (or a block below 8 px).
        let beta = space.card_screen_rect("A/Beta.md").unwrap();
        let beta_shape = rects.iter().find(|r| r.rect == beta).expect("Beta is painted");
        assert_eq!(beta_shape.stroke.width, 1.2);
        assert_eq!(beta_shape.stroke.color, crate::MUTED);
        // Cards are SHEET; folder frames have their own ladder.
        for r in &rects {
            if r.fill == crate::SHEET && r.stroke.width > 0.0 && r.rect != selected[0].rect {
                assert_eq!((r.stroke.width, r.stroke.color), (1.2, crate::MUTED), "{r:?}");
            }
        }
    }

    #[test]
    fn pan_and_wheel_move_the_camera() {
        let view = nested_view();
        let mut space = Space::default();
        assert!(space.navigate_now(&view, note_target("A/Alpha.md")));
        space.prepare(&view, canvas(), 0.0);
        let before: Vec<_> = space
            .items
            .iter()
            .filter(|d| matches!(d.item, Item::Card { .. }))
            .map(|d| (d.item.clone(), d.rect))
            .collect();
        assert!(!before.is_empty());

        space.apply_view_input(ViewInput::PanBy(egui::vec2(30.0, 0.0)));
        space.prepare(&view, canvas(), 0.0);
        for (item, r) in &before {
            let Item::Card { rel } = item else { unreachable!() };
            let now = space.card_screen_rect(rel).unwrap();
            assert_near(now.min, r.min + egui::vec2(30.0, 0.0), 1e-3);
            assert!((now.size() - r.size()).length() < 1e-3);
        }

        // Wheel 100 at a point: sizes scale by exp(0.2) about that point.
        let alpha = space.card_screen_rect("A/Alpha.md").unwrap();
        let pos = egui::pos2(250.0, 180.0);
        space.apply_view_input(ViewInput::WheelAt {
            pos,
            scroll_y: 100.0,
        });
        space.prepare(&view, canvas(), 0.0);
        let k = (0.2f32).exp();
        let zoomed = space.card_screen_rect("A/Alpha.md").unwrap();
        assert!((zoomed.width() - alpha.width() * k).abs() < 1e-2);
        assert_near(zoomed.min, pos + (alpha.min - pos) * k, 1e-2);

        // Through the real view: a two-finger scroll (point deltas) pans
        // both ways at once, and a mouse wheel (line deltas) zooms.
        let mut harness = test_support::Headless::new();
        let wheel = |unit: egui::MouseWheelUnit, delta: egui::Vec2| {
            vec![
                egui::Event::PointerMoved(egui::pos2(400.0, 300.0)),
                egui::Event::MouseWheel { unit, delta, phase: egui::TouchPhase::Move, modifiers: egui::Modifiers::NONE },
            ]
        };
        harness.frame(&mut space, &view, canvas(), 1.0, Vec::new());
        let start = space.card_screen_rect("A/Alpha.md").unwrap();
        harness.frame(&mut space, &view, canvas(), 1.02, wheel(egui::MouseWheelUnit::Point, egui::vec2(-80.0, 30.0)));
        let panned = space.card_screen_rect("A/Alpha.md").unwrap();
        assert_near(panned.min, start.min + egui::vec2(-80.0, 30.0), 1e-2);
        assert!((panned.size() - start.size()).length() < 1e-2, "a pan never zooms");
        harness.frame(&mut space, &view, canvas(), 2.0, wheel(egui::MouseWheelUnit::Line, egui::vec2(0.0, 2.0)));
        let after = space.card_screen_rect("A/Alpha.md").unwrap();
        assert!(after.width() > panned.width() * 1.05, "{panned:?} -> {after:?}");
    }

    #[test]
    fn camera_two_targets_place_the_same_world_point_differently() {
        let view = nested_view();
        let index = index_of(&view);
        let alpha = center_of(index.notes["A/Alpha.md"].placed);
        let beta = center_of(index.notes["A/Beta.md"].placed);
        let mut on_alpha = Space::default();
        let mut on_beta = Space::default();
        assert!(on_alpha.navigate_now(&view, note_target("A/Alpha.md")));
        assert!(on_beta.navigate_now(&view, note_target("A/Beta.md")));
        on_alpha.prepare(&view, canvas(), 0.0);
        on_beta.prepare(&view, canvas(), 0.0);
        assert_near(screen_of(&on_alpha, "A", alpha), canvas().center(), 1e-3);
        assert_near(screen_of(&on_beta, "A", beta), canvas().center(), 1e-3);

        let k = on_alpha.ppl("A");
        assert!((k - on_beta.ppl("A")).abs() < 1e-9);
        let p = DVec2::new(17.0, -40.0);
        let d = (beta - alpha) * k;
        let expected = screen_of(&on_beta, "A", p) + egui::vec2(d.x as f32, d.y as f32);
        assert_near(screen_of(&on_alpha, "A", p), expected, 1e-3);
    }

    #[test]
    fn camera_folder_target_fits_the_folder_to_ninety_percent() {
        let view = nested_view();
        let mut space = Space::default();
        assert!(space.navigate_now(&view, NavigationTarget::new(NavigationKind::Folder, "A/B")));
        space.prepare(&view, canvas(), 0.0);
        let r = space
            .frames
            .screen_rect(&space.camera, "A/B", canvas())
            .expect("A/B is on screen");
        assert_near(r.center(), canvas().center(), 1e-3);
        let fill = (r.width() / canvas().width()).max(r.height() / canvas().height()) as f64;
        assert!((fill - 0.9).abs() < 1e-6, "{fill}");
        assert_eq!(space.selection(), Some(&Selection::Folder("A/B".into())));

        // The root fits its bounds the same way, down to the zoom clamp:
        // the fixture's Topic sits at world 12000, so its root needs less
        // than MIN_ZOOM.
        assert!(space.navigate_now(&view, NavigationTarget::new(NavigationKind::Folder, "")));
        space.prepare(&view, canvas(), 0.0);
        let b = space.frames.get("").unwrap().bounds;
        let wanted = 0.9 * (canvas().width() as f64 / b.w).min(canvas().height() as f64 / b.h);
        let expected = wanted.max(camera::MIN_ZOOM);
        assert!((space.ppl("") - expected).abs() < 1e-9, "{} vs {expected}", space.ppl(""));
        let root_c = DVec2::new(b.x + b.w / 2.0, b.y + b.h / 2.0);
        assert_near(screen_of(&space, "", root_c), canvas().center(), 1e-3);
        // A small vault's root fits to exactly 90%.
        let small = ab_view(Some(0.0));
        let mut space = Space::default();
        assert!(space.navigate_now(&small, NavigationTarget::new(NavigationKind::Folder, "")));
        space.prepare(&small, canvas(), 0.0);
        let b = space.frames.get("").unwrap().bounds;
        let w = b.w * space.ppl("") / canvas().width() as f64;
        let h = b.h * space.ppl("") / canvas().height() as f64;
        assert!((w.max(h) - 0.9).abs() < 1e-6, "{w} {h}");
    }

    #[test]
    fn camera_small_card_target_zooms_its_folder_to_one_px_per_unit() {
        let view = nested_view();
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        space.camera = Camera {
            focus: String::new(),
            center: DVec2::ZERO,
            zoom: 0.05,
        };
        assert!(space.navigate_now(&view, note_target("A/B/C/Gamma.md")));
        space.prepare(&view, canvas(), 0.0);
        assert!((space.ppl("A/B/C") - 1.0).abs() < 1e-9, "{}", space.ppl("A/B/C"));

        // Gamma already 300 px tall: the zoom stays.
        space.camera = Camera {
            focus: "A/B/C".into(),
            center: DVec2::ZERO,
            zoom: 2.0,
        };
        assert!(space.navigate_now(&view, note_target("A/B/C/Gamma.md")));
        space.prepare(&view, canvas(), 0.0);
        assert!((space.ppl("A/B/C") - 2.0).abs() < 1e-9, "{}", space.ppl("A/B/C"));
        let gamma = space.card_screen_rect("A/B/C/Gamma.md").unwrap();
        assert!((gamma.height() - 300.0).abs() < 1e-2);
        assert_near(gamma.center(), canvas().center(), 1e-3);
    }

    #[test]
    fn navigation_centers_valid_targets_and_ignores_stale_snapshot_keys() {
        let view = nested_view();
        let mut space = Space::default();
        // Keys are matched case-insensitively.
        assert!(space.navigate_now(&view, note_target("A/ALPHA.MD")));
        space.prepare(&view, canvas(), 0.0);
        let alpha = space.card_screen_rect("A/Alpha.md").unwrap();
        assert_near(alpha.center(), canvas().center(), 1e-3);

        let camera = space.camera.clone();
        let selection = space.selection().cloned();
        assert!(!space.navigate_now(&view, note_target("A/Missing.md")));
        assert!(!space.navigate(&view, NavigationTarget::new(NavigationKind::Folder, "Nowhere")));
        space.prepare(&view, canvas(), 0.0);
        assert_eq!(space.camera, camera);
        assert_eq!(space.selection().cloned(), selection);
        assert_eq!(space.card_screen_rect("A/Alpha.md"), Some(alpha));
    }

    #[test]
    fn camera_fly_takes_point_three_seconds_and_input_cancels_it() {
        let view = nested_view();
        let index = index_of(&view);
        let alpha = center_of(index.notes["A/Alpha.md"].placed);
        let beta = center_of(index.notes["A/Beta.md"].placed);
        let mut space = Space::default();
        assert!(space.navigate(&view, note_target("A/Alpha.md")));
        space.prepare(&view, canvas(), 0.0);
        let start = screen_of(&space, "A", alpha);
        let to_go = (start - canvas().center()).length();
        assert!(to_go > 10.0, "Alpha starts at {start:?}");
        space.prepare(&view, canvas(), 0.15);
        let mid = (screen_of(&space, "A", alpha) - canvas().center()).length();
        assert!(mid > 1e-3 && mid < to_go - 1e-3, "{mid} of {to_go}");
        space.prepare(&view, canvas(), 0.31);
        assert_near(screen_of(&space, "A", alpha), canvas().center(), 1e-3);
        assert!(space.fly.is_none());

        // Input stops a running fly where it is.
        assert!(space.navigate(&view, note_target("A/Beta.md")));
        space.prepare(&view, canvas(), 1.0);
        space.prepare(&view, canvas(), 1.1);
        space.apply_view_input(ViewInput::PanBy(egui::vec2(5.0, 0.0)));
        space.prepare(&view, canvas(), 1.1);
        let stopped = screen_of(&space, "A", beta);
        assert!((stopped - canvas().center()).length() > 1.0, "{stopped:?}");
        space.prepare(&view, canvas(), 1.5);
        assert_near(screen_of(&space, "A", beta), stopped, 1e-3);
    }

    #[test]
    fn camera_selection_survives_a_moved_note_without_moving_the_camera() {
        let before = ab_view(Some(0.0));
        let mut space = Space::default();
        assert!(space.navigate_now(&before, note_target("A/Alpha.md")));
        space.prepare(&before, canvas(), 0.0);
        let points = [DVec2::ZERO, DVec2::new(300.0, 0.0), DVec2::new(-120.0, 75.0)];
        let seen: Vec<_> = points.iter().map(|p| screen_of(&space, "A", *p)).collect();

        let moved = ab_view(Some(900.0));
        space.prepare(&moved, canvas(), 0.1);
        assert_eq!(space.selection(), Some(&Selection::Card("A/Alpha.md".into())));
        for (p, s) in points.iter().zip(&seen) {
            assert_near(screen_of(&space, "A", *p), *s, 1e-3);
        }
    }

    #[test]
    fn camera_selection_clears_when_the_target_is_deleted() {
        let with = ab_view(Some(0.0));
        let mut space = Space::default();
        assert!(space.navigate_now(&with, note_target("A/Alpha.md")));
        space.prepare(&with, canvas(), 0.0);
        assert!(space.selection().is_some());
        space.prepare(&ab_view(None), canvas(), 0.1);
        assert_eq!(space.selection(), None);
        space.prepare(&ab_view(Some(0.0)), canvas(), 0.2);
        assert_eq!(space.selection(), None);

        // A selected folder that goes away clears too.
        let view = nested_view();
        assert!(space.navigate_now(&view, NavigationTarget::new(NavigationKind::Folder, "A")));
        space.prepare(&view, canvas(), 0.3);
        assert_eq!(space.selection(), Some(&Selection::Folder("A".into())));
        let snapshot = view.snapshot.as_ref().unwrap();
        let mut index = (*snapshot.index).clone();
        index.folders.retain(|rel, _| !rel.starts_with('A'));
        index.notes.retain(|rel, _| !rel.starts_with("A/"));
        let gone = VaultView {
            status: VaultStatus::Ready,
            snapshot: Some(VaultSnapshot {
                root: snapshot.root.clone(),
                index: Arc::new(index),
            }),
        };
        space.prepare(&gone, canvas(), 0.4);
        assert_eq!(space.selection(), None);
    }

    #[test]
    fn camera_vault_switch_resets_camera_and_selection() {
        let view = ab_view(Some(0.0));
        let mut space = Space::default();
        assert!(space.navigate_now(&view, note_target("A/Beta.md")));
        space.prepare(&view, canvas(), 0.0);
        assert!(space.selection().is_some());
        let snapshot = view.snapshot.as_ref().unwrap();
        let other = VaultView {
            status: VaultStatus::Ready,
            snapshot: Some(VaultSnapshot {
                root: "/another-vault".into(),
                index: Arc::new((*snapshot.index).clone()),
            }),
        };
        // A navigation queued for the old vault does not carry over either.
        assert!(space.navigate(&view, note_target("A/Alpha.md")));
        space.prepare(&other, canvas(), 0.1);
        assert_eq!(space.selection(), None);
        assert!(space.fly.is_none() && space.pending.is_none());
        // The default camera's picture: root origin at the centre, 1 px per unit.
        assert_near(screen_of(&space, "", DVec2::ZERO), canvas().center(), 1e-3);
        assert!((space.ppl("") - 1.0).abs() < 1e-9);
    }

    #[test]
    fn camera_bad_layout_values_never_reach_the_painter() {
        let view = view_of(
            &[],
            vec![
                ("far.md", "---\nx: 1.0e300\ny: 0\n---\nFar away.\n"),
                ("neg.md", "---\nx: 0\ny: 0\nw: -5\n---\nNegative width.\n"),
            ],
        );
        let mut space = Space::default();
        let shapes = paint(&mut space, &view, canvas(), 0.0);
        assert!(!shapes.is_empty());
        for shape in &shapes {
            let r = shape.visual_bounding_rect();
            if r != egui::Rect::NOTHING {
                assert!(r.is_finite(), "{shape:?}");
            }
        }
        let neg = space.card_screen_rect("neg.md").expect("neg is drawn");
        assert!((neg.width() as f64 / space.ppl("") - 230.0).abs() < 1e-3);
        assert_eq!(space.card_screen_rect("far.md"), None);
        // Navigating to the far card still leaves finite shapes.
        assert!(space.navigate_now(&view, note_target("far.md")));
        for shape in paint(&mut space, &view, canvas(), 0.1) {
            let r = shape.visual_bounding_rect();
            if r != egui::Rect::NOTHING {
                assert!(r.is_finite(), "{shape:?}");
            }
        }
    }

    // ---- Silent research (04-01) ----

    const GRAPHS: &str = "Force directed graph drawing places graph nodes with spring forces. \
        Graph layout algorithms balance spring forces against node repulsion.\n";

    /// 2026-10-22T12:00:00Z.
    const RESEARCH_T0: i64 = 1_792_670_400_000;

    /// Syncs and polls `research` against the host's view until a batch
    /// arrives (5 s deadline).
    fn wait_batch(
        research: &mut crate::research_host::ResearchHost,
        host: &VaultHost,
    ) -> (VaultView, ResearchBatch) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let view = host.view();
            research.sync(&view);
            if let Some(batch) = research.poll().into_iter().next() {
                return (view, batch);
            }
            assert!(std::time::Instant::now() < deadline, "no research batch arrived");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    /// Opens `rel` of folder A for editing at one px per local unit.
    fn edit_in_a(space: &mut Space, view: &VaultView, rel: &str) {
        space.prepare(view, canvas(), 0.0);
        let index = index_of(view);
        let center = center_of(placed_rect(&space.memo, &index.notes[rel]));
        at_a(space, view, center);
        let body = body_of(space, rel);
        space.apply_gesture(view, Gesture::DoubleClick { pos: body.center() }, 0.0);
        assert_eq!(space.editing(), Some(rel));
    }

    #[test]
    fn a_saved_edit_brings_source_cards_end_to_end() {
        use crate::research_host::test_support::{RouteHttp, fake_host, keyless};
        use tapestry_research::FakeClock;

        let (root, host, view) = host_on_copy("research-tracer");
        let clock = Arc::new(FakeClock::new(RESEARCH_T0, 0));
        let mut research = fake_host(clock.clone(), RouteHttp::good(), keyless);
        research.sync(&view);
        let mut space = Space::default();
        edit_in_a(&mut space, &view, "A/Alpha.md");
        let before: Vec<String> = index_of(&view).notes.keys().cloned().collect();
        let t = 1.0;
        let editor = space.editor.as_mut().unwrap();
        editor.text = GRAPHS.into();
        editor.edited(t);
        space.prepare(&view, canvas(), t + 0.5);
        assert_eq!(space.outbox.len(), 1, "the autosave");
        pump_ok(&mut space, &host);
        let path = root.join("A/Alpha.md");
        let saved_text = read(&path);
        assert!(saved_text.contains("spring forces"));
        let undo_len = space.undo.undo_len();
        let selection = space.selection().cloned();
        let camera = space.camera.clone();

        let saved = space.take_saved();
        assert_eq!(saved, vec![("A/Alpha.md".to_owned(), saved_text.clone())]);
        for (rel, body) in saved {
            research.edited(rel, body);
        }
        clock.advance(3000);
        let (view, batch) = wait_batch(&mut research, &host);
        assert_eq!(batch.prompting_rel, "A/Alpha.md");
        space.queue_research(&view, batch, t + 2.0);
        let report = pump_ok(&mut space, &host);
        assert!(!report.outcomes.is_empty());

        let view = wait_snapshot(&host, |v| {
            v.snapshot.as_ref().is_some_and(|s| {
                s.index
                    .notes
                    .keys()
                    .any(|rel| rel.starts_with("A/") && !before.contains(rel))
            })
        });
        let index = index_of(&view);
        let new: Vec<&String> = index
            .notes
            .keys()
            .filter(|rel| !before.contains(rel))
            .collect();
        assert!((1..=3).contains(&new.len()), "{new:?}");
        for rel in &new {
            assert_eq!(index.notes[*rel].folder, "A", "{rel} is in Alpha's folder");
            let meta = tapestry_source_meta::read(&read(&root.join(rel))).expect("a source card");
            assert!(meta.suggested, "{rel}");
            assert_eq!(meta.prompted_by, "A/Alpha.md");
        }
        assert_eq!(read(&path), saved_text, "the typed note is untouched");

        // Quiet arrival: nothing moved, nothing announced, still editing.
        space.prepare(&view, canvas(), t + 2.1);
        assert_eq!(space.undo.undo_len(), undo_len, "research is not undoable");
        assert_eq!(space.selection().cloned(), selection);
        assert_eq!(space.camera, camera);
        assert_eq!(space.fly, None);
        assert_eq!(space.notice, None);
        assert_eq!(space.editing(), Some("A/Alpha.md"));
        assert_eq!(space.editor.as_ref().unwrap().text, GRAPHS);
        drop(research);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn saved_bodies_feed_research() {
        let (root, host, view) = host_on_copy("research-saved");
        let mut space = Space::default();
        edit_in_a(&mut space, &view, "A/Beta.md");
        // Three keystrokes closer together than the autosave pause.
        for (i, t) in [1.0, 1.2, 1.4].into_iter().enumerate() {
            let editor = space.editor.as_mut().unwrap();
            editor.text = format!("Beta keystroke {i}.\n");
            editor.edited(t);
            space.prepare(&view, canvas(), t + 0.1);
            assert!(space.outbox.is_empty(), "no save while typing");
            assert!(space.take_saved().is_empty());
        }
        space.prepare(&view, canvas(), 1.9);
        assert_eq!(space.outbox.len(), 1);
        let report = pump_ok(&mut space, &host);
        let reported = report
            .outcomes
            .iter()
            .flat_map(|o| &o.files)
            .find(|f| f.rel == "A/Beta.md")
            .and_then(|f| f.after.clone())
            .expect("the Store reports the file");
        assert_eq!(reported, read(&root.join("A/Beta.md")));
        assert_eq!(space.take_saved(), vec![("A/Beta.md".to_owned(), reported)]);
        assert!(space.take_saved().is_empty(), "take_saved empties the list");

        // A failed save gives nothing.
        let editor = space.editor.as_mut().unwrap();
        editor.text = "Beta, once more.\n".into();
        editor.edited(2.0);
        space.prepare(&view, canvas(), 2.5);
        assert_eq!(space.outbox.len(), 1);
        let tickets = send_fake(&mut space);
        space.on_report(&failed(tickets[0], WriteFailureKind::Failed));
        assert!(space.take_saved().is_empty(), "a failed save is not researched");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// A source card for `url`, as research writes it, at `rel`.
    fn source_card(rel: &str, url: &str) -> VaultCmd {
        let meta = tapestry_source_meta::SourceMeta {
            provider: "wikipedia".into(),
            url: url.into(),
            doi: None,
            openalex: None,
            arxiv: None,
            referenced_works: Vec::new(),
            query: "graph drawing".into(),
            found: "2026-10-22T12:00:00Z".into(),
            prompted_by: "A/Alpha.md".into(),
            suggested: true,
        };
        let rect = layout::Rect { x: 300.0, y: 300.0, w: 230.0, h: 240.0 };
        let body = tapestry_source_meta::render(&meta, "A source", "What it says.", Some(rect));
        VaultCmd::CreateNote { rel: rel.into(), body }
    }

    fn key_of(url: &str) -> String {
        let VaultCmd::CreateNote { body, .. } = source_card("A/x.md", url) else {
            unreachable!()
        };
        tapestry_source_meta::source_key(&tapestry_source_meta::read(&body).unwrap())
    }

    /// Folder A with Alpha, Beta and a known source card, rooted at a fresh
    /// temp folder (so it can hold a dismissed ledger).
    fn research_view(label: &str) -> (PathBuf, VaultView) {
        let root = std::env::temp_dir().join(format!(
            "tapestry-{label}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let VaultCmd::CreateNote { body: known, .. } = source_card("A/Known.md", "https://known.example")
        else {
            unreachable!()
        };
        let base = view_of(
            &["A"],
            vec![
                ("A/Alpha.md", "---\nx: 0\ny: 0\n---\nAlpha\n"),
                ("A/Beta.md", "---\nx: 300\ny: 0\n---\nBeta\n"),
                ("A/Known.md", known.as_str()),
            ],
        );
        let index = base.snapshot.unwrap().index;
        let view = VaultView {
            status: VaultStatus::Ready,
            snapshot: Some(VaultSnapshot { root: root.clone(), index }),
        };
        (root, view)
    }

    fn batch(cmds: Vec<VaultCmd>) -> ResearchBatch {
        ResearchBatch { prompting_rel: "A/Alpha.md".into(), cmds }
    }

    fn rels(cmds: &[VaultCmd]) -> Vec<String> {
        cmds.iter()
            .map(|c| match c {
                VaultCmd::CreateNote { rel, .. } => rel.clone(),
                other => format!("{other:?}"),
            })
            .collect()
    }

    #[test]
    fn research_dupes_dropped() {
        let (root, view) = research_view("research-dupes");
        tapestry_research::dismissed::append(&root, &key_of("https://dismissed.example")).unwrap();
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);

        // Two batches in one frame sharing a source key: only the first card.
        space.queue_research(&view, batch(vec![source_card("A/One.md", "https://one.example")]), 1.0);
        space.queue_research(&view, batch(vec![source_card("A/Two.md", "https://one.example")]), 1.0);
        assert_eq!(space.outbox.len(), 1, "the second batch was left empty and not sent");
        assert_eq!(rels(&space.outbox[0].request.cmds), ["A/One.md"]);
        assert_eq!(
            space.outbox[0].request.kind,
            WriteKind::Research { prompting_rel: "A/Alpha.md".into() }
        );
        // In flight counts too.
        send_fake(&mut space);
        space.queue_research(&view, batch(vec![source_card("A/Three.md", "https://one.example")]), 1.0);
        assert!(space.outbox.is_empty(), "a key in flight");

        // Already a card, dismissed, an existing rel (any case), or a repeat
        // within the batch.
        let mixed = vec![
            source_card("A/Four.md", "https://known.example"),
            source_card("A/Five.md", "https://dismissed.example"),
            source_card("a/beta.md", "https://beta.example"),
            source_card("A/Six.md", "https://six.example"),
            source_card("A/Seven.md", "https://six.example"),
        ];
        space.queue_research(&view, batch(mixed), 1.0);
        assert_eq!(space.outbox.len(), 1);
        assert_eq!(rels(&space.outbox[0].request.cmds), ["A/Six.md"]);
        space.outbox.clear();

        // A batch with nothing new is not sent at all.
        space.queue_research(&view, batch(vec![source_card("A/Eight.md", "https://known.example")]), 1.0);
        space.queue_research(&view, batch(Vec::new()), 1.0);
        assert!(space.outbox.is_empty());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// WR-05: a batch reads no file on the UI thread; the ledger is read on
    /// the first batch and again only after a Dismiss (or its undo or redo)
    /// settles.
    #[test]
    fn research_reads_the_ledger_once_until_a_dismiss_settles() {
        let (root, view) = research_view("research-ledger-cache");
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        space.queue_research(&view, batch(vec![source_card("A/One.md", "https://one.example")]), 1.0);
        assert!(space.dismissed.is_some());
        space.outbox.clear();
        tapestry_research::dismissed::append(&root, &key_of("https://two.example")).unwrap();
        space.queue_research(&view, batch(vec![source_card("A/Two.md", "https://two.example")]), 1.0);
        assert_eq!(space.outbox.len(), 1, "the ledger is not read again per batch");
        space.outbox.clear();
        let dismiss = WriteRequest { kind: WriteKind::Edit(Op::DismissSource), cmds: Vec::new() };
        space.settle(Sent::new(dismiss), &[], None);
        assert!(space.dismissed.is_none());
        space.queue_research(&view, batch(vec![source_card("A/Two.md", "https://two.example")]), 1.0);
        assert!(space.outbox.is_empty(), "read again after the dismiss settled");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn research_batches_only_create_notes() {
        let (root, view) = research_view("research-only-create");
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        let VaultCmd::CreateNote { body: card_body, .. } = source_card("A/x.md", "https://alpha.example")
        else {
            unreachable!()
        };
        let cmds = vec![
            VaultCmd::SetLayout {
                rel: "A/Beta.md".into(),
                patch: tapestry_vault::LayoutPatch { x: Some(900.0), ..Default::default() },
            },
            VaultCmd::WriteBody { rel: "A/Alpha.md".into(), body: "Overwritten.\n".into(), base_hash: 0 },
            VaultCmd::CreateNote { rel: "A/Alpha.md".into(), body: card_body },
            VaultCmd::CreateNote { rel: "A/Plain.md".into(), body: "Not a source card.\n".into() },
        ];
        space.queue_research(&view, batch(cmds), 1.0);
        assert!(space.outbox.is_empty(), "nothing but fresh source cards goes out");
        let cmds = vec![
            VaultCmd::WriteBody { rel: "A/Alpha.md".into(), body: "Overwritten.\n".into(), base_hash: 0 },
            source_card("A/Fresh.md", "https://fresh.example"),
        ];
        space.queue_research(&view, batch(cmds), 1.0);
        assert_eq!(space.outbox.len(), 1);
        assert_eq!(rels(&space.outbox[0].request.cmds), ["A/Fresh.md"]);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn research_batch_failure_shows_the_notice_once() {
        let (root, view) = research_view("research-failure");
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        space.queue_research(&view, batch(vec![source_card("A/One.md", "https://one.example")]), 2.0);
        let tickets = send_fake(&mut space);
        let report = failed(tickets[0], WriteFailureKind::Failed);
        space.on_report(&report);
        let notice = space.notice.clone().expect("the error notice");
        assert_eq!(notice.text, notice::COPY_RESEARCH_FAILED);
        assert_eq!(notice.kind, notice::NoticeKind::Error);
        assert_eq!(space.undo.undo_len(), 0, "research is never an undo entry");
        assert!(space.outbox.is_empty() && space.in_flight.is_empty(), "never re-sent");
        // The same report again changes nothing.
        space.notice = None;
        space.on_report(&report);
        assert_eq!(space.notice, None, "shown once");

        // Exists is silent.
        space.queue_research(&view, batch(vec![source_card("A/Two.md", "https://two.example")]), 3.0);
        let tickets = send_fake(&mut space);
        space.on_report(&failed(tickets[0], WriteFailureKind::Exists));
        assert_eq!(space.notice, None);
        assert_eq!(space.undo.undo_len(), 0);
        assert!(space.outbox.is_empty() && space.in_flight.is_empty());
        assert_eq!(space.research_found(), None);
        // The next batch proceeds normally.
        space.queue_research(&view, batch(vec![source_card("A/Three.md", "https://three.example")]), 4.0);
        assert_eq!(space.outbox.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// WR-06: a name collision on the first card leaves the others to land.
    #[test]
    fn a_research_collision_does_not_drop_the_rest_of_the_batch() {
        let (root, host, view) = research_host("research-collision");
        let mut space = sources_at(&view, 1.0);
        let taken = "Topic/Taken.md";
        std::fs::write(root.join(taken), "Typed just now.\n").unwrap();
        let cmds = vec![
            source_card(taken, "https://taken.example"),
            source_card("Topic/Second.md", "https://second.example"),
            source_card("Topic/Third.md", "https://third.example"),
        ];
        let batch = ResearchBatch { prompting_rel: OWN.into(), cmds };
        space.queue_research(&view, batch, 2.0);
        assert_eq!(space.outbox.len(), 3, "one job per card");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        let mut reports = Vec::new();
        while reports.len() < 3 {
            reports.extend(space.pump(&host));
            assert!(std::time::Instant::now() < deadline, "{reports:?}");
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert!(matches!(&reports[0].failure, Some(f) if f.kind == WriteFailureKind::Exists), "{reports:?}");
        assert_eq!(read(&root.join(taken)), "Typed just now.\n");
        assert!(root.join("Topic/Second.md").exists() && root.join("Topic/Third.md").exists());
        assert_eq!(space.research_found().map(|(n, _)| n), Some(2));
        assert_eq!(space.notice, None, "a collision is quiet");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn research_batch_counts_found_cards() {
        let (root, view) = research_view("research-found");
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        let cmds = vec![
            source_card("A/One.md", "https://one.example"),
            source_card("A/Two.md", "https://two.example"),
        ];
        space.queue_research(&view, batch(cmds), 5.0);
        let tickets = send_fake(&mut space);
        assert_eq!(tickets.len(), 2, "one job per card");
        let created = |rel: &str| Outcome {
            written: vec![rel.into()],
            files: vec![tapestry_vault::FileChange {
                rel: rel.into(),
                before: None,
                after: Some("x".into()),
            }],
            ..Outcome::default()
        };
        for (ticket, rel) in tickets.iter().zip(["A/One.md", "A/Two.md"]) {
            space.on_report(&WriteReport { ticket: *ticket, outcomes: vec![created(rel)], failure: None });
        }
        assert_eq!(space.research_found(), Some((2, 5.0)), "the batch's cards add up");
        assert_eq!(space.notice, None, "arrival is quiet");
        assert_eq!(space.undo.undo_len(), 0);

        // A report that created nothing leaves the count as it was.
        space.queue_research(&view, batch(vec![source_card("A/Three.md", "https://three.example")]), 6.0);
        let tickets = send_fake(&mut space);
        space.on_report(&WriteReport {
            ticket: tickets[0],
            outcomes: vec![Outcome::default()],
            failure: None,
        });
        assert_eq!(space.research_found(), Some((2, 5.0)));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_stalled_provider_never_stalls_a_frame() {
        use crate::research_host::test_support::{RouteHttp, fake_host, keyless};
        use tapestry_research::{FakeClock, ResearchStatus};

        let (root, host, view) = host_on_copy("research-stalled");
        let clock = Arc::new(FakeClock::new(RESEARCH_T0, 0));
        let mut research = fake_host(clock.clone(), RouteHttp::stalled(), keyless);
        research.sync(&view);
        research.edited("A/Alpha.md".into(), GRAPHS.into());
        clock.advance(3000);
        let mut space = Space::default();
        at_a(&mut space, &view, DVec2::new(415.0, 75.0));
        let beta_path = root.join("A/Beta.md");
        let beta0 = read(&beta_path);
        let from = space.card_screen_rect("A/Beta.md").expect("Beta is drawn").center();
        let by = egui::vec2(120.0, 40.0);

        let mut h = Headless::new();
        let mut reports = Vec::new();
        let mut slowest = std::time::Duration::ZERO;
        for i in 0..200 {
            let started = std::time::Instant::now();
            let now = i as f64 * 0.016;
            // Press, hold a fifth of a second (14 frames), then drag.
            let events = match i {
                50 => pointer(from, Some(true)),
                65..=73 => pointer(from + by * ((i - 64) as f32 / 10.0), None),
                74 => {
                    let mut e = pointer(from + by, None);
                    e.extend(pointer(from + by, Some(false)));
                    e
                }
                _ => Vec::new(),
            };
            let view = host.view();
            h.frame(&mut space, &view, canvas(), now, events);
            research.sync(&view);
            for batch in research.poll() {
                space.queue_research(&view, batch, now);
            }
            for (rel, body) in space.take_saved() {
                research.edited(rel, body);
            }
            reports.extend(space.pump(&host));
            let took = started.elapsed();
            if i >= 2 {
                slowest = slowest.max(took);
                assert!(took < std::time::Duration::from_millis(100), "frame {i} took {took:?}");
            }
        }
        eprintln!("slowest stalled-provider frame: {slowest:?}");
        assert_eq!(research.status(), Some(&ResearchStatus::Searching));
        if reports.is_empty() {
            reports.push(pump_until_report(&mut space, &host));
        }
        assert!(reports.iter().all(|r| r.failure.is_none()), "{reports:?}");
        let beta1 = read(&beta_path);
        assert_ne!(beta1, beta0, "the drag was written");
        assert!(!beta1.contains("x: 300\n"), "Beta's x changed on disk: {beta1}");
        assert!(!beta1.contains("y: 0\n"), "Beta's y changed on disk: {beta1}");
        drop(research);
        let _ = std::fs::remove_dir_all(&root);
    }

    // ---- 04-04: source cards on the canvas ----

    const SPRING: &str = "Topic/Spring embedder.md";
    const FORCE: &str = "Topic/Force-directed graph drawing.md";
    const OWN: &str = "Topic/Graphs.md";

    /// The research fixture with Topic centred on its four cards at `zoom`
    /// px per Topic-local unit.
    fn sources_at(view: &VaultView, zoom: f64) -> Space {
        let mut space = Space::default();
        space.prepare(view, canvas(), 0.0);
        space.camera = Camera::centered_on(&space.frames, "Topic", DVec2::new(375.0, 255.0), zoom);
        space.prepare(view, canvas(), 0.0);
        assert!((space.ppl("Topic") - zoom).abs() < 1e-9);
        space
    }

    /// The distance from `p` to the outline of `rect` rounded by `radius`.
    fn rounded_distance(p: egui::Pos2, rect: egui::Rect, radius: f32) -> f32 {
        let c = rect.center();
        let half = rect.size() / 2.0 - egui::vec2(radius, radius);
        let q = egui::vec2((p.x - c.x).abs() - half.x, (p.y - c.y).abs() - half.y);
        let outside = egui::vec2(q.x.max(0.0), q.y.max(0.0)).length();
        (outside + q.x.max(q.y).min(0.0) - radius).abs()
    }

    fn card_radius(ppl: f32) -> f32 {
        (12.0 * ppl).clamp(2.0, 14.0)
    }

    /// Dashes of `stroke` lying within 2 px of `card`'s rounded outline.
    fn outline_dashes(shapes: &[egui::epaint::Shape], card: egui::Rect, ppl: f32, stroke: egui::Stroke) -> usize {
        let outline = card.shrink(stroke.width / 2.0);
        shapes
            .iter()
            .filter(|s| match s {
                egui::epaint::Shape::LineSegment { points, stroke: st } => {
                    *st == stroke
                        && points.iter().all(|p| rounded_distance(*p, outline, card_radius(ppl)) < 2.0)
                }
                _ => false,
            })
            .count()
    }

    fn has_solid_stroke(shapes: &[egui::epaint::Shape], card: egui::Rect) -> bool {
        shapes
            .iter()
            .any(|s| matches!(s, egui::epaint::Shape::Rect(r) if r.rect == card && r.stroke.width > 0.0))
    }

    /// Text shapes reading exactly `text`, with their screen rect and colour.
    fn texts_of(shapes: &[egui::epaint::Shape], text: &str) -> Vec<(egui::Rect, Color32)> {
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::epaint::Shape::Text(t) if t.galley.text() == text => Some((
                    egui::Rect::from_min_size(t.pos, t.galley.size()),
                    t.galley.job.sections[0].format.color,
                )),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn suggested_card_paints_dashed_with_a_footer() {
        let view = test_support::research_view();
        let mut space = sources_at(&view, 1.0);
        let shapes = paint(&mut space, &view, canvas(), 0.0);
        let card = space.card_screen_rect(SPRING).unwrap();
        let ppl = space.ppl("Topic") as f32;
        let dashes = outline_dashes(&shapes, card, ppl, egui::Stroke::new(1.2, crate::MUTED));
        assert!(dashes >= 20, "{dashes} dashes on the outline");
        assert!(!has_solid_stroke(&shapes, card), "no solid stroke on a suggested card");
        // The footer row: Suggested on the left, Keep and Dismiss on the right,
        // inside the card's bottom 33 local units above the padding.
        let row = egui::Rect::from_min_max(
            egui::pos2(card.min.x, card.max.y - (12.0 + 33.0) * ppl),
            egui::pos2(card.max.x, card.max.y - 12.0 * ppl),
        );
        let mut top = f32::INFINITY;
        for (text, color) in [("Suggested", crate::FAINT), ("Keep", crate::INK), ("Dismiss", crate::MUTED)] {
            let found = texts_of(&shapes, text);
            let Some(&(rect, c)) = found.iter().find(|(r, _)| card.contains_rect(*r)) else {
                panic!("{text} is not drawn in the card: {found:?}");
            };
            assert_eq!(c, color, "{text}");
            assert!(row.expand(0.5).contains_rect(rect), "{text} at {rect:?}, not in {row:?}");
            top = top.min(rect.min.y);
        }
        let inside = |text| texts_of(&shapes, text).into_iter().find(|(r, _)| card.contains_rect(*r)).unwrap().0;
        let (keep, dismiss) = (inside("Keep"), inside("Dismiss"));
        assert!(keep.max.x < dismiss.min.x && (card.max.x - 12.0 * ppl - dismiss.max.x).abs() < 0.5);
        // The RULE_LINE hairline lies above them, inset 12.
        let hairline = shapes.iter().any(|s| match s {
            egui::epaint::Shape::LineSegment { points, stroke } => {
                *stroke == egui::Stroke::new(1.0, crate::RULE_LINE)
                    && points[0].y == points[1].y
                    && points[0].y < top
                    && points[0].y > card.max.y - (12.0 + 33.0) * ppl
                    && (points[0].x - (card.min.x + 12.0 * ppl)).abs() < 0.5
                    && (points[1].x - (card.max.x - 12.0 * ppl)).abs() < 0.5
            }
            _ => false,
        });
        assert!(hairline, "the footer hairline");
        let footer = &space.footers[SPRING];
        assert_eq!(footer.buttons.len(), 2);
        // The user's own note keeps its solid Phase 3 stroke.
        let graphs = space.card_screen_rect(OWN).unwrap();
        assert!(shapes.iter().any(|s| matches!(s, egui::epaint::Shape::Rect(r)
            if r.rect == graphs && r.stroke == egui::Stroke::new(1.2, crate::MUTED))));
        assert_eq!(outline_dashes(&shapes, graphs, ppl, egui::Stroke::new(1.2, crate::MUTED)), 0);
        assert!(!space.footers.contains_key(OWN));
    }

    /// Texts drawn inside `card`.
    fn texts_in(shapes: &[egui::epaint::Shape], card: egui::Rect) -> Vec<(String, Color32)> {
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::epaint::Shape::Text(t)
                    if card.contains_rect(egui::Rect::from_min_size(t.pos, t.galley.size())) =>
                {
                    Some((t.galley.text().to_owned(), t.galley.job.sections[0].format.color))
                }
                _ => None,
            })
            .collect()
    }

    #[test]
    fn kept_card_paints_solid_with_provider_and_date() {
        let view = test_support::research_view();
        let mut space = sources_at(&view, 1.0);
        let shapes = paint(&mut space, &view, canvas(), 0.0);
        let card = space.card_screen_rect(FORCE).unwrap();
        assert!(shapes.iter().any(|s| matches!(s, egui::epaint::Shape::Rect(r)
            if r.rect == card && r.stroke == egui::Stroke::new(1.2, crate::MUTED))));
        assert_eq!(outline_dashes(&shapes, card, 1.0, egui::Stroke::new(1.2, crate::MUTED)), 0);
        let texts = texts_in(&shapes, card);
        let has = |text: &str, color| texts.iter().any(|(t, c)| t == text && *c == color);
        assert!(has("OpenAlex · Oct 22", crate::FAINT), "{texts:?}");
        assert!(has("Open link", crate::MUTED), "{texts:?}");
        assert!(!texts.iter().any(|(t, _)| t == "Keep" || t == "Dismiss" || t == "Suggested"), "{texts:?}");
        let buttons: Vec<_> = space.footers[FORCE].buttons.iter().map(|(b, _)| *b).collect();
        assert_eq!(buttons, [sources::FooterButton::OpenLink]);
    }

    #[test]
    fn footer_text_shows_the_provenance_tooltip() {
        let view = test_support::research_view();
        let mut space = sources_at(&view, 1.0);
        paint(&mut space, &view, canvas(), 0.0);
        let label = space.footers[FORCE].label;
        let lines = space.provenance_tooltip(label.center()).expect("the tooltip");
        assert_eq!(lines[0], "Found by OpenAlex");
        assert_eq!(lines[2], "For: Graphs");
        assert!(space.provenance_tooltip(space.card_screen_rect(FORCE).unwrap().center()).is_none());
    }

    #[test]
    fn footer_follows_the_text_floor_and_button_size() {
        let view = test_support::research_view();
        for (zoom, text, buttons) in [(0.45, false, false), (0.6, true, false), (1.0, true, true)] {
            let q = cards::quantize_pt(cards::LABEL_PT * zoom as f32);
            match (text, buttons) {
                (false, _) => assert!(q.is_none(), "{zoom}"),
                (true, false) => assert!(q.is_some_and(|q| q < 9.0), "{zoom}"),
                (true, true) => assert!(q.is_some_and(|q| q >= 9.0), "{zoom}"),
            }
            let mut space = sources_at(&view, zoom);
            let shapes = paint(&mut space, &view, canvas(), 0.0);
            let d = space.items.iter().find(|d| d.item == Item::Card { rel: SPRING.into() }).unwrap();
            assert_eq!(d.lod, pick::Lod::Full, "{zoom}");
            let texts = texts_in(&shapes, d.rect);
            let shown = |t: &str| texts.iter().any(|(s, _)| s == t);
            assert_eq!(shown("Suggested"), text, "{zoom}: {texts:?}");
            assert_eq!(shown("Keep") || shown("Dismiss"), buttons, "{zoom}: {texts:?}");
            match space.footers.get(SPRING) {
                None => assert!(!text, "{zoom}"),
                Some(footer) => {
                    assert!(text, "{zoom}");
                    assert_eq!(footer.buttons.len(), if buttons { 2 } else { 0 }, "{zoom}");
                }
            }
            if text {
                let label = space.footers[SPRING].label;
                let body_end = d.rect.max.y - (12.0 + 33.0) * zoom as f32;
                assert!(label.min.y >= body_end, "{zoom}: the footer stays below the body");
            }
        }
    }

    #[test]
    fn suggested_cards_stay_quiet_at_every_lod() {
        let view = test_support::research_view();
        // Title LOD: dashed 1.2 MUTED, no solid stroke.
        let mut space = sources_at(&view, 0.1);
        let shapes = paint(&mut space, &view, canvas(), 0.0);
        let d = space.items.iter().find(|d| d.item == Item::Card { rel: SPRING.into() }).unwrap().clone();
        assert_eq!(d.lod, pick::Lod::Title);
        let dashes = outline_dashes(&shapes, d.rect, 0.1, egui::Stroke::new(1.2, crate::MUTED));
        assert!(dashes >= 5, "{dashes}");
        assert!(!has_solid_stroke(&shapes, d.rect));
        let kept = space.card_screen_rect(FORCE).unwrap();
        assert!(has_solid_stroke(&shapes, kept));
        // Block LOD: a 1 px FAINT outline with no fill; the kept card a
        // filled FAINT block.
        let mut space = sources_at(&view, 0.02);
        let shapes = paint(&mut space, &view, canvas(), 0.0);
        let block = |rel: &str| {
            let d = space.items.iter().find(|d| d.item == Item::Card { rel: rel.into() }).unwrap();
            assert_eq!(d.lod, pick::Lod::Block);
            let center = d.rect.center();
            shapes
                .iter()
                .filter_map(|s| match s {
                    egui::epaint::Shape::Rect(r) if r.rect.center() == center && r.rect.width() < 8.0 => {
                        Some(r.clone())
                    }
                    _ => None,
                })
                .collect::<Vec<_>>()
        };
        let suggested = block(SPRING);
        assert_eq!(suggested.len(), 1, "{suggested:?}");
        let r = &suggested[0];
        assert_eq!((r.fill, r.stroke), (Color32::TRANSPARENT, egui::Stroke::new(1.0, crate::FAINT)));
        assert!(r.rect.width() >= 2.0 && r.rect.height() >= 2.0);
        let kept = block(FORCE);
        assert_eq!(kept.len(), 1, "{kept:?}");
        assert_eq!((kept[0].fill, kept[0].stroke.width), (crate::FAINT, 0.0));
    }

    #[test]
    fn suggested_card_body_clips_above_the_footer() {
        let words = "Spring forces pull linked nodes together while repulsion spreads them apart. ";
        let long: String = words.repeat(25).chars().take(1900).collect();
        let text = format!(
            "---\nsource: \"arxiv\"\nurl: \"https://arxiv.org/abs/2310.09999\"\nquery: \"spring layout\"\n\
             found: \"2026-10-22T12:07:00Z\"\nprompted-by: \"Topic/Graphs.md\"\nsuggested: true\n\
             x: 0\ny: 270\nw: 230\nh: 240\n---\n# Long abstract\n\n{long}\n\nSource: https://arxiv.org/abs/2310.09999\n"
        );
        let rel = "Topic/Long abstract.md";
        let view = test_support::research_view_with(&[(rel, text.as_str())]);
        let mut space = sources_at(&view, 1.0);
        let shapes = Headless::new().clipped_frame(&mut space, &view, canvas(), 0.0);
        let card = space.card_screen_rect(rel).unwrap();
        let index = index_of(&view);
        let note = &index.notes[rel];
        let body = &note.text[note.body_start..];
        let (clip, galley) = shapes
            .iter()
            .find_map(|(clip, s)| match s {
                egui::epaint::Shape::Text(t) if t.galley.text() == body => Some((*clip, t.clone())),
                _ => None,
            })
            .expect("the body is painted");
        assert!(galley.pos.y + galley.galley.size().y > card.max.y, "the body is taller than the card");
        let hairline = shapes
            .iter()
            .find_map(|(_, s)| match s {
                egui::epaint::Shape::LineSegment { points, stroke }
                    if *stroke == egui::Stroke::new(1.0, crate::RULE_LINE)
                        && card.x_range().contains(points[0].x)
                        && card.y_range().contains(points[0].y) =>
                {
                    Some(points[0].y)
                }
                _ => None,
            })
            .expect("the footer hairline");
        assert!(clip.max.y < hairline, "{clip:?} vs {hairline}");
        let plain: Vec<_> = shapes.iter().map(|(_, s)| s.clone()).collect();
        let texts = texts_in(&plain, card);
        assert!(texts.iter().any(|(t, c)| t == "…" && *c == crate::FAINT), "{texts:?}");
        let ellipsis = texts_of(&plain, "…").into_iter().find(|(r, _)| card.contains_rect(*r)).unwrap().0;
        assert!(ellipsis.max.y < hairline, "the … sits above the footer");
    }

    /// This frame's provenance edges, built as paint_edges builds them.
    fn provenance_of(space: &Space) -> Vec<sources::ProvenanceGeom> {
        let index = space.index.clone().unwrap();
        let (overlay, memo) = (&space.interaction.overlay, &space.memo);
        let rect_of = |n: &NoteMeta| drawn_rect(overlay, memo, n);
        let scene = space.scene(&index, &rect_of);
        space.provenance_geoms(&scene, &index)
    }

    fn link_dashes(shapes: &[egui::epaint::Shape], stroke: egui::Stroke) -> Vec<[egui::Pos2; 2]> {
        shapes
            .iter()
            .filter_map(|s| match s {
                egui::epaint::Shape::LineSegment { points, stroke: st } if *st == stroke => Some(*points),
                _ => None,
            })
            .collect()
    }

    const DRAWING: &str = "Topic/Graph drawing.md";

    #[test]
    fn provenance_edges_dash_for_suggested_and_leave_the_anchored_row_for_kept() {
        let view = test_support::research_view();
        let mut space = sources_at(&view, 1.0);
        let shapes = paint(&mut space, &view, canvas(), 0.0);
        let graphs = space.card_screen_rect(OWN).unwrap();
        let geoms = provenance_of(&space);
        assert_eq!(geoms.len(), 3, "{geoms:?}");
        let geom = |rel: &str| geoms.iter().find(|g| g.card == rel).unwrap().clone();
        // Suggested: dashed, from Graphs' right side at its vertical centre,
        // both from the same point (a fan), no dot.
        let side = egui::pos2(graphs.max.x, graphs.center().y);
        for rel in [SPRING, DRAWING] {
            let g = geom(rel);
            let card = space.card_screen_rect(rel).unwrap();
            assert!(g.dashed && g.dot.is_none(), "{g:?}");
            assert_near(g.points[0], side, 0.01);
            assert_near(g.points[3], egui::pos2(card.min.x, card.center().y), 0.01);
            assert_eq!((g.width, g.alpha), (edges::IDLE_PX, 1.0));
        }
        let dashes = link_dashes(&shapes, egui::Stroke::new(edges::IDLE_PX, LINK));
        let from_side = dashes.iter().filter(|d| (d[0] - side).length() < 0.01).count();
        assert_eq!(from_side, 2, "one dashed curve per suggested card starts at the side point");
        assert!(dashes.len() >= 20, "{} dashes", dashes.len());
        let card_of = |rel: &str| space.card_screen_rect(rel).unwrap();
        for rel in [SPRING, DRAWING] {
            let end = egui::pos2(card_of(rel).min.x, card_of(rel).center().y);
            assert!(dashes.iter().any(|d| (d[1] - end).length() < 1.5), "a dash reaches {rel}");
        }
        // Kept: solid, from the ^g1 row (file line 8) with the LINK dot.
        let g = geom(FORCE);
        let row = space.rows[OWN].row(8).expect("the ^g1 row").clone();
        assert!(row.visible);
        assert!(!g.dashed);
        let start = egui::pos2(graphs.max.x, row.center);
        assert_near(g.points[0], start, 0.01);
        assert_eq!(g.dot, Some(g.points[0]));
        let force = card_of(FORCE);
        assert_near(g.points[3], egui::pos2(force.min.x, force.center().y), 0.01);
        let solid = beziers(&shapes);
        assert_eq!(solid.len(), 1, "only the kept card's edge is a solid curve");
        assert_eq!(solid[0].points, g.points);
        assert_eq!(solid[0].stroke.width, edges::IDLE_PX);
        assert_eq!(link_dots(&shapes), vec![start]);
        // Provenance is never a connection.
        assert!(space.edges.is_empty());
    }

    #[test]
    fn provenance_edges_are_not_pickable() {
        let view = test_support::research_view();
        let mut space = sources_at(&view, 1.0);
        let mut h = Headless::new();
        h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        let geoms = provenance_of(&space);
        assert_eq!(geoms.len(), 3);
        assert!(space.edges.is_empty());
        for g in &geoms {
            let mid = edges::curve(g.points, 1.0, 1.0).sample(0.5);
            let hit = space.pick(mid);
            assert!(!matches!(hit, Hit::Edge { .. } | Hit::EdgeLabel { .. }), "{hit:?}");
            // Hovering it thickens nothing.
            let shapes = h.frame(&mut space, &view, canvas(), 0.1, vec![egui::Event::PointerMoved(mid)]);
            let widths: Vec<f32> = shapes
                .iter()
                .filter_map(|s| match s {
                    egui::epaint::Shape::LineSegment { stroke, .. } if stroke.color == LINK => Some(stroke.width),
                    egui::epaint::Shape::CubicBezier(c) => Some(c.stroke.width),
                    _ => None,
                })
                .collect();
            assert!(!widths.is_empty() && widths.iter().all(|w| *w == edges::IDLE_PX), "{widths:?}");
            assert!(space.edges.is_empty());
        }
    }

    #[test]
    fn provenance_needs_a_resolving_prompted_by() {
        let rel = "Topic/Orphan.md";
        let text = "---\nsource: \"wikipedia\"\nurl: \"https://en.wikipedia.org/wiki/Orphan\"\n\
                    query: \"orphan\"\nfound: \"2026-10-22T12:08:00Z\"\nprompted-by: \"Gone.md\"\n\
                    suggested: true\nx: 0\ny: 270\nw: 230\nh: 240\n---\n# Orphan\n\nSource: https://en.wikipedia.org/wiki/Orphan\n";
        let view = test_support::research_view_with(&[(rel, text)]);
        let mut space = sources_at(&view, 1.0);
        let shapes = paint(&mut space, &view, canvas(), 0.0);
        let geoms = provenance_of(&space);
        assert_eq!(geoms.len(), 3, "the orphan draws no edge: {geoms:?}");
        assert!(!geoms.iter().any(|g| g.card == rel));
        let orphan = space.card_screen_rect(rel).unwrap();
        let dashes = link_dashes(&shapes, egui::Stroke::new(edges::IDLE_PX, LINK));
        assert!(!dashes.iter().any(|d| orphan.expand(1.0).contains(d[1]) && (d[1].x - orphan.max.x).abs() < 1.0));
        assert_eq!(space.provenance_tooltip(space.footers[rel].label.center()).unwrap()[2],
            "For: a note that was moved or deleted");
    }

    #[test]
    fn tiny_provenance_edges_fade_like_phase_3() {
        let view = test_support::research_view();
        let mut space = sources_at(&view, 0.02);
        let shapes = paint(&mut space, &view, canvas(), 0.0);
        assert!(space.items.iter().filter(|d| matches!(d.item, Item::Card { .. })).all(|d| d.lod == pick::Lod::Block));
        let geoms = provenance_of(&space);
        assert_eq!(geoms.len(), 3, "{geoms:?}");
        for g in &geoms {
            assert_eq!((g.width, g.alpha), (edges::FAINT_PX, edges::FAINT_ALPHA), "{g:?}");
            assert_eq!(g.dashed, g.card != FORCE);
            assert_eq!(g.dot, None);
        }
        let faint = LINK.gamma_multiply(edges::FAINT_ALPHA);
        assert!(!link_dashes(&shapes, egui::Stroke::new(edges::FAINT_PX, faint)).is_empty(), "still dashed");
        let solid = beziers(&shapes);
        assert_eq!(solid.len(), 1);
        assert_eq!(solid[0].stroke.width, edges::FAINT_PX);
    }

    #[test]
    fn provenance_falls_back_to_the_centre_without_a_visible_row() {
        let view = test_support::research_view();
        let index = index_of(&view);
        // Graphs is being written in: Full LOD but no rows this frame, so the
        // kept edge leaves its facing side at the vertical centre, no dot.
        let mut space = sources_at(&view, 1.0);
        let mut h = Headless::new();
        space.request_edit(&index, OWN, EditCursor::End);
        assert_eq!(space.editing(), Some(OWN));
        h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        let shapes = h.frame(&mut space, &view, canvas(), 0.1, Vec::new());
        assert!(!space.rows.contains_key(OWN));
        let graphs = space.card_screen_rect(OWN).unwrap();
        let g = provenance_of(&space).into_iter().find(|g| g.card == FORCE).unwrap();
        assert_near(g.points[0], egui::pos2(graphs.max.x, graphs.center().y), 0.01);
        assert_eq!(g.dot, None);
        assert!(link_dots(&shapes).is_empty());
        // At title LOD there are no rows either: the Phase 3 end rule puts
        // the end at the card's centre, with no dot.
        let mut space = sources_at(&view, 0.1);
        let shapes = paint(&mut space, &view, canvas(), 0.0);
        let d = space.items.iter().find(|d| d.item == Item::Card { rel: OWN.into() }).unwrap().clone();
        assert_eq!(d.lod, pick::Lod::Title);
        let g = provenance_of(&space).into_iter().find(|g| g.card == FORCE).unwrap();
        assert_near(g.points[0], d.rect.center(), 0.01);
        assert_eq!(g.dot, None);
        assert!(link_dots(&shapes).is_empty());
    }

    // ---- 04-05: Keep, Dismiss and Open link ----

    /// A host on a fresh copy of the research fixture, once ready.
    fn research_host(label: &str) -> (PathBuf, VaultHost, VaultView) {
        let root = test_support::temp_research_vault(label);
        let host = VaultHost::start_at(root.clone(), egui::Context::default());
        let view = wait_snapshot(&host, |v| {
            v.status == VaultStatus::Ready && v.snapshot.is_some()
        });
        (root, host, view)
    }

    /// One headless frame, so the footers of this camera are recorded.
    fn frame(space: &mut Space, view: &VaultView) -> Vec<egui::epaint::Shape> {
        paint(space, view, canvas(), space.now)
    }

    /// The centre of `rel`'s footer button `button`, as last painted.
    fn button_at(space: &Space, rel: &str, button: sources::FooterButton) -> egui::Pos2 {
        let footer = space.footers.get(rel).unwrap_or_else(|| panic!("{rel} has no footer"));
        footer
            .buttons
            .iter()
            .find(|(b, _)| *b == button)
            .unwrap_or_else(|| panic!("{rel} has no {button:?}"))
            .1
            .center()
    }

    /// A primary press and release at `pos`.
    fn click(space: &mut Space, view: &VaultView, pos: egui::Pos2) {
        let press = Gesture::Press { pos, button: PointerButton::Primary, time: 0.0 };
        space.apply_gesture(view, press, space.now);
        space.apply_gesture(view, Gesture::Release { pos, time: 0.0 }, space.now);
    }

    fn is_dashed(space: &Space, shapes: &[egui::epaint::Shape], rel: &str) -> bool {
        let card = space.card_screen_rect(rel).unwrap();
        let ppl = space.ppl("Topic") as f32;
        outline_dashes(shapes, card, ppl, egui::Stroke::new(1.2, crate::MUTED)) > 0
            && !has_solid_stroke(shapes, card)
    }

    #[test]
    fn keep_from_the_footer_end_to_end() {
        let (root, host, view) = research_host("keep-footer");
        let (card_path, own_path) = (root.join(SPRING), root.join(OWN));
        let (card0, own0) = (read(&card_path), read(&own_path));
        let mut space = sources_at(&view, 1.0);
        space.selection = Some(Selection::Card(OWN.into()));
        frame(&mut space, &view);
        let keep = button_at(&space, SPRING, sources::FooterButton::Keep);
        assert_eq!(
            space.pick(keep),
            Hit::Card { rel: SPRING.into(), part: CardPart::Footer { button: sources::FooterButton::Keep } }
        );
        click(&mut space, &view, keep);
        assert_eq!(space.selection(), Some(&Selection::Card(OWN.into())), "a footer click selects nothing");
        assert_eq!(space.outbox.len(), 1);
        let index = index_of(&view);
        let spring_line = index.notes[OWN].text.split('\n').position(|l| l.starts_with("A spring")).unwrap();
        assert_eq!(
            space.outbox[0].request,
            WriteRequest {
                kind: WriteKind::Edit(Op::KeepSource),
                cmds: vec![VaultCmd::CardKept {
                    rel: SPRING.into(),
                    base_hash: Some(index.notes[SPRING].hash),
                    anchor: Some(KeptAnchor {
                        prompting_rel: OWN.into(),
                        line: spring_line,
                        base_hash: Some(index.notes[OWN].hash),
                    }),
                }],
            }
        );
        // Before the report: the kept look, as a pending overlay.
        let shapes = frame(&mut space, &view);
        assert!(has_solid_stroke(&shapes, space.card_screen_rect(SPRING).unwrap()), "kept at once");
        assert!(!is_dashed(&space, &shapes, SPRING));

        let report = pump_ok(&mut space, &host);
        let id = report.outcomes[0].id.clone().expect("a new ^id");
        assert_ne!(id, "g1");
        let card1 = card0
            .replace("suggested: true", "suggested: false")
            .replace("prompted-by: \"Topic/Graphs.md\"", &format!("prompted-by: \"Topic/Graphs.md#^{id}\""));
        assert_ne!(card1, card0);
        assert_eq!(read(&card_path), card1, "only suggested and prompted-by changed");
        let own1 = own0.replace("between nodes.\n", &format!("between nodes. ^{id}\n"));
        assert_eq!(read(&own_path), own1, "the ^id ends the spring-embedder paragraph");
        let notice = space.notice.clone().unwrap();
        assert_eq!(notice.text, notice::COPY_SOURCE_KEPT);
        assert_eq!(notice.action, Some(NoticeAction::Undo));
        assert_eq!(space.selection(), Some(&Selection::Card(OWN.into())));
        let view = wait_snapshot(&host, |v| {
            v.snapshot.as_ref().is_some_and(|s| *s.index.notes[SPRING].text == *card1)
        });
        space.prepare(&view, canvas(), 0.0);
        assert!(space.source_overlay.is_empty(), "the snapshot shows the keep");
        assert_eq!(space.look_of(SPRING), CardLook::Kept);

        space.undo();
        pump_ok(&mut space, &host);
        assert_eq!((read(&card_path), read(&own_path)), (card0.clone(), own0.clone()), "byte for byte");
        assert_eq!(space.notice_text(), Some("Undid keep source."));
        space.redo();
        pump_ok(&mut space, &host);
        assert_eq!((read(&card_path), read(&own_path)), (card1, own1));
        assert_eq!(space.notice_text(), Some("Redid keep source."));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn keep_failure_reverts_the_look() {
        let view = test_support::research_view();
        for (kind, copy) in [
            (WriteFailureKind::Failed, notice::COPY_WRITE_FAILED),
            (WriteFailureKind::Conflict, notice::COPY_CONFLICT),
            (WriteFailureKind::LinkRefused, notice::COPY_WRITE_FAILED),
        ] {
            let mut space = sources_at(&view, 1.0);
            frame(&mut space, &view);
            let keep = button_at(&space, SPRING, sources::FooterButton::Keep);
            click(&mut space, &view, keep);
            let shapes = frame(&mut space, &view);
            assert!(!is_dashed(&space, &shapes, SPRING), "the kept look while it runs");
            let tickets = send_fake(&mut space);
            space.on_report(&failed(tickets[0], kind));
            let shapes = frame(&mut space, &view);
            assert!(is_dashed(&space, &shapes, SPRING), "{kind:?}: the dashed look is back");
            assert_eq!(space.notice_text(), Some(copy), "{kind:?}");
            assert_eq!(space.undo.undo_len(), 0, "{kind:?}");
            assert!(space.source_overlay.is_empty());
        }
    }

    /// The one CardKept of the outbox's only request, and its kind.
    fn sent_keep(space: &Space) -> (WriteKind, Option<KeptAnchor>, Option<u64>) {
        assert_eq!(space.outbox.len(), 1, "{:?}", space.outbox);
        let request = &space.outbox[0].request;
        let [VaultCmd::CardKept { anchor, base_hash, .. }] = &request.cmds[..] else {
            panic!("{request:?}");
        };
        (request.kind.clone(), anchor.clone(), *base_hash)
    }

    fn opened(space: &mut Space, view: &VaultView, rel: &str) {
        space.request_edit(&index_of(view), rel, EditCursor::End);
        assert_eq!(space.editing(), Some(rel));
    }

    #[test]
    fn keep_defers_anchor_while_editing() {
        let (root, host, view) = research_host("keep-defer");
        let (card_path, own_path) = (root.join(SPRING), root.join(OWN));
        let (card0, own0) = (read(&card_path), read(&own_path));
        let mut space = sources_at(&view, 1.0);
        opened(&mut space, &view, OWN);
        let editor = space.editor.as_mut().unwrap();
        editor.text.push_str("\nLayouts take a while to settle.\n");
        editor.edited(1.0);
        space.source_action(&view, SPRING, SourceAction::Keep);
        let (kind, anchor, _) = sent_keep(&space);
        assert_eq!((kind, anchor), (WriteKind::Edit(Op::KeepSource), None), "no ^id while Graphs is open");
        assert_eq!(
            space.pending_sources,
            vec![PendingSource::Anchor { card: SPRING.into(), prompting: OWN.into() }]
        );
        pump_ok(&mut space, &host);
        assert_eq!(read(&card_path), card0.replace("suggested: true", "suggested: false"));
        assert_eq!(read(&own_path), own0, "the note being typed is untouched");
        assert_eq!(space.notice_text(), Some(notice::COPY_SOURCE_KEPT));

        // The next autosave of Graphs lands with no conflict strip.
        space.prepare(&host.view(), canvas(), 1.5);
        assert_eq!(space.outbox.len(), 1, "only the autosave goes out");
        assert_eq!(space.outbox[0].request.kind, WriteKind::SaveBody { rel: OWN.into() });
        pump_ok(&mut space, &host);
        let saved = read(&own_path);
        assert!(saved.contains("Layouts take a while"));
        space.prepare(&host.view(), canvas(), 1.6);
        assert!(space.outbox.is_empty(), "still open: the anchor waits");
        assert!(space.editor.as_ref().unwrap().conflict.is_none());

        // Leaving the card sends the anchor once its save has settled.
        space.exit_edit();
        assert!(space.outbox.is_empty() && space.parked.is_empty());
        space.prepare(&host.view(), canvas(), 1.7);
        let (kind, anchor, base) = sent_keep(&space);
        assert_eq!(kind, WriteKind::Anchor { card: SPRING.into() });
        let anchor = anchor.expect("the deferred anchor");
        assert_eq!(anchor.prompting_rel, OWN);
        assert_eq!(anchor.base_hash, Some(layout::fnv1a64(saved.as_bytes())));
        assert_eq!(base, Some(layout::fnv1a64(read(&card_path).as_bytes())));
        assert!(space.pending_sources.is_empty());
        let report = pump_ok(&mut space, &host);
        let id = report.outcomes[0].id.clone().unwrap();
        assert_eq!(read(&own_path), saved.replace("between nodes.\n", &format!("between nodes. ^{id}\n")));
        let card1 = read(&card_path);
        assert!(card1.contains(&format!("prompted-by: \"Topic/Graphs.md#^{id}\"")), "{card1}");
        assert_eq!(space.notice_text(), Some(notice::COPY_SOURCE_KEPT), "no notice of its own");

        // One undo restores both files: the card is suggested again.
        assert_eq!(space.undo.undo_len(), 1, "the anchor joined the keep's entry");
        space.undo();
        pump_ok(&mut space, &host);
        assert_eq!(read(&card_path), card0);
        assert_eq!(read(&own_path), saved);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// WR-04: a Cmd-Z pressed while the deferred anchor is on its way waits
    /// for it, so the one undo still restores both files.
    #[test]
    fn undo_waits_for_an_anchor_in_flight() {
        let (root, host, view) = research_host("keep-undo-race");
        let (card_path, own_path) = (root.join(SPRING), root.join(OWN));
        let card0 = read(&card_path);
        let mut space = sources_at(&view, 1.0);
        opened(&mut space, &view, OWN);
        let editor = space.editor.as_mut().unwrap();
        editor.text.push_str("\nLayouts take a while to settle.\n");
        editor.edited(1.0);
        space.source_action(&view, SPRING, SourceAction::Keep);
        pump_ok(&mut space, &host);
        space.prepare(&host.view(), canvas(), 1.5);
        pump_ok(&mut space, &host);
        let saved = read(&own_path);
        space.exit_edit();
        space.prepare(&host.view(), canvas(), 1.7);
        assert_eq!(space.outbox[0].request.kind, WriteKind::Anchor { card: SPRING.into() });

        // The anchor goes out; its report has not been taken yet.
        for sent in std::mem::take(&mut space.outbox) {
            let ticket = host.write(sent.request.cmds.clone()).unwrap();
            space.in_flight.insert(ticket, sent);
        }
        space.undo();
        assert!(space.outbox.is_empty(), "the undo waits for the anchor");
        assert_eq!(space.undo_after_anchor.as_deref(), Some(SPRING));
        space.undo();
        assert!(space.outbox.is_empty(), "a second Cmd-Z does not queue another");

        pump_ok(&mut space, &host);
        assert!(space.undo_after_anchor.is_none());
        assert_eq!(space.outbox.len(), 1, "the undo goes once the anchor joined the keep");
        assert_eq!(space.outbox[0].request.kind, WriteKind::Undo(Op::KeepSource));
        pump_ok(&mut space, &host);
        assert_eq!(read(&card_path), card0);
        assert_eq!(read(&own_path), saved);
        assert_eq!(space.undo.undo_len(), 0);
        assert_eq!(space.undo.redo_len(), 1, "the keep can be redone");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn keep_uses_the_remembered_caret_line() {
        let (root, host, view) = research_host("keep-remembered");
        let (card_path, own_path) = (root.join(DRAWING), root.join(OWN));
        let card0 = read(&card_path);
        let mut space = sources_at(&view, 1.0);
        opened(&mut space, &view, OWN);
        let editor = space.editor.as_mut().unwrap();
        editor.text = editor.text.replace("between nodes.", "between nodes, pulling and pushing.");
        editor.caret = editor.text.find("pulling").unwrap();
        editor.edited(1.0);
        space.prepare(&view, canvas(), 1.5);
        pump_ok(&mut space, &host);
        let saved = read(&own_path);
        let spring = saved.split('\n').position(|l| l.starts_with("A spring")).unwrap();
        assert_eq!(space.remembered[OWN], (layout::fnv1a64(saved.as_bytes()), spring));
        space.exit_edit();

        // "graph drawing" would pick the ^g1 paragraph; the caret wins.
        let view = host.view();
        space.source_action(&view, DRAWING, SourceAction::Keep);
        let (_, anchor, _) = sent_keep(&space);
        assert_eq!(anchor.unwrap().line, spring);
        let report = pump_ok(&mut space, &host);
        let id = report.outcomes[0].id.clone().unwrap();
        assert_ne!(id, "g1");
        assert!(read(&own_path).contains(&format!("pulling and pushing. ^{id}\n")));
        assert!(read(&card_path).contains(&format!("prompted-by: \"Topic/Graphs.md#^{id}\"")));
        space.undo();
        pump_ok(&mut space, &host);
        assert_eq!((read(&card_path), read(&own_path)), (card0, saved.clone()));

        // Changed outside since that save: the words choose, and the ^g1
        // line already has its id, so Graphs is not written.
        let outside = saved.replace("pulling and pushing", "pulling and pushing apart");
        edit_outside(&own_path, &outside);
        let view = wait_snapshot(&host, |v| {
            v.snapshot.as_ref().is_some_and(|s| *s.index.notes[OWN].text == *outside)
        });
        space.prepare(&view, canvas(), 2.0);
        space.source_action(&view, DRAWING, SourceAction::Keep);
        let (_, anchor, _) = sent_keep(&space);
        assert_eq!(anchor.unwrap().line, 8, "the ^g1 paragraph");
        let report = pump_ok(&mut space, &host);
        assert_eq!(report.outcomes[0].id.as_deref(), Some("g1"));
        assert_eq!(report.outcomes[0].files.iter().map(|f| f.rel.as_str()).collect::<Vec<_>>(), [DRAWING]);
        assert_eq!(read(&own_path), outside, "Graphs is not written");
        assert!(read(&card_path).contains("prompted-by: \"Topic/Graphs.md#^g1\""));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn a_pending_anchor_is_dropped_when_the_keep_is_undone() {
        let (root, host, view) = research_host("keep-undo-pending");
        let (card_path, own_path) = (root.join(SPRING), root.join(OWN));
        let (card0, own0) = (read(&card_path), read(&own_path));
        let mut space = sources_at(&view, 1.0);
        opened(&mut space, &view, OWN);
        space.source_action(&view, SPRING, SourceAction::Keep);
        pump_ok(&mut space, &host);
        assert_eq!(space.pending_sources.len(), 1);
        space.undo();
        assert!(space.pending_sources.is_empty(), "the undo drops it");
        pump_ok(&mut space, &host);
        space.exit_edit();
        space.prepare(&host.view(), canvas(), 1.0);
        assert!(space.outbox.is_empty(), "no anchor write goes out");
        assert_eq!((read(&card_path), read(&own_path)), (card0, own0));
        assert_eq!(space.look_of(SPRING), CardLook::Suggested);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn keep_on_the_card_being_edited_waits_for_its_save() {
        let (root, host, view) = research_host("keep-edited-card");
        let card_path = root.join(SPRING);
        let mut space = sources_at(&view, 1.0);
        opened(&mut space, &view, SPRING);
        let editor = space.editor.as_mut().unwrap();
        editor.text.push_str("\nA note of my own.\n");
        editor.edited(1.0);
        space.source_action(&view, SPRING, SourceAction::Keep);
        assert_eq!(space.editing(), None, "edit mode ends first");
        assert_eq!(space.outbox.len(), 1);
        assert_eq!(space.outbox[0].request.kind, WriteKind::SaveBody { rel: SPRING.into() });
        assert_eq!(
            space.pending_sources,
            vec![PendingSource::Action { rel: SPRING.into(), action: SourceAction::Keep }]
        );
        space.prepare(&view, canvas(), 1.1);
        assert_eq!(space.outbox.len(), 1, "the parked editor's save is still on its way");
        pump_until_report(&mut space, &host);
        let saved = read(&card_path);
        assert!(saved.contains("A note of my own."));
        space.prepare(&host.view(), canvas(), 1.2);
        let (kind, _, base) = sent_keep(&space);
        assert_eq!(kind, WriteKind::Edit(Op::KeepSource));
        assert_eq!(base, Some(layout::fnv1a64(saved.as_bytes())), "the new base hash");
        pump_ok(&mut space, &host);
        let kept = read(&card_path);
        assert!(kept.contains("suggested: false") && kept.contains("A note of my own."), "{kept}");
        assert_eq!(space.notice_text(), Some(notice::COPY_SOURCE_KEPT));
        let _ = std::fs::remove_dir_all(&root);
    }

    fn spring_key() -> String {
        let text = read(&test_support::research_fixture_root().join(SPRING));
        tapestry_source_meta::source_key(&tapestry_source_meta::read(&text).unwrap())
    }

    #[test]
    fn dismiss_from_the_footer_end_to_end() {
        let (root, host, view) = research_host("dismiss-footer");
        let card_path = root.join(SPRING);
        let card0 = read(&card_path);
        let mut space = sources_at(&view, 1.0);
        frame(&mut space, &view);
        assert!(provenance_of(&space).iter().any(|g| g.card == SPRING));
        let dismiss = button_at(&space, SPRING, sources::FooterButton::Dismiss);
        click(&mut space, &view, dismiss);
        assert_eq!(space.outbox.len(), 1);
        assert_eq!(
            space.outbox[0].request,
            WriteRequest {
                kind: WriteKind::Edit(Op::DismissSource),
                cmds: vec![VaultCmd::CardDismissed {
                    rel: SPRING.into(),
                    base_hash: Some(index_of(&view).notes[SPRING].hash),
                }],
            }
        );
        // Gone at once, with its provenance edge; nothing picks it.
        frame(&mut space, &view);
        assert_eq!(space.card_screen_rect(SPRING), None);
        assert!(!space.footers.contains_key(SPRING));
        assert!(!provenance_of(&space).iter().any(|g| g.card == SPRING));
        assert_eq!(provenance_of(&space).len(), 2);

        pump_ok(&mut space, &host);
        assert!(!card_path.exists());
        let trash = root.join(".tapestry/trash");
        let trashed = std::fs::read_dir(&trash)
            .unwrap()
            .filter_map(|e| std::fs::read_to_string(e.unwrap().path()).ok())
            .any(|text| text == card0);
        assert!(trashed, "the note sits in .tapestry/trash/");
        assert!(tapestry_research::dismissed::load(&root).contains(&spring_key()));
        let notice = space.notice.clone().unwrap();
        assert_eq!(notice.text, "Source dismissed. It won’t be suggested again.");
        assert_eq!(notice.action, Some(NoticeAction::Undo));

        space.undo();
        pump_ok(&mut space, &host);
        assert_eq!(read(&card_path), card0, "back byte for byte");
        assert!(!tapestry_research::dismissed::load(&root).contains(&spring_key()));
        assert_eq!(space.notice_text(), Some("Undid dismiss source."));
        let view = host.view();
        frame(&mut space, &view);
        assert!(space.card_screen_rect(SPRING).is_some(), "drawn again");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn delete_dismisses_only_a_selected_suggestion() {
        let view = test_support::research_view();
        let index = index_of(&view);
        for (rel, pressed, dismissed) in [
            (SPRING, egui::Key::Delete, true),
            (DRAWING, egui::Key::Backspace, true),
            (FORCE, egui::Key::Delete, false),
            (FORCE, egui::Key::Backspace, false),
        ] {
            let mut space = sources_at(&view, 1.0);
            space.selection = Some(Selection::Card(rel.into()));
            Headless::new().frame(&mut space, &view, canvas(), 0.0, vec![key(pressed)]);
            if dismissed {
                assert_eq!(space.outbox.len(), 1, "{rel}");
                assert_eq!(
                    space.outbox[0].request.cmds,
                    vec![VaultCmd::CardDismissed { rel: rel.into(), base_hash: Some(index.notes[rel].hash) }]
                );
                assert_eq!(space.selection(), None, "{rel}: its selection clears");
                assert_eq!(space.card_screen_rect(rel), None, "{rel} is hidden at once");
            } else {
                assert!(space.outbox.is_empty(), "{rel}: {:?}", space.outbox);
                assert_eq!(space.selection(), Some(&Selection::Card(rel.into())));
            }
        }
        // An own note asks first ("Delete?"); nothing is written until Yes.
        let mut space = sources_at(&view, 1.0);
        space.selection = Some(Selection::Card(OWN.into()));
        Headless::new().frame(&mut space, &view, canvas(), 0.0, vec![key(egui::Key::Delete)]);
        assert_eq!(space.confirm_delete, Some(vec![OWN.to_owned()]));
        assert!(space.outbox.is_empty());
        space.confirm_delete = None;
        space.delete_notes(&[OWN.to_owned()]);
        assert_eq!(space.outbox[0].request.kind, WriteKind::Edit(Op::DeleteNote));
        assert_eq!(space.selection(), None);
    }

    #[test]
    fn a_dismissed_source_is_not_suggested_again() {
        let (root, host, view) = research_host("dismissed-not-again");
        let mut space = sources_at(&view, 1.0);
        space.source_action(&view, SPRING, SourceAction::Dismiss);
        pump_ok(&mut space, &host);
        let view = host.view();
        space.prepare(&view, canvas(), 1.0);
        let meta = tapestry_source_meta::read(&index_of(&test_support::research_view()).notes[SPRING].text).unwrap();
        let rect = layout::Rect { x: 0.0, y: 540.0, w: 230.0, h: 240.0 };
        let again = |rel: &str, meta: &tapestry_source_meta::SourceMeta| VaultCmd::CreateNote {
            rel: rel.into(),
            body: tapestry_source_meta::render(meta, "Spring embedder", "Found once more.", Some(rect)),
        };
        let batch = |cmd| ResearchBatch { prompting_rel: OWN.into(), cmds: vec![cmd] };
        space.queue_research(&view, batch(again("Topic/Spring embedder again.md", &meta)), 1.0);
        assert!(space.outbox.is_empty(), "the dismissed source is dropped");
        // Another source still comes through.
        let mut other = meta.clone();
        other.arxiv = Some("2310.05555".into());
        other.url = "https://arxiv.org/abs/2310.05555".into();
        assert_ne!(tapestry_source_meta::source_key(&other), spring_key());
        space.queue_research(&view, batch(again("Topic/Another embedder.md", &other)), 1.0);
        assert_eq!(space.outbox.len(), 1);
        let _ = std::fs::remove_dir_all(&root);
    }

    const SCRIPT: &str = "Topic/Script.md";
    const LOCAL: &str = "Topic/Local file.md";

    /// The research fixture plus a suggested card with a javascript: URL and
    /// a kept card with a file: URL, both drawn at zoom 1.
    fn odd_links_view() -> VaultView {
        let script = "---\nsource: \"duckduckgo\"\nurl: \"javascript:alert(1)\"\nquery: \"graphs\"\n\
                      found: \"2026-10-22T12:09:00Z\"\nprompted-by: \"Topic/Graphs.md\"\nsuggested: true\n\
                      x: 520\ny: 270\nw: 230\nh: 240\n---\n# Script\n\nSource: javascript:alert(1)\n";
        let local = "---\nsource: \"wikipedia\"\nurl: \"file:///etc/passwd\"\nquery: \"graphs\"\n\
                     found: \"2026-10-22T12:09:00Z\"\nprompted-by: \"Topic/Graphs.md\"\nsuggested: false\n\
                     x: 0\ny: 270\nw: 230\nh: 240\n---\n# Local file\n\nSource: file:///etc/passwd\n";
        test_support::research_view_with(&[(SCRIPT, script), (LOCAL, local)])
    }

    /// A right-click at `pos` over two frames, then one more frame; the
    /// shapes of the last.
    fn right_click(h: &mut Headless, space: &mut Space, view: &VaultView, pos: egui::Pos2) -> Vec<egui::epaint::Shape> {
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Secondary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        h.frame(space, view, canvas(), 0.1, vec![egui::Event::PointerMoved(pos), button(true)]);
        h.frame(space, view, canvas(), 0.2, vec![button(false)]);
        h.frame(space, view, canvas(), 0.3, Vec::new())
    }

    #[test]
    fn source_card_menu_lists_its_actions() {
        let view = odd_links_view();
        let labels = |items: Vec<(&'static str, SourceAction)>| items.into_iter().map(|(l, _)| l).collect::<Vec<_>>();
        for (rel, want) in [
            (SPRING, vec!["Keep source", "Dismiss source", "Open link"]),
            (FORCE, vec!["Open link"]),
            (SCRIPT, vec!["Keep source", "Dismiss source"]),
            (LOCAL, vec![]),
            (OWN, vec![]),
        ] {
            let mut space = sources_at(&view, 1.0);
            let mut h = Headless::new();
            h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
            let body = space.card_screen_rect(rel).unwrap().center();
            let shapes = right_click(&mut h, &mut space, &view, body);
            let painted = |label: &str| texts_of(&shapes, label).len();
            if want.is_empty() {
                assert_eq!(space.menu_card, None, "{rel} has no card menu");
                assert_eq!(painted("Keep source") + painted("Dismiss source"), 0, "{rel}");
                continue;
            }
            assert_eq!(space.menu_card.as_deref(), Some(rel));
            assert!(space.menu_open, "{rel}: the menu shows");
            assert_eq!(labels(space.card_menu_items(rel)), want, "{rel}");
            for label in &want {
                assert!(painted(label) >= 1, "{rel}: {label} is painted");
            }
            if !want.contains(&"Keep source") {
                assert_eq!(painted("Keep source"), 0, "{rel}");
            }
            assert_eq!(space.selection(), Some(&Selection::Card(rel.into())));
            // Esc closes it and keeps the selection.
            space.cancel();
            assert_eq!(space.menu_card, None);
            assert_eq!(space.selection(), Some(&Selection::Card(rel.into())));
        }
        // Picking Dismiss source dismisses, as the footer does.
        let mut space = sources_at(&view, 1.0);
        let mut h = Headless::new();
        h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        let body = space.card_screen_rect(SPRING).unwrap().center();
        let shapes = right_click(&mut h, &mut space, &view, body);
        let (item, _) = texts_of(&shapes, "Dismiss source")[0];
        let pos = item.center();
        h.frame(&mut space, &view, canvas(), 0.4, pointer(pos, None));
        h.frame(&mut space, &view, canvas(), 0.5, pointer(pos, Some(true)));
        h.frame(&mut space, &view, canvas(), 0.6, pointer(pos, Some(false)));
        assert_eq!(space.outbox.len(), 1, "{:?}", space.outbox);
        assert!(matches!(&space.outbox[0].request.cmds[..], [VaultCmd::CardDismissed { rel, .. }] if rel == SPRING));
    }

    #[test]
    fn open_link_reaches_only_the_web() {
        let view = odd_links_view();
        let mut h = Headless::new();
        for (rel, want) in [
            (FORCE, Some("https://openalex.org/W2100000001")),
            (SPRING, Some("https://arxiv.org/abs/2310.01234")),
            (LOCAL, None),
            (SCRIPT, None),
            (OWN, None),
        ] {
            let mut space = sources_at(&view, 1.0);
            space.source_action(&view, rel, SourceAction::OpenLink);
            let (_, out) = h.run(&mut space, &view, canvas(), 0.0, Vec::new());
            assert_eq!(out.open_url.as_deref(), want, "{rel}");
            let (_, out) = h.run(&mut space, &view, canvas(), 0.1, Vec::new());
            assert_eq!(out.open_url, None, "{rel}: handed over once");
            assert!(space.outbox.is_empty(), "{rel}: opening a link writes nothing");
        }
        // Opening a suggested card's link does not keep it.
        let mut space = sources_at(&view, 1.0);
        space.source_action(&view, SPRING, SourceAction::OpenLink);
        assert_eq!(space.look_of(SPRING), CardLook::Suggested);
    }

    #[test]
    fn provider_text_is_plain_on_the_card() {
        let meta = tapestry_source_meta::SourceMeta {
            provider: "duckduckgo".into(),
            url: "javascript:alert(1)".into(),
            doi: None,
            openalex: None,
            arxiv: None,
            referenced_works: Vec::new(),
            query: "graphs".into(),
            found: "2026-10-22T12:09:00Z".into(),
            prompted_by: "Topic/Graphs.md".into(),
            suggested: false,
        };
        let rect = tapestry_vault::layout::Rect { x: 0.0, y: 270.0, w: 230.0, h: 240.0 };
        let text = tapestry_source_meta::render(&meta, "[[Graphs]]", "See [[Graphs|here]] and ![[Graphs]]. ^g1", Some(rect));
        let rel = "Topic/Hostile.md";
        let view = test_support::research_view_with(&[(rel, text.as_str())]);
        assert!(index_of(&view).outlinks(rel).is_empty(), "no link survives the scan");
        let mut space = sources_at(&view, 1.0);
        let shapes = paint(&mut space, &view, canvas(), 0.0);
        let card = space.card_screen_rect(rel).unwrap();
        for s in &shapes {
            if let egui::epaint::Shape::Text(t) = s
                && card.contains(t.pos)
            {
                assert!(t.galley.job.sections.iter().all(|sec| sec.format.color != LINK), "{:?}", t.galley.text());
            }
        }
        assert!(space.edges.is_empty(), "provider text makes no connection");
        // No Open link for a non-web URL.
        let texts = texts_in(&shapes, card);
        assert!(!texts.iter().any(|(t, _)| t == "Open link"), "{texts:?}");
        assert!(space.footers[rel].buttons.is_empty());
    }

    // ---- 04-06: the research chip and its popover ----

    /// The chip's SHEET pill in `shapes`: 28 tall, radius 14.
    fn chip_of(shapes: &[egui::epaint::Shape]) -> Option<egui::Rect> {
        rects(shapes)
            .into_iter()
            .find(|r| {
                r.fill == crate::SHEET
                    && (r.rect.height() - chip::CHIP_H).abs() < 0.01
                    && r.corner_radius == egui::CornerRadius::same(14)
            })
            .map(|r| r.rect)
    }

    /// The texts painted inside the chip.
    fn chip_texts(shapes: &[egui::epaint::Shape]) -> Vec<(String, Color32)> {
        chip_of(shapes).map_or_else(Vec::new, |chip| texts_in(shapes, chip))
    }

    /// The centre of the painted text `label`.
    fn text_center(shapes: &[egui::epaint::Shape], label: &str) -> egui::Pos2 {
        text_shapes(shapes)
            .into_iter()
            .find(|(t, _)| t.galley.text() == label)
            .map(|(_, r)| r.center())
            .unwrap_or_else(|| panic!("no text {label:?}"))
    }

    fn idle_ui() -> ResearchUi {
        ResearchUi {
            status: Some(tapestry_research::ResearchStatus::Idle),
            ..ResearchUi::default()
        }
    }

    /// One frame as the app runs it: research synced and polled (batches
    /// queued), the chip set from it, then the space drawn.
    fn research_frame(
        h: &mut Headless,
        space: &mut Space,
        view: &VaultView,
        research: &mut crate::research_host::ResearchHost,
        now: f64,
        events: Vec<egui::Event>,
    ) -> Vec<egui::epaint::Shape> {
        research.sync(view);
        for batch in research.poll() {
            space.queue_research(view, batch, now);
        }
        space.set_research(research.ui());
        h.frame(space, view, canvas(), now, events)
    }

    /// The app's forwarding of the popover's requests.
    fn forward(research: &crate::research_host::ResearchHost, intents: Vec<ResearchIntent>) {
        for intent in intents {
            match intent {
                ResearchIntent::Pause(p) => research.pause(p),
                ResearchIntent::SetCap(n) => research.set_cap(n),
                ResearchIntent::ShowLatest => {}
            }
        }
    }

    /// Polls `research` until `want` holds for its status (5 s deadline).
    fn poll_until(
        research: &mut crate::research_host::ResearchHost,
        view: &VaultView,
        want: impl Fn(&crate::research_host::ResearchHost) -> bool,
    ) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            research.sync(view);
            let _ = research.poll();
            if want(research) {
                return;
            }
            assert!(std::time::Instant::now() < deadline, "research never reached the state: {:?}", research.ui());
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn chip_is_hidden_until_research_reports() {
        let view = test_support::research_view();
        let mut space = sources_at(&view, 1.0);
        let mut h = Headless::new();
        h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
        let shapes = h.frame(&mut space, &view, canvas(), 0.02, Vec::new());
        assert_eq!(chip_of(&shapes), None, "no status, no chip");
        assert!(!text_shapes(&shapes).iter().any(|(t, _)| t.galley.text() == "Research idle"));

        space.set_research(idle_ui());
        h.frame(&mut space, &view, canvas(), 0.04, Vec::new());
        let shapes = h.frame(&mut space, &view, canvas(), 0.06, Vec::new());
        let chip = chip_of(&shapes).expect("the chip");
        assert_near(chip.right_top(), canvas().right_top() + egui::vec2(-16.0, 16.0), 0.01);
        assert_eq!(chip.height(), 28.0);
        let pill = rects(&shapes).into_iter().find(|r| r.rect == chip).unwrap();
        assert_eq!(pill.stroke, egui::Stroke::new(1.0, crate::RULE_LINE), "the idle outline");
        let texts = chip_texts(&shapes);
        assert!(texts.contains(&("Research idle".into(), crate::MUTED)), "{texts:?}");
        assert!(texts.contains(&("0/30".into(), crate::FAINT)), "{texts:?}");
        // The idle ring: a 1.2 MUTED circle inside the chip's left padding.
        let ring = shapes.iter().any(|s| match s {
            egui::epaint::Shape::Circle(c) => {
                c.fill == Color32::TRANSPARENT
                    && c.stroke == egui::Stroke::new(1.2, crate::MUTED)
                    && (c.center.x - (chip.left() + 12.0)).abs() < 0.01
                    && (c.center.y - chip.center().y).abs() < 0.01
            }
            _ => false,
        });
        assert!(ring, "the hollow ring");

        // Hidden while the vault loads, whatever research says.
        let loading = VaultView { status: VaultStatus::Loading, snapshot: None };
        let mut space = Space::default();
        space.set_research(idle_ui());
        let mut h = Headless::new();
        h.frame(&mut space, &loading, canvas(), 0.0, Vec::new());
        let shapes = h.frame(&mut space, &loading, canvas(), 0.02, Vec::new());
        assert_eq!(chip_of(&shapes), None);
    }

    #[test]
    fn pause_from_the_chip_reaches_the_worker_and_back() {
        use crate::research_host::test_support::{RouteHttp, fake_host, keyless};
        use tapestry_research::{FakeClock, ResearchStatus};

        let (root, _host, view) = research_host("chip-pause");
        let clock = Arc::new(FakeClock::new(RESEARCH_T0, 0));
        let mut research = fake_host(clock.clone(), RouteHttp::good(), keyless);
        poll_until(&mut research, &view, |r| r.status().is_some());
        let mut space = sources_at(&view, 1.0);
        // Writing in the user's note, with it selected.
        space.selection = Some(Selection::Card(OWN.into()));
        let index = index_of(&view);
        space.request_edit(&index, OWN, EditCursor::End);
        assert_eq!(space.editing(), Some(OWN));
        let mut h = Headless::new();
        research_frame(&mut h, &mut space, &view, &mut research, 0.0, Vec::new());
        let shapes = research_frame(&mut h, &mut space, &view, &mut research, 0.02, Vec::new());
        assert!(chip_texts(&shapes).iter().any(|(t, _)| t == "Research idle"), "{:?}", chip_texts(&shapes));
        assert!(h.ctx.memory(|m| m.has_focus(edit::editor_id(OWN))), "the editor has the keys");

        // A click on the chip opens the popover; the canvas sees nothing.
        let at = chip_of(&shapes).unwrap().center();
        research_frame(&mut h, &mut space, &view, &mut research, 0.04, click_at(at, true));
        research_frame(&mut h, &mut space, &view, &mut research, 0.06, click_at(at, false));
        assert!(space.popover_open);
        let shapes = research_frame(&mut h, &mut space, &view, &mut research, 0.08, Vec::new());
        let still = |space: &Space| {
            assert_eq!(space.editing(), Some(OWN), "edit mode stays");
            assert_eq!(space.selection(), Some(&Selection::Card(OWN.into())), "the selection stays");
            assert!(space.outbox.is_empty(), "the canvas saw no click");
        };
        still(&space);
        let pill = rects(&shapes).into_iter().find(|r| Some(r.rect) == chip_of(&shapes)).unwrap();
        assert_eq!(pill.stroke, egui::Stroke::new(1.6, crate::INK), "the open outline");
        research_frame(&mut h, &mut space, &view, &mut research, 0.10, Vec::new());
        assert!(h.ctx.memory(|m| m.has_focus(edit::editor_id(OWN))), "opening never takes the editor's keys");

        // Pause research: exactly one Pause(true).
        let pause = text_center(&shapes, chip::COPY_PAUSE);
        research_frame(&mut h, &mut space, &view, &mut research, 0.12, click_at(pause, true));
        research_frame(&mut h, &mut space, &view, &mut research, 0.14, click_at(pause, false));
        assert_eq!(space.take_research_intents(), vec![ResearchIntent::Pause(true)]);
        still(&space);
        research_frame(&mut h, &mut space, &view, &mut research, 0.16, Vec::new());
        assert!(space.take_research_intents().is_empty(), "one per change");
        research.pause(true);
        poll_until(&mut research, &view, |r| r.status() == Some(&ResearchStatus::Paused));
        let shapes = research_frame(&mut h, &mut space, &view, &mut research, 0.18, Vec::new());
        let chip = chip_of(&shapes).unwrap();
        assert!(chip_texts(&shapes).contains(&("Paused".into(), crate::MUTED)), "{:?}", chip_texts(&shapes));
        let bars: Vec<egui::Rect> = rects(&shapes)
            .into_iter()
            .filter(|r| r.fill == crate::MUTED && chip.contains_rect(r.rect))
            .map(|r| r.rect)
            .collect();
        assert_eq!(bars.len(), 2, "the pause bars: {bars:?}");
        assert!(bars.iter().all(|b| b.size() == egui::vec2(2.0, 8.0)));
        assert!((bars[1].left() - bars[0].right() - 2.0).abs() < 0.01, "2 apart");
        still(&space);
        assert!(tapestry_research::state::State::load(&root).paused, "state.json holds the pause");

        // A new worker over the same vault starts paused.
        drop(research);
        let mut again = fake_host(clock.clone(), RouteHttp::good(), keyless);
        poll_until(&mut again, &view, |r| r.status().is_some());
        assert_eq!(again.status(), Some(&ResearchStatus::Paused));
        let mut fresh = sources_at(&view, 1.0);
        let mut h = Headless::new();
        research_frame(&mut h, &mut fresh, &view, &mut again, 0.0, Vec::new());
        let shapes = research_frame(&mut h, &mut fresh, &view, &mut again, 0.02, Vec::new());
        assert!(chip_texts(&shapes).iter().any(|(t, _)| t == "Paused"));
        drop(again);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// The research fixture at zoom 1 with the chip idle and its popover open.
    fn popover_on(view: &VaultView, ui: ResearchUi) -> (Space, Headless, Vec<egui::epaint::Shape>) {
        let mut space = sources_at(view, 1.0);
        space.set_research(ui);
        space.open_research_popover();
        let mut h = Headless::new();
        h.frame(&mut space, view, canvas(), 0.0, Vec::new());
        let shapes = h.frame(&mut space, view, canvas(), 0.02, Vec::new());
        assert!(space.popover_open);
        (space, h, shapes)
    }

    fn text_event(text: &str) -> egui::Event {
        egui::Event::Text(text.to_owned())
    }

    #[test]
    fn popover_rows_sit_below_the_chip_and_wrap_inside() {
        let view = test_support::research_view();
        let (space, _h, shapes) = popover_on(&view, idle_ui());
        let chip = space.chip_at.unwrap();
        let pop = space.popover_rect.unwrap();
        assert!((pop.width() - chip::POPOVER_W).abs() < 0.5, "{pop:?}");
        assert!((pop.right() - chip.right()).abs() < 0.5, "right-aligned with the chip");
        assert!((pop.top() - (chip.bottom() + 8.0)).abs() < 0.5, "8 below the chip");
        let texts: Vec<String> = text_shapes(&shapes)
            .into_iter()
            .filter(|(_, r)| pop.contains_rect(*r))
            .map(|(t, _)| t.galley.text().to_owned())
            .collect();
        for want in [
            chip::status_sentence(&tapestry_research::ResearchStatus::Idle),
            chip::usage_line(0, 30),
            chip::COPY_PAUSE.to_owned(),
            chip::COPY_CAP_LABEL.to_owned(),
            "30".to_owned(),
            "2 suggested sources waiting".to_owned(),
            chip::COPY_SHOW.to_owned(),
            chip::disclosure(false),
        ] {
            assert!(texts.contains(&want), "{want:?} missing from {texts:?}");
        }
        // Long sentences wrap within the 248 px inner width, never scroll.
        for (t, r) in text_shapes(&shapes) {
            if pop.contains_rect(r) {
                assert!(r.width() <= 248.5, "{:?} is {} wide", t.galley.text(), r.width());
            }
        }
        let (_, sentence) = text_shapes(&shapes)
            .into_iter()
            .find(|(t, _)| t.galley.text().starts_with("Research is on."))
            .unwrap();
        assert!(sentence.height() > 30.0, "the idle sentence wraps");
        // The hairline between the rows and the disclosure.
        assert!(
            shapes.iter().any(|s| matches!(s, egui::epaint::Shape::LineSegment { stroke, .. }
                if *stroke == egui::Stroke::new(1.0, crate::RULE_LINE).into())),
            "the RULE_LINE hairline"
        );
        // With a Tavily key the disclosure says so.
        let (_, _, shapes) = popover_on(&view, ResearchUi { tavily: true, ..idle_ui() });
        assert!(text_shapes(&shapes).iter().any(|(t, _)| t.galley.text() == chip::disclosure(true)));
        // With no suggested card the waiting row is gone.
        let kept_only = test_support::research_view_with(&[]);
        let index = index_of(&kept_only);
        let mut space = sources_at(&kept_only, 1.0);
        space.source_overlay.insert(SPRING.into(), SourceOverlay::Dismissed);
        space.source_overlay.insert(DRAWING.into(), SourceOverlay::Dismissed);
        assert!(index.notes.contains_key(SPRING));
        space.set_research(idle_ui());
        space.open_research_popover();
        let mut h = Headless::new();
        h.frame(&mut space, &kept_only, canvas(), 0.0, Vec::new());
        let shapes = h.frame(&mut space, &kept_only, canvas(), 0.02, Vec::new());
        assert!(!text_shapes(&shapes).iter().any(|(t, _)| t.galley.text().contains("waiting")));
        assert!(!text_shapes(&shapes).iter().any(|(t, _)| t.galley.text() == chip::COPY_SHOW));
    }

    #[test]
    fn cap_field_sends_once_on_release() {
        let view = test_support::research_view();
        let (mut space, mut h, _) = popover_on(&view, idle_ui());
        let field = space.cap_field.unwrap();
        let mut t = 0.04;
        let mut shown = Vec::new();
        let mut step = |space: &mut Space, h: &mut Headless, events: Vec<egui::Event>| {
            shown = h.frame(space, &view, canvas(), t, events);
            t += 0.02;
            (space.take_research_intents(), shown.clone())
        };
        let mut step = |space: &mut Space, h: &mut Headless, events: Vec<egui::Event>| step(space, h, events).0;

        // A drag: nothing while it moves, one SetCap on release.
        let from = field.center();
        assert!(step(&mut space, &mut h, click_at(from, true)).is_empty());
        for i in 1..=8 {
            let at = from + egui::vec2(10.0 * i as f32, 0.0);
            assert!(step(&mut space, &mut h, pointer(at, None)).is_empty(), "a SetCap while dragging");
        }
        let sent = step(&mut space, &mut h, click_at(from + egui::vec2(80.0, 0.0), false));
        assert_eq!(sent.len(), 1, "{sent:?}");
        let ResearchIntent::SetCap(n) = sent[0] else { panic!("{sent:?}") };
        assert!((1..=100).contains(&n) && n != 30, "{n}");
        assert!(space.popover_open, "dragging the field keeps the popover");
        // The new value shows at once, before the worker answers.
        assert!(step(&mut space, &mut h, Vec::new()).is_empty());
        assert_eq!(space.cap_sent, Some(n));
        assert_eq!(space.research_ui.cap, 30, "no worker answered");

        // Typed values are clamped and sent once, on Enter.
        let field = space.cap_field.unwrap();
        for (typed, want) in [("0", 1), ("250", 100)] {
            assert!(step(&mut space, &mut h, click_at(field.center(), true)).is_empty());
            assert!(step(&mut space, &mut h, click_at(field.center(), false)).is_empty());
            assert!(step(&mut space, &mut h, Vec::new()).is_empty());
            assert!(step(&mut space, &mut h, vec![text_event(typed)]).is_empty(), "nothing while typing");
            let mut sent = step(&mut space, &mut h, vec![key(egui::Key::Enter)]);
            sent.extend(step(&mut space, &mut h, Vec::new()));
            assert_eq!(sent, vec![ResearchIntent::SetCap(want)], "typed {typed}");
        }
        // Frames with no change send nothing.
        for _ in 0..10 {
            assert!(step(&mut space, &mut h, Vec::new()).is_empty());
        }
    }

    #[test]
    fn lowering_the_cap_shows_out_of_searches_in_the_chip() {
        use crate::research_host::test_support::{RouteHttp, fake_host, keyless};
        use tapestry_research::{FakeClock, ResearchStatus};

        let (root, _host, view) = research_host("chip-cap");
        let clock = Arc::new(FakeClock::new(RESEARCH_T0, 0));
        let mut research = fake_host(clock.clone(), RouteHttp::good(), keyless);
        poll_until(&mut research, &view, |r| r.status().is_some());
        research.edited(OWN.into(), format!("{}{GRAPHS}", index_of(&view).notes[OWN].text));
        clock.advance(3000);
        poll_until(&mut research, &view, |r| {
            r.counters() == (1, 30) && r.status() == Some(&ResearchStatus::Idle)
        });
        let mut space = sources_at(&view, 1.0);
        let mut h = Headless::new();
        research_frame(&mut h, &mut space, &view, &mut research, 0.0, Vec::new());
        let shapes = research_frame(&mut h, &mut space, &view, &mut research, 0.01, Vec::new());
        assert!(chip_texts(&shapes).contains(&("1/30".into(), crate::FAINT)), "{:?}", chip_texts(&shapes));

        forward(&research, vec![ResearchIntent::SetCap(1)]);
        poll_until(&mut research, &view, |r| r.status() == Some(&ResearchStatus::OutOfSearches));
        let shapes = research_frame(&mut h, &mut space, &view, &mut research, 0.02, Vec::new());
        let texts = chip_texts(&shapes);
        assert!(texts.contains(&("Out of searches".into(), crate::INK)), "{texts:?}");
        assert!(texts.contains(&("1/1".into(), crate::FAINT)), "{texts:?}");
        assert_eq!(space.notice, None, "never a notice");
        let state = tapestry_research::state::State::load(&root);
        assert_eq!((state.today, state.cap), (1, 1), "the cap and count are saved");
        drop(research);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn show_flies_to_the_newest_suggestion() {
        let view = test_support::research_view();
        let (mut space, mut h, shapes) = popover_on(&view, idle_ui());
        assert!(space.selection().is_none());
        let index = index_of(&view);
        let want = space.target_camera(&index, &Resolved::Note(DRAWING.into()), canvas());
        let show = text_center(&shapes, chip::COPY_SHOW);
        h.frame(&mut space, &view, canvas(), 0.04, click_at(show, true));
        h.frame(&mut space, &view, canvas(), 0.06, click_at(show, false));
        assert!(space.take_research_intents().is_empty(), "Show is the space's own");
        h.frame(&mut space, &view, canvas(), 0.08, Vec::new());
        let fly = space.fly.clone().expect("a fly");
        assert_eq!(fly.to, want, "to Graph drawing, found last");
        assert_eq!(space.selection(), Some(&Selection::Card(DRAWING.into())));
        assert!(!space.popover_open);
    }

    #[test]
    fn breadcrumb_never_overlaps_the_chip() {
        let names: Vec<String> = (1..=6).map(|i| format!("Long folder name no{i}")).collect();
        assert_eq!(names.iter().map(|n| n.chars().count()).sum::<usize>(), 120);
        let mut folders = Vec::new();
        let mut rel = String::new();
        for name in &names {
            rel = if rel.is_empty() { name.clone() } else { format!("{rel}/{name}") };
            folders.push(rel.clone());
        }
        let deepest = rel.clone();
        let card = format!("{deepest}/Card.md");
        let folder_refs: Vec<&str> = folders.iter().map(String::as_str).collect();
        let view = view_of(&folder_refs, vec![(card.as_str(), "---\nx: 0\ny: 0\n---\nA card.\n")]);
        let mut space = Space::default();
        space.prepare(&view, canvas(), 0.0);
        space.camera = Camera::fit_folder(&space.frames, &deepest, canvas(), 0.9);
        space.prepare(&view, canvas(), 0.0);
        assert_eq!(space.camera.focus, deepest);
        let (_, slot) = workspace_overlay_rects(canvas(), false, true);
        let slot = slot.unwrap();
        for status in [
            tapestry_research::ResearchStatus::Idle,
            tapestry_research::ResearchStatus::ProviderExhausted("wikipedia"),
        ] {
            space.set_research(ResearchUi { status: Some(status), ..ResearchUi::default() });
            let mut h = Headless::new();
            h.frame(&mut space, &view, canvas(), 0.0, Vec::new());
            let shapes = h.frame(&mut space, &view, canvas(), 0.02, Vec::new());
            let chip = chip_of(&shapes).expect("the chip");
            let crumbs: Vec<(String, egui::Rect)> = text_shapes(&shapes)
                .into_iter()
                .filter(|(_, r)| slot.expand(2.0).contains_rect(*r) && !chip.intersects(*r))
                .map(|(t, r)| (t.galley.text().to_owned(), r))
                .collect();
            assert!(crumbs.iter().any(|(t, _)| t == "Long folder name no6"), "{crumbs:?}");
            for (text, r) in &crumbs {
                assert!(r.right() <= chip.left() - 16.0 + 0.5, "{text:?} ends at {} by the chip at {}", r.right(), chip.left());
            }
        }
    }

    #[test]
    fn esc_closes_the_research_popover_first() {
        let view = test_support::research_view();
        let (mut space, mut h, _) = popover_on(&view, idle_ui());
        space.selection = Some(Selection::Card(OWN.into()));
        space.cancel();
        assert!(!space.popover_open, "Esc closes the popover");
        assert_eq!(space.selection(), Some(&Selection::Card(OWN.into())), "and keeps the selection");
        space.cancel();
        assert_eq!(space.selection(), None);

        // Esc while writing in a card closes the popover before edit mode.
        let index = index_of(&view);
        space.open_research_popover();
        space.request_edit(&index, OWN, EditCursor::End);
        h.frame(&mut space, &view, canvas(), 0.04, Vec::new());
        h.frame(&mut space, &view, canvas(), 0.06, vec![key(egui::Key::Escape)]);
        assert!(!space.popover_open);
        assert_eq!(space.editing(), Some(OWN), "edit mode stays for the next Esc");

        // A click outside the popover and the chip closes it; a second
        // click on the chip does too.
        space.cancel();
        space.open_research_popover();
        h.frame(&mut space, &view, canvas(), 0.08, Vec::new());
        let outside = empty_point_in(&space, "Topic");
        h.frame(&mut space, &view, canvas(), 0.10, click_at(outside, true));
        h.frame(&mut space, &view, canvas(), 0.12, click_at(outside, false));
        assert!(!space.popover_open, "a click outside closes it");
        let chip = space.chip_at.unwrap().center();
        h.frame(&mut space, &view, canvas(), 0.50, click_at(chip, true));
        h.frame(&mut space, &view, canvas(), 0.52, click_at(chip, false));
        assert!(space.popover_open, "the chip opens it");
        h.frame(&mut space, &view, canvas(), 0.90, click_at(chip, true));
        h.frame(&mut space, &view, canvas(), 0.92, click_at(chip, false));
        assert!(!space.popover_open, "a second click closes it");
    }
}
