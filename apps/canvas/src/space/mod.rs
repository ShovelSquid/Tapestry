//! The nested-folder canvas space: f64 per-folder frames, one camera over
//! them, and one visible list that both drawing and hit testing walk.
//!
//! Named `space`, not `canvas`: `Tab::Canvas` is the particle simulation.
//! Everything is drawn in plain screen coordinates, so egui text, IME and
//! widget hit testing need no layer transform.

pub mod camera;
pub mod cards;
pub mod frames;
pub mod pick;
#[cfg(test)]
pub mod test_support;

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use egui::Color32;
use glam::DVec2;
use tapestry_vault::VaultIndex;
use tapestry_vault::index::{NoteMeta, key};
use tapestry_vault::layout;

use crate::shell::{NavigationKind, NavigationTarget, workspace_overlay_rects};
use crate::vault_host::{VaultStatus, VaultView};
use camera::{Camera, Fly, WHEEL_ZOOM_RATE};
use frames::Frames;
use pick::{Drawn, Hit, Item};

/// Connection elements only (UI-SPEC accent).
pub const LINK: Color32 = Color32::from_rgb(0x4a, 0x7f, 0xc1);
/// Odd-depth folder frame fill; painted from 03-08.
#[expect(dead_code, reason = "folder frames are painted from 03-08")]
pub const FRAME_FILL: Color32 = Color32::from_rgb(0xf6, 0xf4, 0xee);
/// The armed second click of a conflict action; used from 03-06.
#[expect(dead_code, reason = "the conflict strip arrives in 03-06")]
pub const DESTRUCTIVE: Color32 = Color32::from_rgb(0xb4, 0x23, 0x18);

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

pub struct SpaceOutput {
    /// The canvas rect, kept clear of marks by the caller.
    pub canvas: egui::Rect,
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
    /// A primary drag that started on empty canvas or a frame body.
    panning: bool,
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
            panning: false,
        }
    }
}

/// Each note's folder-local rect (03-05 adds the placement memo and overlay).
fn rect_of(note: &NoteMeta) -> layout::Rect {
    note.placed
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
            self.panning = false;
            self.root = Some(snapshot.root.clone());
            self.index = None;
        }
        let same = self
            .index
            .as_ref()
            .is_some_and(|seen| Arc::ptr_eq(seen, &snapshot.index));
        if !same {
            let index = &snapshot.index;
            self.frames = Frames::build(index, &rect_of);
            let kept = match &self.selection {
                Some(Selection::Card(rel)) => {
                    index.notes.contains_key(rel) && !frames::is_folder_note(rel)
                }
                Some(Selection::Folder(rel)) => self.frames.get(rel).is_some(),
                None => true,
            };
            if !kept {
                self.selection = None;
            }
            self.index = Some(index.clone());
        }
        Some(snapshot.index.clone())
    }

    /// The pure per-frame step: follow the snapshot, resolve a pending
    /// navigation, advance a fly (or re-parent the focus when none runs),
    /// and rebuild the visible list.
    pub fn prepare(&mut self, view: &VaultView, canvas: egui::Rect, now: f64) {
        self.canvas = canvas;
        let Some(index) = self.sync(view) else {
            self.items.clear();
            return;
        };
        if !(canvas.is_finite() && canvas.width() > 0.0 && canvas.height() > 0.0) {
            self.items.clear();
            return;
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
        if let Some(fly) = &self.fly {
            let (camera, done) = fly.sample(now);
            self.camera = camera;
            if done {
                self.fly = None;
            }
        }
        if self.fly.is_none() {
            self.camera.update_focus(&self.frames, canvas);
        }
        let raised = match &self.selection {
            Some(Selection::Card(rel)) => Some(rel.as_str()),
            _ => None,
        };
        self.items = pick::visible(&index, &self.frames, &self.camera, canvas, &rect_of, raised);
    }

    /// Where a navigation ends: a card centred (zoomed to one px per local
    /// unit when it would be under READABLE_CARD_PX tall), or a folder
    /// fitted to FOLDER_FIT of the canvas.
    fn target_camera(&self, index: &VaultIndex, resolved: &Resolved, canvas: egui::Rect) -> Camera {
        match resolved {
            Resolved::Note(rel) => {
                let note = &index.notes[rel];
                let r = rect_of(note);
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

    /// Esc on the graph: clears the selection.
    pub fn cancel(&mut self) {
        self.selection = None;
    }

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
        pick::pick(&self.items, &self.frames, &self.camera, self.canvas, pos)
    }

    /// The graph destination: input, then `prepare`, then the cards.
    /// No keys are bound here; Cmd-plus, Cmd-minus and Cmd-0 stay egui's UI zoom.
    pub fn show(&mut self, ui: &mut egui::Ui, view: &VaultView) -> SpaceOutput {
        egui::CentralPanel::default()
            .frame(egui::Frame::NONE.fill(crate::PAPER))
            .show(ui, |ui| self.show_inside(ui, view))
            .inner
    }

    fn show_inside(&mut self, ui: &mut egui::Ui, view: &VaultView) -> SpaceOutput {
        let canvas = ui.max_rect();
        let now = ui.input(|i| i.time);
        let response = ui.interact(canvas, ui.id().with("space"), egui::Sense::click_and_drag());
        self.canvas = canvas;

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

        // Pan: primary drag that started on empty canvas or a frame body,
        // middle drag anywhere.
        if !response.dragged() {
            self.panning = false;
        }
        if response.drag_started_by(egui::PointerButton::Primary) {
            let origin = ui.input(|i| i.pointer.press_origin());
            self.panning = origin.is_some_and(|p| matches!(self.pick(p), Hit::Empty { .. }));
        }
        let middle = response.dragged_by(egui::PointerButton::Middle);
        if middle || (self.panning && response.dragged_by(egui::PointerButton::Primary)) {
            let delta = response.drag_delta();
            if delta != egui::Vec2::ZERO {
                self.apply_view_input(ViewInput::PanBy(delta));
            }
        }

        // Zoom at the pointer: pinch or Cmd+wheel, else the vertical wheel.
        // Horizontal scroll does nothing.
        if let Some(pos) = response.hover_pos() {
            let (scroll_y, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            if zoom != 1.0 {
                self.apply_view_input(ViewInput::PinchAt { pos, factor: zoom });
            } else if scroll_y != 0.0 {
                self.apply_view_input(ViewInput::WheelAt { pos, scroll_y });
            }
        }

        // Click: select the card under the pointer, or clear on empty canvas.
        if response.clicked()
            && let Some(pos) = response.interact_pointer_pos()
        {
            match self.pick(pos) {
                Hit::Card { rel, .. } => self.selection = Some(Selection::Card(rel)),
                Hit::Empty { .. } => self.selection = None,
                _ => {}
            }
        }

        self.prepare(view, canvas, now);
        if self.fly.is_some() || self.pending.is_some() {
            ui.ctx().request_repaint();
        }

        let hover = response.hover_pos().map(|p| self.pick(p));
        if self.panning || middle {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        } else if matches!(hover, Some(Hit::Card { .. })) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
        }

        let painter = ui.painter_at(canvas);
        if let Some(index) = &self.index
            && view.snapshot.is_some()
        {
            let hovered = match &hover {
                Some(Hit::Card { rel, .. }) => Some(rel.as_str()),
                _ => None,
            };
            for d in &self.items {
                let Item::Card { rel } = &d.item else {
                    continue;
                };
                let Some(note) = index.notes.get(rel) else {
                    continue;
                };
                let state = if self.selection.as_ref() == Some(&Selection::Card(rel.clone())) {
                    cards::CardState::Selected
                } else if hovered == Some(rel.as_str()) {
                    cards::CardState::Hover
                } else {
                    cards::CardState::Idle
                };
                cards::paint_card(&painter, d, note, state);
            }
        }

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
        SpaceOutput { canvas }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shell::{
        ExplorerRow, PaletteAction, explorer_navigation_target, explorer_rows, palette_entries,
    };
    use test_support::{canvas, index_of, nested_view, paint};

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
        for r in &rects {
            if r.stroke.width > 0.0 && r.rect != selected[0].rect {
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

        // A horizontal-only scroll through the real view changes nothing;
        // the same amount vertically does zoom.
        let mut harness = test_support::Headless::new();
        let wheel = |delta: egui::Vec2| {
            vec![
                egui::Event::PointerMoved(egui::pos2(400.0, 300.0)),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Point,
                    delta,
                    phase: egui::TouchPhase::Move,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        harness.frame(&mut space, &view, canvas(), 1.0, Vec::new());
        let start = space.card_screen_rect("A/Alpha.md").unwrap();
        harness.frame(&mut space, &view, canvas(), 1.02, wheel(egui::vec2(-80.0, 0.0)));
        for step in 0..30 {
            harness.frame(&mut space, &view, canvas(), 1.04 + step as f64 * 0.02, Vec::new());
        }
        assert_eq!(space.card_screen_rect("A/Alpha.md").unwrap(), start);
        harness.frame(&mut space, &view, canvas(), 2.0, wheel(egui::vec2(0.0, 80.0)));
        for step in 0..30 {
            harness.frame(&mut space, &view, canvas(), 2.02 + step as f64 * 0.02, Vec::new());
        }
        let after = space.card_screen_rect("A/Alpha.md").unwrap();
        assert!(after.width() > start.width() * 1.05, "{start:?} -> {after:?}");
    }
}
