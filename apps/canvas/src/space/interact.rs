//! The canvas gesture state machine: pointer gestures in, intents out.
//!
//! Pure: no egui context and no files. A drag only changes the in-memory
//! overlay; a release sends at most one write, and only when the rect
//! changed after the one-decimal rounding a write uses (research Pattern 5).

use std::collections::{HashMap, HashSet};

use eframe::egui;
use egui::Pos2;
use glam::DVec2;
use tapestry_vault::frontmatter::splice_layout;
use tapestry_vault::index::key;
use tapestry_vault::layout::{self, CARD_H, CARD_W};
use tapestry_vault::{LayoutPatch, VaultCmd, VaultIndex};

use super::Selection;
use super::cards::is_link_block;
use super::describe::{DescribeMode, DescribeOutcome, DescriptionField};
use super::pick::{CardPart, Hit};
use super::sources::{CardLook, FooterButton};

/// The resize clamp, in local units (UI-SPEC: padding, title, rule, one line).
pub const MIN_CARD_W: f64 = 120.0;
pub const MIN_CARD_H: f64 = 80.0;
/// Pointer travel before a press becomes a drag (egui's `max_click_dist`).
pub const DRAG_START_PX: f32 = 6.0;
/// The auto-pan band inside the canvas edge, and the speed at the edge.
pub const AUTO_PAN_BAND: f32 = 32.0;
pub const AUTO_PAN_MAX: f32 = 800.0;

/// What a write does, named as the undo notice names it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Op {
    CreateNote,
    MoveCard,
    ResizeCard,
    Connect,
    EditDescription,
    RemoveConnection,
    MoveFolder,
    /// A suggested source card made the user's own (CR-1).
    KeepSource,
    /// A suggested source card sent to the trash for good (CR-2).
    DismissSource,
    /// A note moved into the vault trash.
    DeleteNote,
}

impl Op {
    pub fn label(self) -> &'static str {
        match self {
            Op::CreateNote => "create note",
            Op::MoveCard => "move card",
            Op::ResizeCard => "resize card",
            Op::Connect => "connect",
            Op::EditDescription => "edit description",
            Op::RemoveConnection => "remove connection",
            Op::MoveFolder => "move folder",
            Op::KeepSource => "keep source",
            Op::DismissSource => "dismiss source",
            Op::DeleteNote => "delete note",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum WriteKind {
    Edit(Op),
    Undo(Op),
    Redo(Op),
    SaveBody { rel: String },
    /// Source cards research found, prompted by `prompting_rel`: never an
    /// undo entry, a selection or a camera move.
    Research { prompting_rel: String },
    /// The deferred `^id` of a Keep whose prompting note was open in the
    /// editor: it joins that keep's undo entry when that is still on top.
    Anchor { card: String },
}

/// One batch for the worker's Store.
#[derive(Debug, Clone, PartialEq)]
pub struct WriteRequest {
    pub kind: WriteKind,
    pub cmds: Vec<VaultCmd>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum CanvasIntent {
    Write(WriteRequest),
    Select(Option<Selection>),
    /// Move the camera by a screen delta (a pan drag).
    PanBy(egui::Vec2),
    /// Open the in-card editor of `rel`.
    Edit { rel: String, cursor: EditCursor },
    /// Leave edit mode, flushing the save.
    ExitEdit,
    /// Fly to `folder`, fitted to FOLDER_FIT of the canvas.
    FlyFit { folder: String },
    /// Keep, Dismiss or Open link on the source card `rel` (a footer
    /// click; the card menu and the palette call the same entry point).
    SourceAction { rel: String, action: SourceAction },
}

/// What can be done to a source card (UI-SPEC Keep, Dismiss and Open link).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SourceAction {
    Keep,
    Dismiss,
    OpenLink,
}

impl SourceAction {
    /// The action of a footer button.
    pub fn of(button: FooterButton) -> Self {
        match button {
            FooterButton::Keep => SourceAction::Keep,
            FooterButton::Dismiss => SourceAction::Dismiss,
            FooterButton::OpenLink => SourceAction::OpenLink,
        }
    }
}

/// Where the cursor starts when a card opens for editing.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditCursor {
    End,
    /// A char index into the body.
    Char(usize),
}

/// Enter with the keyboard free: a selected card opens for editing with
/// the cursor at the end of its body.
pub fn on_enter(selection: Option<&Selection>) -> Vec<CanvasIntent> {
    match selection {
        Some(Selection::Card(rel)) => vec![CanvasIntent::Edit {
            rel: rel.clone(),
            cursor: EditCursor::End,
        }],
        _ => Vec::new(),
    }
}

/// A press while `edited` (a screen rect) is the card being edited: outside
/// it, edit mode ends before the press is handled; inside, the editor has
/// the pointer and the canvas does nothing (`None`).
pub fn press_while_editing(pos: Pos2, edited: egui::Rect) -> Option<CanvasIntent> {
    (!edited.contains(pos)).then_some(CanvasIntent::ExitEdit)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointerButton {
    Primary,
    Middle,
    Secondary,
}

impl PointerButton {
    pub fn from_egui(button: egui::PointerButton) -> Option<Self> {
        match button {
            egui::PointerButton::Primary => Some(Self::Primary),
            egui::PointerButton::Middle => Some(Self::Middle),
            egui::PointerButton::Secondary => Some(Self::Secondary),
            egui::PointerButton::Extra1 | egui::PointerButton::Extra2 => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gesture {
    Press {
        pos: Pos2,
        button: PointerButton,
        time: f64,
    },
    Move {
        pos: Pos2,
        time: f64,
    },
    Release {
        pos: Pos2,
        time: f64,
    },
    DoubleClick {
        pos: Pos2,
    },
    /// A press and release in place (tests; `Space::show` sends presses
    /// and releases).
    #[cfg(test)]
    Click {
        pos: Pos2,
    },
}

/// A card as the gesture sees it at drag start.
#[derive(Debug, Clone, PartialEq)]
pub struct CardAt {
    pub folder: String,
    /// The folder-local rect it is drawn at (placement memo included).
    pub rect: layout::Rect,
    /// No x/y in its frontmatter: the rect is a computed placement.
    pub computed: bool,
}

/// A folder as a header drag sees it at drag start.
#[derive(Debug, Clone, PartialEq)]
pub struct FolderAt {
    /// The folder its `world-x`/`world-y` are measured in.
    pub parent: String,
    /// Its origin in `parent`'s local units (drag overlay included).
    pub origin: (f64, f64),
    /// Its scale relative to `parent`, written back as `world-scale`.
    pub level_scale: f64,
}

/// What the state machine needs to know about the canvas.
pub trait Place {
    fn card(&self, rel: &str) -> Option<CardAt>;
    /// A non-root folder's place in its parent.
    fn folder(&self, rel: &str) -> Option<FolderAt>;
    /// A screen point in `folder`'s local units.
    fn local(&self, folder: &str, pos: Pos2) -> DVec2;
    /// What is under a screen point (the canvas's one `pick`).
    fn hit(&self, pos: Pos2) -> Hit;
    /// The snapshot the canvas is drawn from.
    fn index(&self) -> &VaultIndex;
    /// The connection a `Hit::Edge` or `Hit::EdgeLabel` names.
    fn edge(&self, link: usize) -> Option<EdgeRef>;
}

/// A drawn connection by the note it is written in and its byte span
/// there, which name it across snapshots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EdgeRef {
    pub source: String,
    pub span: std::ops::Range<usize>,
    pub description: Option<String>,
}

/// Where a link drag would connect: a note, and the first line of the
/// anchorable block the drop snapped to (`None`: the whole note).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LinkTarget {
    pub rel: String,
    pub line: Option<usize>,
}

/// The description field of a connection being made or described again.
#[derive(Debug, Clone, PartialEq)]
pub enum Describe {
    /// A drop being described: line `line` of `source_rel` to `target`.
    Connect {
        source_rel: String,
        line: usize,
        target: LinkTarget,
        field: DescriptionField,
    },
    /// The description of the link at `span` in `source`, prefilled.
    Edit {
        source: String,
        span: std::ops::Range<usize>,
        field: DescriptionField,
    },
}

impl Describe {
    pub fn field_mut(&mut self) -> &mut DescriptionField {
        match self {
            Describe::Connect { field, .. } | Describe::Edit { field, .. } => field,
        }
    }
}

/// What can be done to a selected connection (UI-SPEC Edge actions).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EdgeAction {
    /// Enter, a double-click on the label, or the menu's first item.
    EditDescription,
    /// Delete or Backspace, or the menu's second item.
    Remove,
}

/// The edge context menu, in order (UI-SPEC copy).
pub fn edge_menu_items() -> [&'static str; 2] {
    ["Edit description", "Remove connection"]
}

/// The action of each edge menu item, in the order of [`edge_menu_items`].
pub const EDGE_MENU_ACTIONS: [EdgeAction; 2] = [EdgeAction::EditDescription, EdgeAction::Remove];

/// The card context menu of a source card, in order (UI-SPEC copy): a
/// suggested card keeps or dismisses; any source card opens its link when
/// it is http(s). Normal notes have no card menu (empty).
pub fn source_menu_items(look: CardLook, openable: bool) -> Vec<(&'static str, SourceAction)> {
    let mut items = Vec::new();
    if look == CardLook::Suggested {
        items.push(("Keep source", SourceAction::Keep));
        items.push(("Dismiss source", SourceAction::Dismiss));
    }
    if look.is_source() && openable {
        items.push(("Open link", SourceAction::OpenLink));
    }
    items
}

/// The key that acts on a selected connection with the keyboard free.
pub fn edge_key_action(key: egui::Key) -> Option<EdgeAction> {
    match key {
        egui::Key::Enter => Some(EdgeAction::EditDescription),
        egui::Key::Delete | egui::Key::Backspace => Some(EdgeAction::Remove),
        _ => None,
    }
}

/// The first line of the anchorable block (paragraph, list item, quote,
/// callout or table) nearest file line `line` of `text` by line distance,
/// ties to the earlier block; `None` when the note has none.
pub fn anchorable_line(text: &str, line: usize) -> Option<usize> {
    tapestry_vault::blocks::segment(text)
        .into_iter()
        .filter(|b| is_link_block(b.kind) && !b.lines.is_empty())
        .min_by_key(|b| {
            let distance = if b.lines.contains(&line) {
                0
            } else if line < b.lines.start {
                b.lines.start - line
            } else {
                line - (b.lines.end - 1)
            };
            (distance, b.lines.start)
        })
        .map(|b| b.lines.start)
}

/// The drop target a hit names during a link drag from `source`: any other
/// note's card; a body line snaps to its nearest anchorable block, the
/// title or an unknown line links the whole note.
fn link_target(hit: &Hit, source: &str, index: &VaultIndex) -> Option<LinkTarget> {
    let Hit::Card { rel, part } = hit else {
        return None;
    };
    if rel.eq_ignore_ascii_case(source) {
        return None;
    }
    let note = index.notes.get(rel)?;
    let line = match part {
        CardPart::Body { line: Some(line) } | CardPart::Port { line } => {
            anchorable_line(&note.text, *line)
        }
        CardPart::Title
        | CardPart::Body { line: None }
        | CardPart::Resize
        | CardPart::Footer { .. } => None,
    };
    Some(LinkTarget {
        rel: rel.clone(),
        line,
    })
}

#[derive(Debug, Clone, Default, PartialEq)]
enum Drag {
    #[default]
    None,
    /// Pressed, not yet moved DRAG_START_PX.
    Pending {
        hit: Hit,
        start: Pos2,
        button: PointerButton,
    },
    Pan {
        last: Pos2,
    },
    MoveCard {
        rel: String,
        folder: String,
        /// The pressed point minus the card's top-left, in local units.
        grab: DVec2,
        start: layout::Rect,
    },
    Resize {
        rel: String,
        folder: String,
        press: DVec2,
        start: layout::Rect,
        computed: bool,
    },
    /// A folder region dragged by its header.
    MoveFolder {
        folder: String,
        parent: String,
        /// The pressed point minus the folder's origin, in parent-local units.
        grab: DVec2,
        start: (f64, f64),
        level_scale: f64,
    },
    /// Pressed on a source card's footer button: it acts on a release
    /// within DRAG_START_PX, and never moves, pans or selects.
    Footer {
        rel: String,
        button: FooterButton,
        start: Pos2,
        /// The pointer went DRAG_START_PX or more from `start`.
        strayed: bool,
    },
    /// From the port of line `line` of `source_rel` (pressed at `from`).
    Link {
        source_rel: String,
        line: usize,
        from: Pos2,
        over: Option<LinkTarget>,
    },
}

/// The pointer state of the canvas and the transient card overlay.
#[derive(Debug, Default)]
pub struct Interaction {
    drag: Drag,
    /// Live and in-flight card rects in folder-local units, by rel. Only
    /// this changes while a card is dragged.
    pub overlay: HashMap<String, layout::Rect>,
    /// Live and in-flight folder origins in their parent's local units, by
    /// folder rel (the same rules as `overlay`).
    pub folder_overlay: HashMap<String, (f64, f64)>,
    pointer: Option<Pos2>,
    /// The description field of a connection being made, while open.
    pub describe: Option<Describe>,
}

/// One decimal, as `frontmatter::format_num` writes it.
fn round1(v: f64) -> f64 {
    let r = (v * 10.0).round() / 10.0;
    if r.is_finite() { r } else { v }
}

impl Interaction {
    /// A button press over `hit`. A second button while one is held is ignored.
    pub fn on_press(&mut self, hit: Hit, pos: Pos2, button: PointerButton) {
        if self.drag != Drag::None || !pos.is_finite() {
            return;
        }
        self.pointer = Some(pos);
        self.drag = match (button, &hit) {
            // A port starts a link drag at once.
            (
                PointerButton::Primary,
                Hit::Card {
                    rel,
                    part: CardPart::Port { line },
                },
            ) => Drag::Link {
                source_rel: rel.clone(),
                line: *line,
                from: pos,
                over: None,
            },
            (
                PointerButton::Primary,
                Hit::Card {
                    rel,
                    part: CardPart::Footer { button },
                },
            ) => Drag::Footer {
                rel: rel.clone(),
                button: *button,
                start: pos,
                strayed: false,
            },
            (PointerButton::Primary | PointerButton::Middle, _) => Drag::Pending {
                hit,
                start: pos,
                button,
            },
            (PointerButton::Secondary, _) => Drag::None,
        };
    }

    /// A pointer move: no write is ever sent from here.
    pub fn on_move(&mut self, pos: Pos2, place: &dyn Place) -> Vec<CanvasIntent> {
        if !pos.is_finite() {
            return Vec::new();
        }
        self.pointer = Some(pos);
        if let Drag::Footer { start, strayed, .. } = &mut self.drag
            && (pos - *start).length() >= DRAG_START_PX
        {
            *strayed = true;
        }
        if let Drag::Pending { hit, start, button } = &self.drag {
            if (pos - *start).length() < DRAG_START_PX {
                return Vec::new();
            }
            let start = *start;
            self.drag = match (button, hit) {
                (PointerButton::Middle, _) => Drag::Pan { last: start },
                (_, Hit::Card { rel, part: CardPart::Title | CardPart::Body { .. } }) => {
                    match self.card(rel, place) {
                        Some(card) => {
                            let at = place.local(&card.folder, start);
                            Drag::MoveCard {
                                rel: rel.clone(),
                                grab: at - DVec2::new(card.rect.x, card.rect.y),
                                folder: card.folder,
                                start: card.rect,
                            }
                        }
                        None => Drag::None,
                    }
                }
                (_, Hit::FolderHeader { folder }) => match self.folder(folder, place) {
                    Some(at) => {
                        let p = place.local(&at.parent, start);
                        Drag::MoveFolder {
                            folder: folder.clone(),
                            grab: p - DVec2::new(at.origin.0, at.origin.1),
                            parent: at.parent,
                            start: at.origin,
                            level_scale: at.level_scale,
                        }
                    }
                    None => Drag::Pan { last: start },
                },
                (_, Hit::Card { rel, part: CardPart::Resize }) => match self.card(rel, place) {
                    Some(card) => Drag::Resize {
                        rel: rel.clone(),
                        press: place.local(&card.folder, start),
                        folder: card.folder,
                        start: card.rect,
                        computed: card.computed,
                    },
                    None => Drag::None,
                },
                // Dragging empty canvas, a frame body or a connection pans.
                (_, Hit::Empty { .. } | Hit::Edge { .. } | Hit::EdgeLabel { .. }) => {
                    Drag::Pan { last: start }
                }
                _ => Drag::None,
            };
        }
        match &mut self.drag {
            Drag::Pan { last } => {
                let delta = pos - *last;
                *last = pos;
                if delta == egui::Vec2::ZERO {
                    Vec::new()
                } else {
                    vec![CanvasIntent::PanBy(delta)]
                }
            }
            Drag::MoveCard {
                rel,
                folder,
                grab,
                start,
                ..
            } => {
                let p = place.local(folder, pos) - *grab;
                if p.is_finite() {
                    let r = layout::Rect {
                        x: p.x,
                        y: p.y,
                        ..*start
                    };
                    self.overlay.insert(rel.clone(), r);
                }
                Vec::new()
            }
            Drag::Resize {
                rel,
                folder,
                press,
                start,
                ..
            } => {
                let d = place.local(folder, pos) - *press;
                if d.is_finite() {
                    let r = layout::Rect {
                        w: (start.w + d.x).max(MIN_CARD_W),
                        h: (start.h + d.y).max(MIN_CARD_H),
                        ..*start
                    };
                    self.overlay.insert(rel.clone(), r);
                }
                Vec::new()
            }
            Drag::MoveFolder {
                folder,
                parent,
                grab,
                ..
            } => {
                let p = place.local(parent, pos) - *grab;
                if p.is_finite() {
                    self.folder_overlay.insert(folder.clone(), (p.x, p.y));
                }
                Vec::new()
            }
            Drag::Link {
                source_rel, over, ..
            } => {
                *over = link_target(&place.hit(pos), source_rel, place.index());
                Vec::new()
            }
            Drag::None | Drag::Pending { .. } | Drag::Footer { .. } => Vec::new(),
        }
    }

    /// The button went up: a click selects, a pan ends, a card move or
    /// resize sends one SetLayout when its rounded rect changed.
    pub fn on_release(&mut self, pos: Pos2, place: &dyn Place) -> Vec<CanvasIntent> {
        let mut out = self.on_move(pos, place);
        out.retain(|i| matches!(i, CanvasIntent::PanBy(_)));
        match std::mem::take(&mut self.drag) {
            Drag::None | Drag::Pan { .. } => {}
            // A click on a footer button acts; a press that strayed does nothing.
            Drag::Footer {
                rel,
                button,
                start,
                strayed,
            } => {
                if !strayed && (pos - start).length() < DRAG_START_PX {
                    out.push(CanvasIntent::SourceAction {
                        rel,
                        action: SourceAction::of(button),
                    });
                }
            }
            Drag::Pending { hit, button, .. } => {
                if button == PointerButton::Primary {
                    match hit {
                        Hit::Card { rel, .. } => {
                            out.push(CanvasIntent::Select(Some(Selection::Card(rel))))
                        }
                        Hit::Empty { .. } => out.push(CanvasIntent::Select(None)),
                        Hit::FolderHeader { folder } => {
                            out.push(CanvasIntent::Select(Some(Selection::Folder(folder))))
                        }
                        // A click on a curve or its label selects it.
                        Hit::Edge { link } | Hit::EdgeLabel { link } => {
                            if let Some(edge) = place.edge(link) {
                                out.push(CanvasIntent::Select(Some(Selection::Edge {
                                    source: edge.source,
                                    span: edge.span,
                                })));
                            }
                        }
                    }
                }
            }
            Drag::MoveCard { rel, start, .. } => {
                let now = self.overlay.get(&rel).copied().unwrap_or(start);
                let (x, y) = (round1(now.x), round1(now.y));
                if x == round1(start.x) && y == round1(start.y) {
                    self.overlay.remove(&rel);
                } else {
                    self.overlay.insert(rel.clone(), layout::Rect { x, y, ..start });
                    let patch = LayoutPatch {
                        x: Some(x),
                        y: Some(y),
                        ..Default::default()
                    };
                    out.push(layout_write(Op::MoveCard, &rel, patch));
                }
                out.push(CanvasIntent::Select(Some(Selection::Card(rel))));
            }
            Drag::Resize {
                rel,
                start,
                computed,
                ..
            } => {
                let now = self.overlay.get(&rel).copied().unwrap_or(start);
                let (w, h) = (round1(now.w), round1(now.h));
                if w == round1(start.w) && h == round1(start.h) {
                    self.overlay.remove(&rel);
                } else {
                    // A computed card also gets its x/y, so it never jumps.
                    let (x, y) = if computed {
                        (round1(start.x), round1(start.y))
                    } else {
                        (start.x, start.y)
                    };
                    self.overlay.insert(rel.clone(), layout::Rect { x, y, w, h });
                    let patch = LayoutPatch {
                        x: computed.then_some(x),
                        y: computed.then_some(y),
                        w: Some(w),
                        h: Some(h),
                        ..Default::default()
                    };
                    out.push(layout_write(Op::ResizeCard, &rel, patch));
                }
                out.push(CanvasIntent::Select(Some(Selection::Card(rel))));
            }
            // One SetFolderWorld when the rounded origin changed, at the
            // folder's current level scale.
            Drag::MoveFolder {
                folder,
                start,
                level_scale,
                ..
            } => {
                let now = self.folder_overlay.get(&folder).copied().unwrap_or(start);
                let (x, y) = (round1(now.0), round1(now.1));
                if x == round1(start.0) && y == round1(start.1) {
                    self.folder_overlay.remove(&folder);
                } else {
                    self.folder_overlay.insert(folder.clone(), (x, y));
                    out.push(CanvasIntent::Write(WriteRequest {
                        kind: WriteKind::Edit(Op::MoveFolder),
                        cmds: vec![VaultCmd::SetFolderWorld {
                            folder: folder.clone(),
                            x,
                            y,
                            scale: level_scale,
                        }],
                    }));
                }
                out.push(CanvasIntent::Select(Some(Selection::Folder(folder))));
            }
            // Over another note: describe it; anywhere else: nothing.
            Drag::Link {
                source_rel,
                line,
                over,
                ..
            } => {
                if let Some(target) = over {
                    self.describe = Some(Describe::Connect {
                        source_rel,
                        line,
                        target,
                        field: DescriptionField::new(DescribeMode::Create, ""),
                    });
                }
            }
        }
        out
    }

    /// An action on the connection `edge`: editing opens the description
    /// field prefilled with its description; removing writes RemoveLink
    /// (the link syntax goes, its text stays) with the source note's hash.
    pub fn on_edge_action(
        &mut self,
        action: EdgeAction,
        edge: &EdgeRef,
        index: &VaultIndex,
    ) -> Vec<CanvasIntent> {
        let Some(note) = index.notes.get(&edge.source) else {
            return Vec::new();
        };
        match action {
            EdgeAction::EditDescription => {
                self.drag = Drag::None;
                let text = edge.description.clone().unwrap_or_default();
                self.describe = Some(Describe::Edit {
                    source: edge.source.clone(),
                    span: edge.span.clone(),
                    field: DescriptionField::new(DescribeMode::Edit, text),
                });
                Vec::new()
            }
            EdgeAction::Remove => vec![CanvasIntent::Write(WriteRequest {
                kind: WriteKind::Edit(Op::RemoveConnection),
                cmds: vec![VaultCmd::RemoveLink {
                    rel: edge.source.clone(),
                    span: edge.span.clone(),
                    base_hash: note.hash,
                }],
            })],
        }
    }

    /// What the description field gave: a valid description writes the
    /// connection (AddLink through the Store's shared link builder, with
    /// the source note's hash) or its new description (SetLinkDescription);
    /// a cancel writes nothing.
    pub fn on_describe(&mut self, outcome: DescribeOutcome, index: &VaultIndex) -> Vec<CanvasIntent> {
        let description = match outcome {
            DescribeOutcome::Cancel => {
                self.describe = None;
                return Vec::new();
            }
            DescribeOutcome::Submit(description) => description,
        };
        // The field checks first; an invalid text keeps it open.
        if tapestry_vault::links::validate_description(&description).is_err() {
            return Vec::new();
        }
        match self.describe.take() {
            Some(Describe::Connect {
                source_rel,
                line,
                target,
                ..
            }) => {
                let Some(source) = index.notes.get(&source_rel) else {
                    return Vec::new();
                };
                vec![CanvasIntent::Write(WriteRequest {
                    kind: WriteKind::Edit(Op::Connect),
                    cmds: vec![VaultCmd::AddLink {
                        source_rel,
                        line,
                        link_path: index.link_path(&target.rel),
                        target_rel: target.rel,
                        target_line: target.line,
                        description,
                        base_hash: Some(source.hash),
                    }],
                })]
            }
            Some(Describe::Edit { source, span, .. }) => {
                let Some(note) = index.notes.get(&source) else {
                    return Vec::new();
                };
                vec![CanvasIntent::Write(WriteRequest {
                    kind: WriteKind::Edit(Op::EditDescription),
                    cmds: vec![VaultCmd::SetLinkDescription {
                        rel: source,
                        span,
                        description,
                        base_hash: note.hash,
                    }],
                })]
            }
            None => Vec::new(),
        }
    }

    /// Empty canvas or a folder frame body, in any folder: one positioned
    /// Untitled note there. A card body opens its editor at `body_char`
    /// (the painted galley's char under the pointer, else the end); a
    /// title opens it at the end; a folder header flies to fit its folder.
    /// Other hits do nothing here.
    pub fn on_double_click(
        &mut self,
        hit: &Hit,
        index: &VaultIndex,
        body_char: Option<usize>,
    ) -> Vec<CanvasIntent> {
        match hit {
            Hit::Empty { folder, local } if local.is_finite() => {
                self.drag = Drag::None;
                vec![CanvasIntent::Write(create_note_request(index, folder, *local))]
            }
            Hit::Card {
                rel,
                part: CardPart::Body { .. },
            } => {
                self.drag = Drag::None;
                let cursor = body_char.map_or(EditCursor::End, EditCursor::Char);
                vec![CanvasIntent::Edit {
                    rel: rel.clone(),
                    cursor,
                }]
            }
            Hit::Card {
                rel,
                part: CardPart::Title,
            } => {
                self.drag = Drag::None;
                vec![CanvasIntent::Edit {
                    rel: rel.clone(),
                    cursor: EditCursor::End,
                }]
            }
            Hit::FolderHeader { folder } => {
                self.drag = Drag::None;
                vec![CanvasIntent::FlyFit {
                    folder: folder.clone(),
                }]
            }
            _ => Vec::new(),
        }
    }

    /// Esc: closes an open description field, else drops a live link
    /// drag, or a card move or resize and its overlay; true when one was
    /// cancelled. A pending press or a pan just ends.
    pub fn cancel(&mut self) -> bool {
        if self.describe.take().is_some() {
            return true;
        }
        match std::mem::take(&mut self.drag) {
            Drag::MoveCard { rel, .. } | Drag::Resize { rel, .. } => {
                self.overlay.remove(&rel);
                true
            }
            Drag::MoveFolder { folder, .. } => {
                self.folder_overlay.remove(&folder);
                true
            }
            Drag::Link { .. } => true,
            Drag::None | Drag::Pending { .. } | Drag::Pan { .. } | Drag::Footer { .. } => false,
        }
    }

    /// Reapplies the last pointer position (after the camera auto-pans).
    pub fn refresh(&mut self, place: &dyn Place) {
        if let Some(pos) = self.pointer {
            self.on_move(pos, place);
        }
    }

    /// A button is down on the canvas.
    pub fn is_armed(&self) -> bool {
        self.drag != Drag::None
    }

    pub fn is_panning(&self) -> bool {
        matches!(self.drag, Drag::Pan { .. })
    }

    pub fn is_resizing(&self) -> bool {
        matches!(self.drag, Drag::Resize { .. })
    }

    /// The card being moved or resized.
    pub fn dragged(&self) -> Option<&str> {
        match &self.drag {
            Drag::MoveCard { rel, .. } | Drag::Resize { rel, .. } => Some(rel),
            _ => None,
        }
    }

    /// The folder being moved by its header.
    pub fn dragged_folder(&self) -> Option<&str> {
        match &self.drag {
            Drag::MoveFolder { folder, .. } => Some(folder),
            _ => None,
        }
    }

    pub fn pointer(&self) -> Option<Pos2> {
        self.pointer
    }

    /// A live link drag: its source note and line, where it was pressed,
    /// and the target under the pointer.
    pub fn link_drag(&self) -> Option<(&str, usize, Pos2, Option<&LinkTarget>)> {
        match &self.drag {
            Drag::Link {
                source_rel,
                line,
                from,
                over,
            } => Some((source_rel, *line, *from, over.as_ref())),
            _ => None,
        }
    }

    /// The card as drawn: an in-flight overlay wins over the snapshot.
    fn card(&self, rel: &str, place: &dyn Place) -> Option<CardAt> {
        let mut card = place.card(rel)?;
        if let Some(r) = self.overlay.get(rel) {
            card.rect = *r;
        }
        Some(card)
    }

    /// The folder as drawn: an in-flight origin wins over the snapshot.
    fn folder(&self, rel: &str, place: &dyn Place) -> Option<FolderAt> {
        let mut at = place.folder(rel)?;
        if let Some(xy) = self.folder_overlay.get(rel) {
            at.origin = *xy;
        }
        Some(at)
    }
}

fn layout_write(op: Op, rel: &str, patch: LayoutPatch) -> CanvasIntent {
    CanvasIntent::Write(WriteRequest {
        kind: WriteKind::Edit(op),
        cmds: vec![VaultCmd::SetLayout {
            rel: rel.to_owned(),
            patch,
        }],
    })
}

/// `Untitled.md`, then `Untitled 1.md`, `Untitled 2.md` … in `folder`,
/// skipping any name the index holds (case-insensitively).
pub fn unique_untitled(index: &VaultIndex, folder: &str) -> String {
    let taken: HashSet<String> = index.notes.keys().map(|rel| key(rel)).collect();
    let prefix = if folder.is_empty() {
        String::new()
    } else {
        format!("{folder}/")
    };
    (0u64..)
        .map(|n| match n {
            0 => format!("{prefix}Untitled.md"),
            n => format!("{prefix}Untitled {n}.md"),
        })
        .find(|rel| !taken.contains(&key(rel)))
        .expect("an unused Untitled name")
}

/// One CreateNote whose body already holds x/y for a default-size card
/// centred on `center` (folder-local): one write, one watcher echo.
pub fn create_note_request(index: &VaultIndex, folder: &str, center: DVec2) -> WriteRequest {
    create_note_request_from(index, folder, center, "")
}

/// A page note from the + ball: its card at `min` (folder-local), `size`
/// wide and high, so it has the window's shape.
pub fn create_page_request(index: &VaultIndex, folder: &str, min: DVec2, size: (f64, f64)) -> WriteRequest {
    let patch = LayoutPatch {
        x: Some(min.x),
        y: Some(min.y),
        w: Some(size.0),
        h: Some(size.1),
        ..Default::default()
    };
    let body = splice_layout("", &patch).ok().flatten().unwrap_or_default();
    WriteRequest {
        kind: WriteKind::Edit(Op::CreateNote),
        cmds: vec![VaultCmd::CreateNote {
            rel: unique_untitled(index, folder),
            body,
        }],
    }
}

fn create_note_request_from(index: &VaultIndex, folder: &str, center: DVec2, start: &str) -> WriteRequest {
    let patch = LayoutPatch {
        x: Some(center.x - CARD_W / 2.0),
        y: Some(center.y - CARD_H / 2.0),
        ..Default::default()
    };
    let body = splice_layout(start, &patch).ok().flatten().unwrap_or_else(|| start.to_owned());
    WriteRequest {
        kind: WriteKind::Edit(Op::CreateNote),
        cmds: vec![VaultCmd::CreateNote {
            rel: unique_untitled(index, folder),
            body,
        }],
    }
}

/// The camera's pan velocity (screen px/s, pointing into the canvas) while
/// a card drag sits in the edge band: linear from 0 at AUTO_PAN_BAND in to
/// AUTO_PAN_MAX at the edge.
pub fn auto_pan_velocity(pos: Pos2, canvas: egui::Rect) -> egui::Vec2 {
    fn axis(p: f32, lo: f32, hi: f32) -> f32 {
        let ramp = |d: f32| AUTO_PAN_MAX * (1.0 - d.max(0.0) / AUTO_PAN_BAND).max(0.0);
        let (from_lo, from_hi) = (p - lo, hi - p);
        if from_lo < AUTO_PAN_BAND && from_lo <= from_hi {
            ramp(from_lo)
        } else if from_hi < AUTO_PAN_BAND {
            -ramp(from_hi)
        } else {
            0.0
        }
    }
    if !pos.is_finite() || !canvas.is_finite() {
        return egui::Vec2::ZERO;
    }
    egui::vec2(
        axis(pos.x, canvas.min.x, canvas.max.x),
        axis(pos.y, canvas.min.y, canvas.max.y),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::test_support::{index_of, nested_view};
    use tapestry_vault::frontmatter;

    /// One px per local unit, every folder at the screen origin; cards
    /// from the nested fixture; `.1` is what every point is over.
    struct Flat(std::sync::Arc<VaultIndex>, Option<Hit>);

    impl Place for Flat {
        fn card(&self, rel: &str) -> Option<CardAt> {
            let n = self.0.notes.get(rel)?;
            Some(CardAt {
                folder: n.folder.clone(),
                rect: n.placed,
                computed: n.rect.is_none(),
            })
        }
        fn folder(&self, rel: &str) -> Option<FolderAt> {
            let frames = crate::space::frames::Frames::build(&self.0, &|n| n.placed);
            Some(FolderAt {
                parent: frames.get(rel)?.parent.clone()?,
                origin: frames.origin_in_parent(rel)?,
                level_scale: frames.level_scale(rel),
            })
        }
        fn local(&self, _folder: &str, pos: Pos2) -> DVec2 {
            DVec2::new(pos.x as f64, pos.y as f64)
        }
        fn hit(&self, pos: Pos2) -> Hit {
            self.1.clone().unwrap_or(Hit::Empty {
                folder: String::new(),
                local: DVec2::new(pos.x as f64, pos.y as f64),
            })
        }
        fn index(&self) -> &VaultIndex {
            &self.0
        }
        fn edge(&self, link: usize) -> Option<EdgeRef> {
            let l = self.0.links.get(link)?;
            Some(EdgeRef {
                source: l.source.clone(),
                span: l.span.clone(),
                description: l.description.clone(),
            })
        }
    }

    fn flat() -> Flat {
        Flat(index_of(&nested_view()), None)
    }

    fn body_hit(rel: &str) -> Hit {
        Hit::Card {
            rel: rel.into(),
            part: CardPart::Body { line: None },
        }
    }

    fn writes(intents: &[CanvasIntent]) -> Vec<&WriteRequest> {
        intents
            .iter()
            .filter_map(|i| match i {
                CanvasIntent::Write(w) => Some(w),
                _ => None,
            })
            .collect()
    }

    fn the_patch(w: &WriteRequest, rel: &str) -> LayoutPatch {
        match &w.cmds[..] {
            [VaultCmd::SetLayout { rel: r, patch }] if r == rel => *patch,
            other => panic!("not one SetLayout of {rel}: {other:?}"),
        }
    }

    fn center(r: layout::Rect) -> Pos2 {
        egui::pos2((r.x + r.w / 2.0) as f32, (r.y + r.h / 2.0) as f32)
    }

    #[test]
    fn double_click_emits_one_create_in_the_folder_under_the_pointer() {
        let index = index_of(&nested_view());
        let mut it = Interaction::default();
        let hit = Hit::Empty {
            folder: "A/B".into(),
            local: DVec2::new(500.0, 300.0),
        };
        let out = it.on_double_click(&hit, &index, None);
        assert_eq!(out.len(), 1, "{out:?}");
        let w = writes(&out);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].kind, WriteKind::Edit(Op::CreateNote));
        let [VaultCmd::CreateNote { rel, body }] = &w[0].cmds[..] else {
            panic!("{:?}", w[0].cmds);
        };
        assert_eq!(rel, "A/B/Untitled.md");
        let layout = frontmatter::read_layout(&frontmatter::split(body));
        assert_eq!((layout.x, layout.y), (Some(385.0), Some(225.0)), "{body}");

        // With A/B/Untitled.md taken (in any case), the next is Untitled 1.
        let mut scan = tapestry_vault::scan(&crate::space::test_support::fixture_root()).unwrap();
        for rel in ["A/B/untitled.md", "Untitled.md", "Untitled 1.md"] {
            scan.notes.push(tapestry_vault::scan::ScannedNote {
                rel: rel.into(),
                text: Some(String::new()),
                status: tapestry_vault::scan::NoteStatus::Ok,
                len: 0,
                mtime_ms: None,
                birth_ms: None,
                hash: 0,
            });
        }
        let taken = VaultIndex::build(&scan);
        let out = it.on_double_click(&hit, &taken, None);
        let [VaultCmd::CreateNote { rel, .. }] = &writes(&out)[0].cmds[..] else {
            unreachable!()
        };
        assert_eq!(rel, "A/B/Untitled 1.md");
        assert_eq!(unique_untitled(&taken, ""), "Untitled 2.md");

        // The root: no folder prefix.
        let root = Hit::Empty {
            folder: String::new(),
            local: DVec2::new(0.0, 0.0),
        };
        let out = it.on_double_click(&root, &index, None);
        let [VaultCmd::CreateNote { rel, .. }] = &writes(&out)[0].cmds[..] else {
            unreachable!()
        };
        assert_eq!(rel, "Untitled.md");

        // Cards open their editor instead; a header flies to its folder.
        assert_eq!(
            it.on_double_click(&body_hit("A/Beta.md"), &index, Some(7)),
            vec![CanvasIntent::Edit {
                rel: "A/Beta.md".into(),
                cursor: EditCursor::Char(7)
            }]
        );
        let title = Hit::Card {
            rel: "A/Beta.md".into(),
            part: CardPart::Title,
        };
        assert_eq!(
            it.on_double_click(&title, &index, Some(7)),
            vec![CanvasIntent::Edit {
                rel: "A/Beta.md".into(),
                cursor: EditCursor::End
            }]
        );
        assert_eq!(
            it.on_double_click(&Hit::FolderHeader { folder: "A".into() }, &index, None),
            vec![CanvasIntent::FlyFit { folder: "A".into() }]
        );
    }

    #[test]
    fn write_count_zero_per_drag_frame_one_on_release() {
        let place = flat();
        let beta = place.card("A/Beta.md").unwrap().rect;
        let mut it = Interaction::default();
        let p0 = center(beta);
        it.on_press(body_hit("A/Beta.md"), p0, PointerButton::Primary);
        for step in 1..=20 {
            let out = it.on_move(p0 + egui::vec2(3.0 * step as f32, 0.0), &place);
            assert!(writes(&out).is_empty(), "frame {step}: {out:?}");
        }
        let live = it.overlay["A/Beta.md"];
        assert!((live.x - (beta.x + 60.0)).abs() < 1e-3, "{live:?}");
        let out = it.on_release(p0 + egui::vec2(60.0, 0.0), &place);
        let w = writes(&out);
        assert_eq!(w.len(), 1, "{out:?}");
        assert_eq!(w[0].kind, WriteKind::Edit(Op::MoveCard));
        let patch = the_patch(w[0], "A/Beta.md");
        assert_eq!(
            patch,
            LayoutPatch {
                x: Some(round1(live.x)),
                y: Some(round1(live.y)),
                ..Default::default()
            }
        );
        assert_eq!((patch.x, patch.y), (Some(360.0), Some(0.0)));
        // The overlay holds the written rect until a snapshot shows it.
        assert_eq!(it.overlay["A/Beta.md"].x, 360.0);
        assert!(!it.is_armed());
    }

    #[test]
    fn folder_header_drag_writes_once_on_release() {
        let place = flat();
        let start = place.folder("A").expect("A is a folder").origin;
        let header = || Hit::FolderHeader { folder: "A".into() };
        let p0 = egui::pos2(100.0, 50.0);
        let mut it = Interaction::default();
        it.on_press(header(), p0, PointerButton::Primary);
        for step in 1..=15 {
            let pos = p0 + egui::vec2(200.0 * step as f32 / 15.0, 100.0 * step as f32 / 15.0);
            let out = it.on_move(pos, &place);
            assert!(writes(&out).is_empty(), "move {step}: {out:?}");
        }
        assert_eq!(it.dragged_folder(), Some("A"));
        let live = it.folder_overlay["A"];
        assert!((live.0 - (start.0 + 200.0)).abs() < 1e-3, "{live:?}");
        let out = it.on_release(p0 + egui::vec2(200.0, 100.0), &place);
        let w = writes(&out);
        assert_eq!(w.len(), 1, "{out:?}");
        assert_eq!(w[0].kind, WriteKind::Edit(Op::MoveFolder));
        assert_eq!(
            w[0].cmds,
            vec![VaultCmd::SetFolderWorld {
                folder: "A".into(),
                x: round1(start.0 + 200.0),
                y: round1(start.1 + 100.0),
                scale: 1.0,
            }]
        );
        assert!(out.contains(&CanvasIntent::Select(Some(Selection::Folder("A".into())))));
        // The overlay holds the written origin until a snapshot shows it.
        assert_eq!(it.folder_overlay["A"], (round1(start.0 + 200.0), round1(start.1 + 100.0)));
        assert!(!it.is_armed());

        // A press and release under 6 px selects the folder and writes nothing.
        let mut it = Interaction::default();
        it.on_press(header(), p0, PointerButton::Primary);
        assert!(it.on_move(p0 + egui::vec2(3.0, 2.0), &place).is_empty());
        let out = it.on_release(p0 + egui::vec2(4.0, 3.0), &place);
        assert_eq!(out, vec![CanvasIntent::Select(Some(Selection::Folder("A".into())))]);
        assert!(it.folder_overlay.is_empty());

        // A drag back to the start writes nothing.
        let mut it = Interaction::default();
        it.on_press(header(), p0, PointerButton::Primary);
        for step in 1..=10 {
            it.on_move(p0 + egui::vec2(20.0 * step as f32, 0.0), &place);
        }
        for step in (0..10).rev() {
            it.on_move(p0 + egui::vec2(20.0 * step as f32, 0.0), &place);
        }
        let out = it.on_release(p0 + egui::vec2(0.04, -0.04), &place);
        assert!(writes(&out).is_empty(), "{out:?}");
        assert!(it.folder_overlay.is_empty());

        // A/B writes its stored level scale; Esc drops a live folder move.
        let mut it = Interaction::default();
        let ab = Hit::FolderHeader { folder: "A/B".into() };
        it.on_press(ab, p0, PointerButton::Primary);
        it.on_move(p0 + egui::vec2(50.0, 0.0), &place);
        assert!(it.folder_overlay.contains_key("A/B"));
        assert!(it.cancel());
        assert!(it.folder_overlay.is_empty() && !it.is_armed());
        let mut it = Interaction::default();
        it.on_press(Hit::FolderHeader { folder: "A/B".into() }, p0, PointerButton::Primary);
        let out = it.on_release(p0 + egui::vec2(50.0, 0.0), &place);
        let [VaultCmd::SetFolderWorld { folder, scale, .. }] = &writes(&out)[0].cmds[..] else {
            panic!("{out:?}");
        };
        assert_eq!((folder.as_str(), *scale), ("A/B", 0.5));
    }

    #[test]
    fn write_count_zero_for_a_click() {
        let place = flat();
        let beta = center(place.card("A/Beta.md").unwrap().rect);
        let mut it = Interaction::default();
        it.on_press(body_hit("A/Beta.md"), beta, PointerButton::Primary);
        assert!(it.on_move(beta + egui::vec2(3.0, 2.0), &place).is_empty());
        let out = it.on_release(beta + egui::vec2(4.0, 3.0), &place);
        assert!(writes(&out).is_empty(), "{out:?}");
        assert_eq!(
            out,
            vec![CanvasIntent::Select(Some(Selection::Card("A/Beta.md".into())))]
        );
        assert!(it.overlay.is_empty());

        // A click on empty canvas clears the selection.
        let empty = Hit::Empty {
            folder: String::new(),
            local: DVec2::ZERO,
        };
        it.on_press(empty, egui::pos2(-500.0, -500.0), PointerButton::Primary);
        assert_eq!(
            it.on_release(egui::pos2(-500.0, -500.0), &place),
            vec![CanvasIntent::Select(None)]
        );
    }

    #[test]
    fn write_count_zero_for_a_drag_back_to_the_start() {
        let place = flat();
        let beta = center(place.card("A/Beta.md").unwrap().rect);
        let mut it = Interaction::default();
        it.on_press(body_hit("A/Beta.md"), beta, PointerButton::Primary);
        for step in 1..=10 {
            let out = it.on_move(beta + egui::vec2(20.0 * step as f32, 0.0), &place);
            assert!(writes(&out).is_empty());
        }
        for step in (0..10).rev() {
            it.on_move(beta + egui::vec2(20.0 * step as f32, 0.0), &place);
        }
        let out = it.on_release(beta + egui::vec2(0.04, -0.04), &place);
        assert!(writes(&out).is_empty(), "{out:?}");
        assert!(it.overlay.is_empty());
    }

    #[test]
    fn resize_clamps_to_the_minimum_card_size() {
        let place = flat();
        let mut it = Interaction::default();
        // Beta is positioned: only w/h are written.
        let beta = place.card("A/Beta.md").unwrap().rect;
        let grip = egui::pos2((beta.x + beta.w) as f32 - 4.0, (beta.y + beta.h) as f32 - 4.0);
        let resize = |rel: &str| Hit::Card {
            rel: rel.into(),
            part: CardPart::Resize,
        };
        it.on_press(resize("A/Beta.md"), grip, PointerButton::Primary);
        for step in 1..=10 {
            let out = it.on_move(grip - egui::vec2(50.0, 50.0) * step as f32, &place);
            assert!(writes(&out).is_empty());
        }
        let live = it.overlay["A/Beta.md"];
        assert_eq!(
            live,
            layout::Rect {
                x: beta.x,
                y: beta.y,
                w: MIN_CARD_W,
                h: MIN_CARD_H
            }
        );
        let out = it.on_release(grip - egui::vec2(500.0, 500.0), &place);
        let w = writes(&out);
        assert_eq!(w.len(), 1);
        assert_eq!(w[0].kind, WriteKind::Edit(Op::ResizeCard));
        assert_eq!(
            the_patch(w[0], "A/Beta.md"),
            LayoutPatch {
                w: Some(120.0),
                h: Some(80.0),
                ..Default::default()
            }
        );

        // Alpha is computed: its x/y are written too, so it stays put.
        let alpha = place.card("A/Alpha.md").unwrap();
        assert!(alpha.computed);
        let a = alpha.rect;
        let grip = egui::pos2((a.x + a.w) as f32 - 4.0, (a.y + a.h) as f32 - 4.0);
        it.on_press(resize("A/Alpha.md"), grip, PointerButton::Primary);
        it.on_move(grip - egui::vec2(500.0, 500.0), &place);
        let out = it.on_release(grip - egui::vec2(500.0, 500.0), &place);
        assert_eq!(
            the_patch(writes(&out)[0], "A/Alpha.md"),
            LayoutPatch {
                x: Some(round1(a.x)),
                y: Some(round1(a.y)),
                w: Some(120.0),
                h: Some(80.0),
                ..Default::default()
            }
        );
    }

    #[test]
    fn moving_an_unpositioned_card_writes_x_and_y_only() {
        let place = flat();
        let alpha = place.card("A/Alpha.md").unwrap();
        assert!(alpha.computed);
        let p0 = center(alpha.rect);
        let mut it = Interaction::default();
        it.on_press(body_hit("A/Alpha.md"), p0, PointerButton::Primary);
        it.on_move(p0 + egui::vec2(40.0, 25.0), &place);
        let out = it.on_release(p0 + egui::vec2(40.0, 25.0), &place);
        let w = writes(&out);
        assert_eq!(w.len(), 1);
        assert_eq!(
            the_patch(w[0], "A/Alpha.md"),
            LayoutPatch {
                x: Some(round1(alpha.rect.x + 40.0)),
                y: Some(round1(alpha.rect.y + 25.0)),
                ..Default::default()
            }
        );
    }

    #[test]
    fn auto_pan_ramps_to_800_px_per_second_at_the_edge() {
        let canvas = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(800.0, 600.0));
        let v = |x: f32, y: f32| auto_pan_velocity(egui::pos2(x, y), canvas);
        assert_eq!(v(0.0, 300.0), egui::vec2(800.0, 0.0));
        assert_eq!(v(800.0, 300.0), egui::vec2(-800.0, 0.0));
        assert_eq!(v(400.0, 0.0), egui::vec2(0.0, 800.0));
        assert_eq!(v(400.0, 600.0), egui::vec2(0.0, -800.0));
        assert_eq!(v(16.0, 300.0), egui::vec2(400.0, 0.0));
        assert_eq!(v(784.0, 300.0), egui::vec2(-400.0, 0.0));
        assert_eq!(v(32.0, 300.0), egui::Vec2::ZERO);
        assert_eq!(v(400.0, 300.0), egui::Vec2::ZERO);
        assert_eq!(v(40.0, 568.0), egui::Vec2::ZERO);
        // Past the edge it stays at the maximum.
        assert_eq!(v(-20.0, 300.0), egui::vec2(800.0, 0.0));
        assert_eq!(v(f32::NAN, 300.0), egui::Vec2::ZERO);
    }

    #[test]
    fn esc_cancels_a_live_move_and_middle_drag_pans() {
        let place = flat();
        let beta = center(place.card("A/Beta.md").unwrap().rect);
        let mut it = Interaction::default();
        it.on_press(body_hit("A/Beta.md"), beta, PointerButton::Primary);
        it.on_move(beta + egui::vec2(80.0, 0.0), &place);
        assert!(it.overlay.contains_key("A/Beta.md"));
        assert!(it.cancel());
        assert!(it.overlay.is_empty() && !it.is_armed());
        // The release after Esc writes nothing.
        assert!(it.on_release(beta + egui::vec2(90.0, 0.0), &place).is_empty());
        assert!(!it.cancel());

        // A middle drag over a card pans by the pointer's travel.
        it.on_press(body_hit("A/Beta.md"), beta, PointerButton::Middle);
        assert!(it.on_move(beta + egui::vec2(3.0, 0.0), &place).is_empty());
        assert_eq!(
            it.on_move(beta + egui::vec2(10.0, 0.0), &place),
            vec![CanvasIntent::PanBy(egui::vec2(10.0, 0.0))]
        );
        let out = it.on_release(beta + egui::vec2(12.0, 1.0), &place);
        assert_eq!(out, vec![CanvasIntent::PanBy(egui::vec2(2.0, 1.0))]);
        assert!(it.overlay.is_empty());
    }

    #[test]
    fn enter_edits_a_selected_card_and_a_press_outside_exits() {
        assert_eq!(
            on_enter(Some(&Selection::Card("A/Beta.md".into()))),
            vec![CanvasIntent::Edit {
                rel: "A/Beta.md".into(),
                cursor: EditCursor::End
            }]
        );
        assert!(on_enter(Some(&Selection::Folder("A".into()))).is_empty());
        assert!(on_enter(None).is_empty());
        let card = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(100.0, 80.0));
        assert_eq!(press_while_editing(egui::pos2(50.0, 50.0), card), None);
        assert_eq!(
            press_while_editing(egui::pos2(200.0, 50.0), card),
            Some(CanvasIntent::ExitEdit)
        );
    }

    fn port(rel: &str, line: usize) -> Hit {
        Hit::Card {
            rel: rel.into(),
            part: CardPart::Port { line },
        }
    }

    fn over(rel: &str, part: CardPart) -> Option<Hit> {
        Some(Hit::Card {
            rel: rel.into(),
            part,
        })
    }

    /// Press on Alpha's line-0 port, move and release over `hit`.
    fn link_drag_to(place: &mut Flat, hit: Option<Hit>) -> (Interaction, Vec<CanvasIntent>) {
        let mut it = Interaction::default();
        let p0 = egui::pos2(230.0, 40.0);
        it.on_press(port("A/Alpha.md", 0), p0, PointerButton::Primary);
        assert!(it.link_drag().is_some(), "a port press starts a link drag at once");
        place.1 = hit;
        for step in 1..=5 {
            let out = it.on_move(p0 + egui::vec2(40.0, 20.0) * step as f32, place);
            assert!(out.is_empty(), "{out:?}");
        }
        let out = it.on_release(p0 + egui::vec2(200.0, 100.0), place);
        (it, out)
    }

    #[test]
    fn port_drag_emits_add_link_with_link_path_and_target_line() {
        let mut place = flat();
        let index = place.0.clone();
        let gamma = "A/B/C/Gamma.md";
        let (mut it, out) = link_drag_to(&mut place, over(gamma, CardPart::Body { line: Some(0) }));
        assert!(out.is_empty(), "{out:?}");
        assert!(it.link_drag().is_none());
        let Some(Describe::Connect { source_rel, line, target, field }) = &mut it.describe else {
            panic!("the description field opens: {:?}", it.describe);
        };
        assert_eq!((source_rel.as_str(), *line), ("A/Alpha.md", 0));
        assert_eq!(
            target,
            &LinkTarget {
                rel: gamma.into(),
                line: Some(0)
            }
        );
        assert_eq!(field.mode, DescribeMode::Create);
        field.text = "goes deeper".into();
        let description = field.submit().expect("a valid description");
        let out = it.on_describe(DescribeOutcome::Submit(description), &index);
        assert_eq!(
            out,
            vec![CanvasIntent::Write(WriteRequest {
                kind: WriteKind::Edit(Op::Connect),
                cmds: vec![VaultCmd::AddLink {
                    source_rel: "A/Alpha.md".into(),
                    line: 0,
                    target_rel: gamma.into(),
                    target_line: Some(0),
                    description: "goes deeper".into(),
                    link_path: index.link_path(gamma),
                    base_hash: Some(index.notes["A/Alpha.md"].hash),
                }],
            })]
        );
        assert_eq!(index.link_path(gamma), "Gamma");
        assert!(it.describe.is_none());

        // A drop on the title links the whole note.
        let (mut it, _) = link_drag_to(&mut place, over(gamma, CardPart::Title));
        let out = it.on_describe(DescribeOutcome::Submit("whole".into()), &index);
        let [CanvasIntent::Write(WriteRequest { cmds, .. })] = &out[..] else {
            panic!("{out:?}");
        };
        assert!(matches!(&cmds[..], [VaultCmd::AddLink { target_line: None, .. }]), "{cmds:?}");
    }

    #[test]
    fn release_on_the_source_or_empty_canvas_writes_nothing() {
        let mut place = flat();
        let index = place.0.clone();
        for hit in [
            over("A/Alpha.md", CardPart::Body { line: Some(2) }),
            over("A/Alpha.md", CardPart::Title),
            None,
            Some(Hit::FolderHeader { folder: "A".into() }),
        ] {
            let (it, out) = link_drag_to(&mut place, hit.clone());
            assert!(out.is_empty(), "{hit:?}: {out:?}");
            assert!(it.describe.is_none(), "{hit:?}: no description field");
            assert!(!it.is_armed());
        }

        // An empty description does not submit; Esc writes nothing.
        let (mut it, _) = link_drag_to(&mut place, over("A/Beta.md", CardPart::Title));
        let field = it.describe.as_mut().unwrap().field_mut();
        field.text = "   ".into();
        assert_eq!(field.submit(), None);
        assert!(it.on_describe(DescribeOutcome::Submit("  ".into()), &index).is_empty());
        assert!(it.describe.is_some(), "an invalid description keeps the field");
        assert!(it.on_describe(DescribeOutcome::Cancel, &index).is_empty());
        assert!(it.describe.is_none());

        // Esc mid-drag and in the field: nothing either.
        let mut it = Interaction::default();
        it.on_press(port("A/Alpha.md", 0), egui::pos2(230.0, 40.0), PointerButton::Primary);
        place.1 = over("A/Beta.md", CardPart::Title);
        it.on_move(egui::pos2(400.0, 40.0), &place);
        assert!(it.cancel());
        assert!(it.on_release(egui::pos2(400.0, 40.0), &place).is_empty());
        assert!(it.describe.is_none());
        let (mut it, _) = link_drag_to(&mut place, over("A/Beta.md", CardPart::Title));
        assert!(it.cancel());
        assert!(it.describe.is_none());
    }

    #[test]
    fn drop_line_snaps_to_the_nearest_anchorable_block() {
        let text = "# Heading\n\nPara one\npara two\n\n```\ncode\n```\n";
        assert_eq!(anchorable_line(text, 3), Some(2));
        assert_eq!(anchorable_line(text, 2), Some(2));
        assert_eq!(anchorable_line(text, 0), Some(2));
        assert_eq!(anchorable_line(text, 6), Some(2));
        assert_eq!(anchorable_line(text, 99), Some(2));
        assert_eq!(anchorable_line("# Only a heading\n\n```\nx\n```\n", 0), None);
        assert_eq!(anchorable_line("", 0), None);
        // Ties go to the earlier block; a list item and a quote count too.
        let text = "one\n\n# H\n\n- item\n> quote\n";
        assert_eq!(anchorable_line(text, 2), Some(0));
        assert_eq!(anchorable_line(text, 3), Some(4));
        assert_eq!(anchorable_line(text, 5), Some(5));
        // Frontmatter lines are not blocks.
        let text = "---\nx: 1\n---\nBody line.\n";
        assert_eq!(anchorable_line(text, 1), Some(3));
    }

    #[test]
    fn edge_context_menu_offers_edit_and_remove() {
        assert_eq!(edge_menu_items(), ["Edit description", "Remove connection"]);
        assert_eq!(EDGE_MENU_ACTIONS[0], edge_key_action(egui::Key::Enter).unwrap());
        assert_eq!(EDGE_MENU_ACTIONS[1], edge_key_action(egui::Key::Delete).unwrap());
        assert_eq!(EDGE_MENU_ACTIONS[1], edge_key_action(egui::Key::Backspace).unwrap());
        assert_eq!(edge_key_action(egui::Key::A), None);

        let index = index_of(&nested_view());
        let link = index
            .links
            .iter()
            .find(|l| l.source == "A/Alpha.md")
            .expect("Alpha's link to Gamma");
        let edge = EdgeRef {
            source: link.source.clone(),
            span: link.span.clone(),
            description: link.description.clone(),
        };
        let hash = index.notes["A/Alpha.md"].hash;
        // Edit description: the field opens prefilled, and saves through
        // SetLinkDescription with the source hash.
        let mut it = Interaction::default();
        assert!(it.on_edge_action(EDGE_MENU_ACTIONS[0], &edge, &index).is_empty());
        let Some(Describe::Edit { field, .. }) = &it.describe else {
            panic!("{:?}", it.describe);
        };
        assert_eq!((field.mode, field.text.as_str()), (DescribeMode::Edit, "the deep note"));
        assert_eq!(field.helper(), "Enter to save · Esc to cancel");
        let out = it.on_describe(DescribeOutcome::Submit("a deeper note".into()), &index);
        assert_eq!(
            out,
            vec![CanvasIntent::Write(WriteRequest {
                kind: WriteKind::Edit(Op::EditDescription),
                cmds: vec![VaultCmd::SetLinkDescription {
                    rel: "A/Alpha.md".into(),
                    span: link.span.clone(),
                    description: "a deeper note".into(),
                    base_hash: hash,
                }],
            })]
        );
        // Remove connection: one RemoveLink with the source hash.
        let removed = vec![CanvasIntent::Write(WriteRequest {
            kind: WriteKind::Edit(Op::RemoveConnection),
            cmds: vec![VaultCmd::RemoveLink {
                rel: "A/Alpha.md".into(),
                span: link.span.clone(),
                base_hash: hash,
            }],
        })];
        assert_eq!(it.on_edge_action(EDGE_MENU_ACTIONS[1], &edge, &index), removed);
        let delete = edge_key_action(egui::Key::Delete).unwrap();
        assert_eq!(it.on_edge_action(delete, &edge, &index), removed);
        assert!(it.describe.is_none());
    }

    #[test]
    fn footer_press_never_moves_or_selects() {
        let place = flat();
        let footer = || Hit::Card {
            rel: "A/Beta.md".into(),
            part: CardPart::Footer {
                button: FooterButton::Keep,
            },
        };
        let p0 = center(place.card("A/Beta.md").unwrap().rect);
        // A click within 6 px acts once on release.
        let mut it = Interaction::default();
        it.on_press(footer(), p0, PointerButton::Primary);
        assert!(it.is_armed());
        assert!(it.on_move(p0 + egui::vec2(4.0, 0.0), &place).is_empty());
        assert!(it.overlay.is_empty() && it.dragged().is_none() && !it.is_panning());
        let out = it.on_release(p0 + egui::vec2(4.0, 0.0), &place);
        assert_eq!(
            out,
            vec![CanvasIntent::SourceAction {
                rel: "A/Beta.md".into(),
                action: SourceAction::Keep
            }]
        );
        assert!(it.overlay.is_empty() && !it.is_armed());
        // A drag past 6 px does nothing at all, even back over the button.
        let mut it = Interaction::default();
        it.on_press(footer(), p0, PointerButton::Primary);
        let moved = it.on_move(p0 + egui::vec2(10.0, 0.0), &place);
        assert!(moved.is_empty(), "{moved:?}");
        assert!(it.overlay.is_empty() && it.dragged().is_none() && !it.is_panning());
        assert!(it.on_release(p0 + egui::vec2(10.0, 0.0), &place).is_empty());
        let mut it = Interaction::default();
        it.on_press(footer(), p0, PointerButton::Primary);
        it.on_move(p0 + egui::vec2(10.0, 0.0), &place);
        assert!(it.on_release(p0, &place).is_empty(), "strayed, then back");
        // Each footer button names its action.
        assert_eq!(SourceAction::of(FooterButton::Dismiss), SourceAction::Dismiss);
        assert_eq!(SourceAction::of(FooterButton::OpenLink), SourceAction::OpenLink);
    }

    #[test]
    fn op_labels_match_the_undo_copy() {
        let all = [
            (Op::CreateNote, "create note"),
            (Op::MoveCard, "move card"),
            (Op::ResizeCard, "resize card"),
            (Op::Connect, "connect"),
            (Op::EditDescription, "edit description"),
            (Op::RemoveConnection, "remove connection"),
            (Op::MoveFolder, "move folder"),
            (Op::KeepSource, "keep source"),
            (Op::DismissSource, "dismiss source"),
        ];
        for (op, label) in all {
            assert_eq!(op.label(), label);
        }
    }
}
