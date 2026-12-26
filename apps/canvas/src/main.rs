//! Paint with particles that keep living; switch rule notes on and watch.
//!
//! Everything you do is a keyframe on the timeline below the canvas. Scrub
//! back and the canvas replays to that moment; paint there and the future
//! replays around what you added.

mod diorama;
mod edit;
mod embed;
mod highlight;
mod ide;
mod marks;
mod notes;
mod regions;
mod research_host;
mod server;
mod shell;
mod shell_input;
mod space;
mod swarm;
mod sync;
mod tabnote;
mod term;
mod tablet;
mod wacom;
mod trail;
mod translate;
mod vault_host;
mod world;

use std::path::PathBuf;
use std::sync::Arc;

use eframe::egui;
use egui::{
    Align2, Color32, CornerRadius, FontFamily, FontId, Mesh, Pos2, Rect, RichText, Sense, Shape,
    Stroke, TextureHandle, Vec2, pos2, vec2,
};
use tapestry_canvas::{
    Body, Brush, DT, HEIGHT, KeyId, MadeBy, Material, Particle, Rulebook, TICKS_PER_SECOND, Tick,
    Timeline, WIDTH,
};

// The palette of data.pewdiepie.com: warm paper, near-black ink, quiet greys.
const PAPER: Color32 = Color32::from_rgb(0xfa, 0xf9, 0xf5);
const SHEET: Color32 = Color32::from_rgb(0xff, 0xfe, 0xfb);
const INK: Color32 = Color32::from_rgb(0x16, 0x19, 0x1b);
const MUTED: Color32 = Color32::from_rgb(0x4b, 0x4e, 0x4b);
const FAINT: Color32 = Color32::from_rgb(0x68, 0x6a, 0x66);
const RULE_LINE: Color32 = Color32::from_rgb(0xe4, 0xe1, 0xd9);
// The red dot from the Line Lab sketches.
const DOT: Color32 = Color32::from_rgb(0xe8, 0x49, 0x2a);

fn main() -> eframe::Result {
    // `--make-world <vault folder> <new .tp package>`: the vault's notes and
    // drawings copied into a world, which then opens.
    let args: Vec<String> = std::env::args().collect();
    // `--open <vault folder or world.tp>`: opened now and from now on (a
    // world already made on another device, in a shared folder).
    if let Some(path) = args.iter().position(|a| a == "--open").and_then(|i| args.get(i + 1)) {
        vault_host::open_from_now_on(std::path::Path::new(path));
    }
    if let Some(i) = args.iter().position(|a| a == "--make-world") {
        let (Some(vault), Some(dest)) = (args.get(i + 1), args.get(i + 2)) else {
            eprintln!("usage: tapestry-canvas --make-world <vault folder> <new world.tp>");
            std::process::exit(2);
        };
        match vault_host::make_world(std::path::Path::new(vault), std::path::Path::new(dest)) {
            Ok(()) => eprintln!("Made the world {dest} from {vault}."),
            Err(error) => {
                eprintln!("{error}");
                std::process::exit(1);
            }
        }
    }
    let saved = (!fresh_start()).then(Window::load).flatten();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Tapestry canvas")
        .with_inner_size(saved.as_ref().map_or([1480.0, 920.0], |l| l.size));
    if let Some(at) = saved.as_ref().and_then(|l| l.at) {
        viewport = viewport.with_position(at);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    let demo = std::env::args().any(|a| a == "--demo");
    eframe::run_native(
        "Tapestry canvas",
        options,
        Box::new(move |cc| {
            let mut app = App::new(cc);
            app.reopen();
            // `TAPESTRY_OPEN=<file>` opens a file in the files pane at startup.
            if let Ok(path) = std::env::var("TAPESTRY_OPEN") {
                app.ide.show(PathBuf::from(path));
                // The opened card is drawn by the Files view: show it.
                let fill = std::env::var("TAPESTRY_FILL").ok();
                app.destination = shell::opened_file_destination(&app.destination, fill.as_deref());
            }
            if demo {
                // Downloaded already, the meaning model loads in a moment:
                // worth waiting for, so the demo's notes start out read by it.
                if embed::Embedder::cached() {
                    app.embedder.start(&cc.egui_ctx);
                    app.embedder.wait(5.0);
                }
                paint_demo(&mut app.timeline, &app.embedder);
                for (name, text) in swarm::DEMO_NOTES {
                    app.note_texts.insert((*name).to_owned(), (*text).to_owned());
                }
                // The demo's notes go down read by their words; by meaning
                // once the model's ready (at once, if it's been downloaded).
                app.embedder.start(&cc.egui_ctx);
                app.meaning_pending = true;
            }
            // `TAPESTRY_EDIT=<note>` opens that rule note for editing.
            if let Ok(name) = std::env::var("TAPESTRY_EDIT") {
                app.edit_note(&name);
            }
            Ok(Box::new(app))
        }),
    )
}

/// The world folder: `--world <dir>`, else `world/` in this repository.
fn world_dir() -> std::path::PathBuf {
    let args: Vec<String> = std::env::args().collect();
    if let Some(i) = args.iter().position(|a| a == "--world")
        && let Some(dir) = args.get(i + 1)
    {
        return dir.into();
    }
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../world");
    dir.canonicalize().unwrap_or(dir)
}

/// A scene to start from: an ink cup with water poured in, a row of trees
/// that fire reaches once "Fire spreads to trees" is switched on, and a
/// dozen mimics reading notes.
fn paint_demo(t: &mut Timeline, embedder: &embed::Embedder) {
    use glam::Vec2;
    fn stroke(t: &mut Timeline, brush: Brush, radius: f32, points: &[(f32, f32)]) {
        let p = |i: usize| Vec2::new(points[i].0, points[i].1);
        let id = t.begin_stroke(brush, radius, p(0));
        for i in 1..points.len() {
            for k in 1..=24 {
                t.extend_stroke(id, p(i - 1).lerp(p(i), k as f32 / 24.0));
            }
        }
        t.end_stroke(id);
    }
    stroke(t, Brush::Ink, 5.0, &[(170.0, 520.0), (205.0, 770.0), (475.0, 770.0), (510.0, 520.0)]);
    stroke(t, Brush::Ink, 4.0, &[(620.0, 905.0), (1480.0, 905.0)]);
    stroke(t, Brush::Tree, 7.0, &[(690.0, 900.0), (1420.0, 900.0)]);
    t.seek(30);
    stroke(t, Brush::Water, 10.0, &[(250.0, 300.0), (430.0, 330.0), (260.0, 360.0)]);
    t.seek(90);
    stroke(t, Brush::Fire, 6.0, &[(680.0, 880.0), (700.0, 850.0)]);
    t.seek(150);
    t.set_rule("fire-spreads-to-trees", true);
    // Mimics reading notes on three topics, the topics mixed up, free to
    // roam in depth.
    t.set_depth(true);
    for (k, (name, text)) in swarm::DEMO_NOTES.iter().enumerate() {
        let slot = (k * 5) % swarm::DEMO_NOTES.len();
        let pos = Vec2::new(820.0 + (slot % 4) as f32 * 200.0, 170.0 + (slot / 4) as f32 * 160.0);
        let vector = embedder.vector(text).unwrap_or_else(|| tapestry_canvas::note_vector(text));
        t.read_note(name, &swarm::title(text), pos, vector);
    }
    t.seek(0);
}

/// A keyframe being dragged along the timeline.
struct Drag {
    id: KeyId,
    /// Pointer x minus the keyframe's x when grabbed.
    grab: f32,
    to: Tick,
}

/// The tool panes the shell's destinations host. Their Debug names are the
/// marks pane keys and `TAPESTRY_FILL` names, so they never change.
#[derive(Clone, Debug, PartialEq)]
enum Tab {
    Canvas,
    Brushes,
    Rules,
    Timeline,
    Files,
    Terminals,
    Notes,
    World,
    Regions,
    File(PathBuf),
}

/// Start from the default window: `TAPESTRY_FRESH`, or a screenshot run,
/// which starts from the same window every time.
fn fresh_start() -> bool {
    std::env::var_os("TAPESTRY_FRESH").is_some() || std::env::var_os("TAPESTRY_SHOT").is_some()
}

/// Whether `shell.json` is written: only when the shell changed, and never
/// on a fresh or screenshot run, which shows the default shell rather than
/// the saved one and so must not write it over the user's.
fn shell_write_due(fresh: bool, text: &str, saved: &str) -> bool {
    !fresh && !text.is_empty() && text != saved
}

/// Where the window sat, on this computer only: `window.json` in the state
/// folder.
#[derive(serde::Serialize, serde::Deserialize)]
struct Window {
    size: [f32; 2],
    at: Option<[f32; 2]>,
}

impl Window {
    fn load() -> Option<Self> {
        let text = std::fs::read_to_string(ide::state_dir()?.join("window.json")).ok()?;
        serde_json::from_str(&text).ok()
    }
}

/// How often the shell state and window are written down while the window
/// is open, so a crash or a kill loses little of them.
const LAYOUT_EVERY: f64 = 3.0;

/// A rule note open for editing. It saves itself as you write.
struct Editing {
    name: String,
    text: String,
    /// The text as last written to disk.
    saved: String,
    /// When the text last changed, to save once typing pauses.
    changed_at: f64,
    /// Give the editor the keyboard on its first frame.
    focus: bool,
}

/// How long typing pauses before a note saves itself.
const AUTOSAVE: f64 = 0.4;

struct App {
    timeline: Timeline,
    /// What fills the main window: the graph workspace or a hosted tool.
    /// Switching it never rebuilds the tool owners below.
    destination: shell::Destination,
    ide: ide::Ide,
    vault_host: vault_host::VaultHost,
    explorer: shell::ExplorerState,
    palette: shell::PaletteState,
    /// Shell chords taken out of this frame's raw input, applied in `ui`.
    chords: shell_input::ShellChords,
    /// The graph destination: cards on a pannable, zoomable canvas.
    space: space::Space,
    /// Silent research for the open vault: saved bodies in, source cards
    /// out through `space`'s outbox.
    research: research_host::ResearchHost,
    /// `TAPESTRY_GOTO=<folder-or-note>`: applied once, with no animation,
    /// when the first snapshot arrives.
    goto: Option<String>,
    /// The notes pane: writing that isn't rules.
    notebook: notes::Notes,
    /// Strokes on planes, grown into 3D objects.
    world_pane: world::World,
    /// Areas of images outlined and described as notes.
    regions: regions::Regions,
    highlights: highlight::Highlights,
    /// Brush marks drawn over any pane.
    marks: marks::Marks,
    /// Notes pulled out of the green select brush's tab.
    tabnote: tabnote::TabNote,
    /// The green select brush is chosen instead of `brush`.
    selecting: bool,
    /// The world folder: rule notes live in `rules/` inside it.
    world: std::path::PathBuf,
    editing: Option<Editing>,
    /// Turns the open note's prose into rule lines as it's written.
    translator: Option<translate::Translator>,
    last_poll: f64,
    brush: Brush,
    radius: f32,
    playing: bool,
    clock: f32,
    painting: Option<(KeyId, egui::Vec2)>,
    /// A mimic being dragged: the drag's keyframe.
    holding: Option<KeyId>,
    /// Reads notes by meaning, once its model is ready.
    embedder: embed::Embedder,
    /// Which way the canvas is turned, to see mimics in depth.
    view: swarm::View,
    /// Notes were read by their words while the model loaded: read them
    /// again by meaning once it's ready.
    meaning_pending: bool,
    /// The text of every note a mimic has read, for saying what two share.
    note_texts: std::collections::HashMap<String, String>,
    /// The keyframe picked on the timeline. What it made stays bright.
    selected: Option<KeyId>,
    drag: Option<Drag>,
    /// `TAPESTRY_SHOT=path:seconds` saves the window that long after the
    /// app starts, from whichever view shows, and quits, so the window can
    /// be checked without a person.
    shot: Option<shell::ShotSchedule>,
    /// When the app started, for the screenshot's wall-clock delay.
    started: std::time::Instant,
    hard: TextureHandle,
    soft: TextureHandle,
    /// The window's size and place last frame, and `window.json` as last
    /// written.
    window: (egui::Vec2, Option<Pos2>),
    window_saved: String,
    layout_at: f64,
    /// `shell.json` as last written: only a change is written.
    shell_saved: String,
}

/// Time per frame spent working out the canvas. When a scene costs more,
/// it plays in slow motion rather than freezing the window.
const BUDGET: std::time::Duration = std::time::Duration::from_millis(12);

/// One frame of simulation clock work. `None` while the Simulation view is
/// hidden: no clock, no catching up. Otherwise the clock left over and how
/// many ticks the playhead moves; it moves only while `running` (playing,
/// with the canvas caught up).
fn clock_step(
    destination: &shell::Destination,
    running: bool,
    clock: f32,
    dt: f32,
) -> Option<(f32, Tick)> {
    if !destination.runs_simulation_clock() {
        return None;
    }
    if !running {
        return Some((0.0, 0));
    }
    let clock = clock + dt.min(0.1);
    let ticks = (clock / DT) as Tick;
    Some((clock - ticks as f32 * DT, ticks.min(2)))
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        // The pen's pressure, tilt and rotation (egui sees a pen as a mouse).
        tablet::install(cc);
        // A Wacom tablet's fingers, through Wacom's own library.
        wacom::install(&cc.egui_ctx);
        install_fonts(&cc.egui_ctx);
        let mut visuals = egui::Visuals::light();
        visuals.panel_fill = PAPER;
        visuals.window_fill = PAPER;
        visuals.override_text_color = Some(INK);
        cc.egui_ctx.set_visuals(visuals);
        let world = world_dir();
        let rules = Rulebook::load(&world.join("rules")).unwrap_or_else(|e| {
            eprintln!("no rules in {}: {e}", world.display());
            Rulebook::default()
        });
        let engine = world.parent().map_or(world.clone(), |p| p.to_path_buf());
        // Fresh and screenshot runs never write the user's vault choice.
        // `TAPESTRY_VAULT=<dir>` opens that folder without remembering it.
        let vault_host = match std::env::var_os("TAPESTRY_VAULT") {
            Some(dir) => vault_host::VaultHost::start_at(PathBuf::from(dir), cc.egui_ctx.clone()),
            None => vault_host::VaultHost::start(
                std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../world/vault"),
                !fresh_start(),
                cc.egui_ctx.clone(),
            ),
        };
        let embedder = embed::Embedder::new();
        let env = |k: &str| std::env::var(k).ok();
        let research = research_host::for_app(&cc.egui_ctx, Arc::new(embedder.clone()), &env);
        if research_host::research_enabled(&env) {
            // Research compares notes by meaning once the model is ready.
            embedder.start(&cc.egui_ctx);
        }
        Self {
            timeline: Timeline::new(rules),
            // `TAPESTRY_FILL=files` (or canvas, rules…) opens with that pane's
            // destination filling the window.
            destination: std::env::var("TAPESTRY_FILL")
                .ok()
                .and_then(|name| shell::fill_destination(&name))
                .unwrap_or_default(),
            ide: {
                let mut ide = ide::Ide::new(engine);
                ide.serve_world(world.clone());
                ide
            },
            vault_host,
            explorer: shell::ExplorerState::default(),
            palette: shell::PaletteState::default(),
            chords: shell_input::ShellChords::default(),
            space: space::Space::default(),
            research,
            goto: std::env::var("TAPESTRY_GOTO").ok(),
            notebook: notes::Notes::new(&world),
            world_pane: world::World::new(cc.wgpu_render_state.clone(), fresh_start()),
            regions: regions::Regions::new(),
            highlights: highlight::Highlights::new(&cc.egui_ctx),
            marks: marks::Marks::new(),
            tabnote: tabnote::TabNote::default(),
            selecting: false,
            world,
            editing: None,
            translator: None,
            last_poll: 0.0,
            brush: Brush::Ink,
            radius: 5.0,
            playing: true,
            clock: 0.0,
            painting: None,
            holding: None,
            embedder,
            // `TAPESTRY_VIEW=yaw,pitch` (radians) opens with the canvas turned.
            view: std::env::var("TAPESTRY_VIEW")
                .ok()
                .and_then(|v| {
                    let (y, p) = v.split_once(',')?;
                    Some(swarm::View { yaw: y.trim().parse().ok()?, pitch: p.trim().parse().ok()? })
                })
                .unwrap_or_default(),
            meaning_pending: false,
            note_texts: std::collections::HashMap::new(),
            selected: None,
            drag: None,
            shot: std::env::var("TAPESTRY_SHOT")
                .ok()
                .and_then(|v| shell::ShotSchedule::parse(&v)),
            started: std::time::Instant::now(),
            hard: dot_texture(&cc.egui_ctx, "hard", 0.72),
            soft: dot_texture(&cc.egui_ctx, "soft", 0.0),
            window: (vec2(1480.0, 920.0), None),
            window_saved: String::new(),
            layout_at: 0.0,
            shell_saved: String::new(),
        }
    }

    /// Put the shell back as it was left on this computer: the explorer,
    /// the files view's folder, and the open editors. Before there was a
    /// `shell.json`, take the folder and editors from the old synced layout
    /// record, which is only read. The window opens on the graph workspace.
    fn reopen(&mut self) {
        if fresh_start() {
            // A fresh run starts from the default shell and never writes it
            // over the saved one (see `shell_write_due`).
            return;
        }
        let saved = match ide::state_dir() {
            Some(dir) => shell::read_saved_shell(std::fs::read_to_string(dir.join("shell.json"))),
            None => shell::SavedShell::Missing,
        };
        let (root, here, editors) = match saved {
            shell::SavedShell::Saved(state) => {
                state.apply_explorer(&mut self.explorer);
                (state.files_root, state.files_here, state.editors)
            }
            // Unreadable: the default shell, written only once it changes.
            shell::SavedShell::Unusable => (None, None, Vec::new()),
            shell::SavedShell::Missing => {
                let legacy = self
                    .ide
                    .synced
                    .get("layout")
                    .map(|v| shell::legacy_layout_place(&v))
                    .unwrap_or_default();
                (
                    legacy.root.map(|k| sync::path_of(&k)),
                    legacy.here.map(|k| sync::path_of(&k)),
                    legacy.files.iter().map(|k| sync::path_of(k)).collect(),
                )
            }
        };
        // An editor whose file isn't on this computer just doesn't open.
        for path in &editors {
            self.ide.reopen(path);
        }
        if let (Some(root), Some(here)) = (root, here) {
            self.ide.return_to(root, here);
        }
        // What was just restored is already on disk: only a change is written.
        self.shell_saved = self.shell_text();
    }

    /// The running shell as `shell.json` would hold it.
    fn shell_text(&self) -> String {
        let editors = self.ide.buffers.keys().cloned().collect();
        shell::ShellState::capture(&self.explorer, self.ide.place(), editors).to_json()
    }

    /// Keep what changed: the shell, the folder's camera, the window. The
    /// synced `layout` record from the old docked panes is never written.
    fn save_layout(&mut self) {
        if self.shot.is_some() {
            return;
        }
        let text = self.shell_text();
        if shell_write_due(fresh_start(), &text, &self.shell_saved) {
            ide::save_state("shell.json", &text);
            self.shell_saved = text;
        }
        self.ide.remember_view();
        self.ide.synced.write();
        let (size, at) = self.window;
        let window = Window { size: size.into(), at: at.map(Into::into) };
        if let Ok(text) = serde_json::to_string(&window)
            && text != self.window_saved
        {
            ide::save_state("window.json", &text);
            self.window_saved = text;
        }
    }

    /// Take up what another computer changed.
    fn take_synced(&mut self) {
        self.ide.take_synced();
    }

    /// Apply the shell chords the raw-input hook took out this frame.
    fn apply_chords(&mut self) {
        let chords = std::mem::take(&mut self.chords);
        if chords.open_palette {
            self.palette.open_fresh();
        }
        if chords.exit_view
            && let Some(next) = shell_input::route_exit_chord(&self.destination)
        {
            self.destination = next;
        }
        if chords.toggle_explorer {
            let (next, mode) =
                shell_input::route_explorer_toggle(&self.destination, self.explorer.mode);
            self.destination = next;
            self.explorer.mode = mode;
        }
    }

    /// Who has the keyboard this frame, for the shell's one input policy.
    fn key_focus(&self, ui: &egui::Ui) -> shell_input::KeyFocus {
        shell_input::KeyFocus {
            palette_open: self.palette.open,
            // A text field, an opened editor or terminal card, or a terminal
            // with the keyboard gets every key, Space and Ctrl+Z too.
            owner_claims_keyboard: ui.ctx().egui_wants_keyboard_input()
                || self.ide.terminal_active()
                // An opened card counts only while its view shows.
                || shell_input::opened_card_claims_keyboard(
                    &self.destination,
                    self.ide.has_focus(),
                ),
            // A picked keyframe, or a rule or note card being written,
            // is the hosted tool's own use for Esc.
            tool_claims_escape: shell_input::tool_claims_escape(
                &self.destination,
                shell_input::ToolEscape {
                    keyframe_picked: self.selected.is_some(),
                    rule_editing: self.editing.is_some(),
                    note_editing: self.notebook.is_editing(),
                    region_drawing: self.regions.claims_escape(),
                },
            ),
        }
    }

    /// Esc by the shell's precedence, then the simulation's own keys while
    /// it's the hosted view and nothing else has the keyboard.
    fn keyboard(&mut self, ui: &egui::Ui) {
        let focus = self.key_focus(ui);
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            let consume = |ui: &egui::Ui| {
                ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape));
            };
            match shell_input::route_escape(&self.destination, focus) {
                shell_input::EscapeRoute::ClosePalette => {
                    self.palette.open = false;
                    consume(ui);
                    return;
                }
                // The editor, terminal, or tool reads Esc itself.
                shell_input::EscapeRoute::Owner => {}
                shell_input::EscapeRoute::ReturnToGraph => {
                    self.destination = shell::Destination::Graph;
                    consume(ui);
                    return;
                }
                shell_input::EscapeRoute::GraphCancel => {
                    self.space.cancel();
                    consume(ui);
                }
            }
        }
        if !shell_input::simulation_keys_active(&self.destination, focus) {
            if !focus.palette_open && !focus.owner_claims_keyboard {
                let chord =
                    ui.input(|i| space::undo::chord(i.modifiers, i.key_pressed(egui::Key::Z)));
                if self.destination == shell::Destination::Graph {
                    // On the graph Cmd-Z and Cmd-Shift-Z undo canvas edits;
                    // marks no longer receive them there.
                    match chord {
                        Some(space::undo::Chord::Undo) => self.space.undo(),
                        Some(space::undo::Chord::Redo) => self.space.redo(),
                        None => {}
                    }
                } else if chord.is_some() {
                    // Marks sit over every hosted view, so their undo works
                    // anywhere else the keyboard is free.
                    self.marks.undo();
                }
            }
            return;
        }
        let idle = self.painting.is_none() && self.drag.is_none();
        ui.input(|i| {
            if i.key_pressed(egui::Key::Space) {
                self.playing = !self.playing;
            }
            if i.modifiers.command && i.key_pressed(egui::Key::Z) && idle && !self.marks.undo() {
                self.timeline.undo();
            }
            if (i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace))
                && idle
                && let Some(id) = self.selected.take()
            {
                self.timeline.remove(id);
            }
            if i.key_pressed(egui::Key::Escape) {
                self.selected = None;
            }
            for (n, key) in [
                egui::Key::Num1,
                egui::Key::Num2,
                egui::Key::Num3,
                egui::Key::Num4,
                egui::Key::Num5,
                egui::Key::Num6,
            ]
            .into_iter()
            .enumerate()
            {
                if i.key_pressed(key) {
                    self.brush = Brush::ALL[n];
                    self.selecting = false;
                }
            }
            if i.key_pressed(egui::Key::Num7) {
                self.choose_select();
            }
            if !self.playing && idle {
                let t = self.timeline.playhead();
                if i.key_pressed(egui::Key::ArrowRight) {
                    self.timeline.set_playhead(t + 1);
                }
                if i.key_pressed(egui::Key::ArrowLeft) {
                    self.timeline.set_playhead(t.saturating_sub(1));
                }
            }
            if i.key_pressed(egui::Key::Home) && idle {
                self.timeline.set_playhead(0);
            }
        });
        // A deleted or undone keyframe can't stay selected.
        if let Some(id) = self.selected
            && self.timeline.key(id).is_none()
        {
            self.selected = None;
        }
    }

    /// Advance the playhead with real time (only once the canvas has caught
    /// up, so a heavy scene slows down instead of falling behind), then work
    /// the canvas out toward it within the frame's budget.
    /// Nothing runs while the Simulation view is hidden: it picks up where
    /// it stood when it shows again.
    fn run_clock(&mut self, ui: &egui::Ui) {
        let deadline = std::time::Instant::now() + BUDGET;
        let running = self.playing && self.timeline.caught_up();
        let dt = ui.input(|i| i.stable_dt);
        let Some((clock, ticks)) = clock_step(&self.destination, running, self.clock, dt) else {
            return;
        };
        self.clock = clock;
        if ticks > 0 {
            self.timeline
                .set_playhead(self.timeline.playhead() + ticks);
        }
        self.timeline.catch_up(Some(deadline));
        if self.playing || !self.timeline.caught_up() {
            ui.ctx().request_repaint();
        }
    }

    fn top_bar(&mut self, ui: &mut egui::Ui) {
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.label(RichText::new("Tapestry").font(title(24.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(24.0);
                if quiet_link(ui, "draw anywhere", self.marks.anywhere).clicked() {
                    self.marks.anywhere = !self.marks.anywhere;
                }
                ui.add_space(16.0);
                let s = self.timeline.state();
                ui.label(
                    RichText::new(format!("{} particles", s.particles.len()))
                        .color(FAINT)
                        .size(16.0),
                );
                if !self.timeline.caught_up() {
                    ui.add_space(16.0);
                    ui.label(RichText::new("catching up…").color(DOT).size(16.0));
                }
            });
        });
        ui.add_space(8.0);
    }

    /// A mimic for every note in `world/notes`, carrying what it says. A
    /// note already carried is read again only if it changed.
    fn read_notes(&mut self, ctx: &egui::Context) {
        self.embedder.start(ctx);
        let notes = self.notebook.all();
        self.read_texts(notes);
    }

    /// Give each note (name, title, text) a mimic, or its mimic the note as
    /// it now reads: by meaning if the model is ready, else by its words.
    fn read_texts(&mut self, notes: Vec<(String, String, String)>) {
        if self.embedder.loading() {
            self.meaning_pending = true;
        }
        for (name, title, text) in notes {
            let vector = self
                .embedder
                .vector(&text)
                .unwrap_or_else(|| tapestry_canvas::note_vector(&text));
            let same = self.timeline.state().swarm.carrier(&name).is_some_and(|m| {
                m.input == vector && m.note.as_ref().is_some_and(|n| n.title == title)
            });
            self.note_texts.insert(name.clone(), text);
            if same {
                continue;
            }
            // Somewhere steady for each note, all over the canvas.
            let id = tapestry_canvas::note_id(&name);
            let pos = glam::Vec2::new(150.0 + (id % 1300) as f32, 150.0 + ((id >> 20) % 700) as f32);
            self.timeline.read_note(&name, &title, pos, vector);
        }
    }

    /// Once the model's ready, the notes read by their words meanwhile are
    /// read again by meaning.
    fn reread_by_meaning(&mut self) {
        if !self.meaning_pending || !self.embedder.ready() {
            return;
        }
        self.meaning_pending = false;
        let carried: Vec<(String, String, String)> = self
            .timeline
            .state()
            .swarm
            .mimics
            .iter()
            .filter_map(|m| m.note.as_ref())
            .filter_map(|n| Some((n.name.clone(), n.title.clone(), self.note_texts.get(&n.name)?.clone())))
            .collect();
        self.read_texts(carried);
    }

    fn palette(&mut self, ui: &mut egui::Ui) {
        ui.add_space(16.0);
        let rows = Brush::ALL.into_iter().map(Some).chain([None]);
        for (n, brush) in rows.enumerate() {
            let chosen = match brush {
                Some(b) => !self.selecting && self.brush == b,
                None => self.selecting,
            };
            let (rect, response) = ui.allocate_exact_size(vec2(118.0, 40.0), Sense::click());
            let p = ui.painter();
            let c = pos2(rect.left() + 28.0, rect.center().y);
            p.circle_filled(c, 11.0, brush.map_or(marks::SELECT, swatch));
            if chosen {
                p.circle_stroke(c, 15.0, Stroke::new(1.5, INK));
            }
            let color = if chosen || response.hovered() {
                INK
            } else {
                FAINT
            };
            p.text(
                pos2(c.x + 24.0, c.y),
                Align2::LEFT_CENTER,
                brush.map_or("select", Brush::name),
                FontId::proportional(20.0),
                color,
            );
            p.text(
                pos2(rect.right() - 4.0, c.y),
                Align2::RIGHT_CENTER,
                (n + 1).to_string(),
                FontId::proportional(13.0),
                RULE_LINE,
            );
            if response.clicked() {
                match brush {
                    Some(b) => {
                        self.brush = b;
                        self.selecting = false;
                    }
                    None => self.choose_select(),
                }
            }
        }
        ui.add_space(16.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            if quiet_link(ui, "draw anywhere", self.marks.anywhere).clicked() {
                self.marks.anywhere = !self.marks.anywhere;
            }
        });
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            if quiet_link(ui, "mimics read the notes", false).clicked() {
                self.read_notes(ui.ctx());
            }
        });
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            ui.label(RichText::new(self.embedder.describe()).size(13.0).color(FAINT));
        });
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            let deep = self.timeline.state().swarm.depth;
            if quiet_link(ui, "mimics in 3D", deep).clicked() {
                self.timeline.set_depth(!deep);
            }
            if self.view.turned() && quiet_link(ui, "face the paper", false).clicked() {
                self.view = swarm::View::default();
            }
        });
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            ui.label(RichText::new("right-drag the canvas to turn it").size(13.0).color(FAINT));
        });
        ui.horizontal_wrapped(|ui| {
            ui.add_space(16.0);
            ui.label(
                RichText::new("or hold Option and drag, on any pane. Esc stops.")
                    .color(FAINT)
                    .size(14.0),
            );
        });
        if self.marks.any() {
            ui.horizontal(|ui| {
                ui.add_space(16.0);
                if quiet_link(ui, "clear marks", false).clicked() {
                    self.marks.clear();
                }
            });
        }
        ui.add_space(24.0);
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            ui.label(RichText::new("size").color(FAINT).size(17.0));
        });
        ui.horizontal(|ui| {
            ui.add_space(16.0);
            if quiet_link(ui, "−", false).clicked() {
                self.radius = (self.radius - 1.0).max(2.0);
            }
            ui.label(RichText::new(format!("{:.0}", self.radius)).size(18.0));
            if quiet_link(ui, "+", false).clicked() {
                self.radius = (self.radius + 1.0).min(24.0);
            }
        });
        ui.add_space(24.0);
        ui.horizontal_wrapped(|ui| {
            ui.add_space(16.0);
            ui.label(
                RichText::new("scroll on the canvas to resize")
                    .color(FAINT)
                    .size(14.0),
            );
        });
    }

    /// The green brush selects anywhere, so choosing it draws anywhere.
    fn choose_select(&mut self) {
        self.selecting = true;
        self.marks.anywhere = true;
    }

    fn tool(&self) -> marks::Tool {
        if self.selecting {
            marks::Tool::Select
        } else {
            marks::Tool::Paint(self.brush)
        }
    }

    fn notes(&mut self, ui: &mut egui::Ui) {
        ui.add_space(14.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new("Rules").font(title(22.0)));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if quiet_link(ui, "+ new rule", false).clicked() {
                    self.new_rule();
                }
            });
        });
        ui.label(
            RichText::new("Nothing acts on anything else until a note says how.")
                .color(FAINT)
                .size(15.0),
        );
        ui.label(
            RichText::new(format!("{}", self.world.join("rules").display()))
                .color(RULE_LINE)
                .size(12.0),
        );
        ui.add_space(12.0);
        let notes = self.timeline.rules().notes.clone();
        for note in &notes {
            let on = self.timeline.rule_on(&note.name);
            let editing = self.editing.as_ref().is_some_and(|e| e.name == note.name);
            let now = ui.input(|i| i.time);
            let card = egui::Frame::new()
                .fill(SHEET)
                .stroke(Stroke::new(1.5, if on { INK } else { MUTED }))
                .corner_radius(CornerRadius::same(14))
                .inner_margin(egui::Margin::symmetric(16, 12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(&note.title).font(title(19.0)));
                    let r = ui.max_rect();
                    let y = ui.cursor().top() + 2.0;
                    ui.painter().line_segment(
                        [pos2(r.left(), y), pos2(r.right(), y)],
                        Stroke::new(1.2, INK),
                    );
                    ui.add_space(8.0);
                    if editing && let Some(ed) = &mut self.editing {
                        if let Some(tr) = &mut self.translator
                            && tr.frame(&mut ed.text, now, ui.ctx())
                        {
                            ed.changed_at = now;
                        }
                        let id = ui.make_persistent_id(("rule-editor", &note.name));
                        edit::keys(ui, id, &mut ed.text, Some("//"));
                        let response = ui.add(
                            egui::TextEdit::multiline(&mut ed.text)
                                .id(id)
                                .font(FontId::monospace(13.0))
                                .desired_width(f32::INFINITY)
                                .desired_rows(6)
                                .frame(egui::Frame::NONE),
                        );
                        if response.changed() {
                            ed.changed_at = now;
                        }
                        if ed.focus {
                            response.request_focus();
                            ed.focus = false;
                        }
                        if let Some(tr) = &mut self.translator {
                            tr.show(ui, &ed.text);
                        }
                        return;
                    }
                    if !note.text.is_empty() {
                        ui.label(RichText::new(&note.text).size(16.0));
                        ui.add_space(4.0);
                    }
                    for b in &note.basics {
                        ui.label(RichText::new(b.to_string()).color(FAINT).size(13.0));
                    }
                    for problem in &note.problems {
                        ui.label(
                            RichText::new(format!("line {}: {}", problem.line, problem.message))
                                .color(DOT)
                                .size(13.0),
                        );
                    }
                    if note.inert() {
                        let color = if on { DOT } else { FAINT };
                        ui.label(
                            RichText::new("does nothing: nothing here says what to do yet")
                                .color(color)
                                .size(14.0),
                        );
                    }
                });
            // The red dot on the card's corner is its switch.
            let corner = card.response.rect.left_top() + vec2(4.0, 4.0);
            let dot_rect = Rect::from_center_size(corner, vec2(26.0, 26.0));
            if editing {
                // Escape, or a click anywhere off the card, puts it down.
                let off = ui.input(|i| {
                    i.key_pressed(egui::Key::Escape)
                        || (i.pointer.primary_pressed()
                            && i.pointer
                                .interact_pos()
                                .is_some_and(|p| !card.response.rect.contains(p)))
                });
                if off {
                    self.stop_editing();
                } else {
                    self.autosave(now);
                }
            } else {
                // Click a card to write in it.
                let click = ui.interact(
                    card.response.rect,
                    ui.id().with(("rule-card", &note.name)),
                    Sense::click(),
                );
                if click.hovered() && !dot_rect.contains(click.hover_pos().unwrap_or(corner)) {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Text);
                }
                if click.clicked()
                    && !click.interact_pointer_pos().is_some_and(|p| dot_rect.contains(p))
                {
                    self.edit_note(&note.name);
                }
            }
            let dot = ui.interact(
                dot_rect,
                ui.id().with(("rule-dot", &note.name)),
                Sense::click(),
            );
            let p = ui.painter();
            if on {
                p.circle_filled(corner, 10.0, DOT);
            } else {
                p.circle_filled(corner, 10.0, SHEET);
                p.circle_stroke(corner, 10.0, Stroke::new(1.5, MUTED));
            }
            if dot.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if dot.clicked() && self.painting.is_none() && self.timeline.caught_up() {
                self.timeline.set_rule(&note.name, !on);
            }
            ui.add_space(14.0);
        }
    }

    fn rule_path(&self, name: &str) -> std::path::PathBuf {
        self.world.join("rules").join(format!("{name}.tree"))
    }

    fn edit_note(&mut self, name: &str) {
        self.stop_editing();
        if let Some(note) = self.timeline.rules().get(name) {
            self.translator = Some(translate::Translator::new(&note.source));
            self.editing = Some(Editing {
                name: note.name.clone(),
                text: note.source.clone(),
                saved: note.source.clone(),
                changed_at: 0.0,
                focus: true,
            });
        }
    }

    /// Write the open note if it has changed and typing has paused.
    fn autosave(&mut self, now: f64) {
        let Some(ed) = &self.editing else { return };
        if ed.text == ed.saved {
            return;
        }
        // The app repaints at least every half second, so this comes round.
        if now - ed.changed_at < AUTOSAVE {
            return;
        }
        self.save_open_note();
    }

    fn save_open_note(&mut self) {
        let Some(ed) = &mut self.editing else { return };
        if ed.text == ed.saved {
            return;
        }
        let path = self.world.join("rules").join(format!("{}.tree", ed.name));
        match std::fs::write(&path, &ed.text) {
            Ok(()) => ed.saved = ed.text.clone(),
            Err(e) => eprintln!("couldn't save {}: {e}", path.display()),
        }
        self.reload_rules();
    }

    /// Save the open note and put it down.
    fn stop_editing(&mut self) {
        if self.editing.is_none() {
            return;
        }
        self.save_open_note();
        self.editing = None;
        self.translator = None;
        self.reload_rules();
    }

    /// Read `world/rules` again. Unchanged notes change nothing; a changed
    /// one replays the canvas under it. The note being edited runs as its
    /// draft does, so the canvas answers rule lines as they're written; only
    /// its rule lines count, so typing prose doesn't replay anything.
    fn reload_rules(&mut self) {
        match Rulebook::load(&self.world.join("rules")) {
            Ok(mut rules) => {
                if let Some(ed) = &mut self.editing
                    && let Some(i) = rules.index(&ed.name)
                {
                    // Changed on disk (by Claude in a terminal, say) while
                    // open but untouched here since: take the new version.
                    let disk = &rules.notes[i].source;
                    if *disk != ed.saved && ed.text == ed.saved {
                        ed.text = disk.clone();
                        ed.saved = disk.clone();
                    }
                    let draft = tapestry_canvas::RuleNote::parse(&ed.name, &ed.text);
                    rules.notes[i].basics = draft.basics;
                    rules.notes[i].problems = draft.problems;
                }
                self.timeline.set_rules(rules);
            }
            Err(e) => eprintln!("couldn't read rules: {e}"),
        }
    }

    fn new_rule(&mut self) {
        let dir = self.world.join("rules");
        let _ = std::fs::create_dir_all(&dir);
        let name = (1..)
            .map(|n| format!("untitled-{n}"))
            .find(|n| !self.rule_path(n).exists())
            .unwrap();
        if std::fs::write(self.rule_path(&name), translate::NEW_NOTE).is_ok() {
            self.reload_rules();
            self.edit_note(&name);
        }
    }

    /// Play controls, then one lane per brush and one for rule notes.
    /// Click a keyframe to pick it, drag it to move it, delete to remove it.
    /// Anywhere else on the lanes scrubs.
    fn timeline_bar(&mut self, ui: &mut egui::Ui) {
        const LANE: f32 = 15.0;
        const LABELS: f32 = 64.0;
        let lanes = Brush::ALL.len() + 1;
        let now = self.timeline.playhead();
        let end = (self.timeline.last_key_tick() + 5 * TICKS_PER_SECOND)
            .max(now + 2 * TICKS_PER_SECOND)
            .max(20 * TICKS_PER_SECOND);
        let end = end.div_ceil(5 * TICKS_PER_SECOND) * 5 * TICKS_PER_SECOND;

        ui.add_space(10.0);
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            ui.vertical(|ui| {
                ui.set_width(120.0);
                let label = if self.playing { "pause" } else { "play" };
                if quiet_link(ui, label, true).clicked() {
                    self.playing = !self.playing;
                }
                ui.label(
                    RichText::new(format!("{:.2} s", now as f32 / TICKS_PER_SECOND as f32))
                        .size(18.0)
                        .color(MUTED),
                );
            });

            let width = ui.available_width() - 24.0;
            let height = lanes as f32 * LANE + 20.0;
            let (rect, response) =
                ui.allocate_exact_size(vec2(width, height), Sense::click_and_drag());
            let track = Rect::from_min_max(
                pos2(rect.left() + LABELS, rect.top()),
                pos2(rect.right(), rect.top() + lanes as f32 * LANE),
            );
            let x_of = |t: Tick| track.left() + t as f32 / end as f32 * track.width();
            let tick_at = |x: f32| {
                let f = ((x - track.left()) / track.width()).clamp(0.0, 1.0);
                (f * end as f32).round() as Tick
            };
            let lane_of = |body: &Body| match body {
                Body::Stroke(s) => Brush::ALL.iter().position(|b| *b == s.brush).unwrap(),
                Body::Rule { .. } => Brush::ALL.len(),
                // Whatever's done to the swarm goes in the mimics' lane.
                _ => Brush::ALL.iter().position(|b| *b == Brush::Mimic).unwrap(),
            };
            let y_of = |lane: usize| track.top() + (lane as f32 + 0.5) * LANE;

            // Hit boxes: a stroke covers the time it was painted over.
            let marks: Vec<(KeyId, Rect)> = self
                .timeline
                .keys()
                .map(|k| {
                    let x0 = x_of(k.tick);
                    let x1 = x_of(k.tick + self.timeline.span(k.id)).max(x0);
                    let y = y_of(lane_of(&k.body));
                    (
                        k.id,
                        Rect::from_min_max(pos2(x0 - 6.0, y - 6.0), pos2(x1 + 6.0, y + 6.0)),
                    )
                })
                .collect();
            let pointer = ui.input(|i| i.pointer.interact_pos());
            let hit = |p: Pos2| marks.iter().rev().find(|(_, r)| r.contains(p)).map(|m| m.0);
            let hovered = response.hover_pos().and_then(hit);
            let busy = self.painting.is_some();

            let origin = ui.input(|i| i.pointer.press_origin());
            if response.drag_started()
                && !busy
                && let Some(p) = origin
                && let Some(id) = hit(p)
            {
                let tick = self.timeline.key(id).map_or(0, |k| k.tick);
                self.selected = Some(id);
                self.drag = Some(Drag {
                    id,
                    grab: p.x - x_of(tick),
                    to: tick,
                });
            }
            if let Some(drag) = &mut self.drag {
                if let Some(p) = pointer {
                    drag.to = tick_at(p.x - drag.grab);
                }
                if response.drag_stopped() || !response.dragged() {
                    let (id, to) = (drag.id, drag.to);
                    self.drag = None;
                    self.timeline.move_key(id, to);
                }
            } else if response.clicked() && !busy {
                self.selected = pointer.and_then(hit);
                if self.selected.is_none()
                    && let Some(p) = pointer
                {
                    self.timeline.set_playhead(tick_at(p.x));
                    self.playing = false;
                }
            } else if response.dragged() && !busy && let Some(p) = pointer {
                self.timeline.set_playhead(tick_at(p.x));
                self.playing = false;
            }
            if hovered.is_some() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Grab);
            }

            let p = ui.painter();
            for (lane, name) in Brush::ALL
                .iter()
                .map(|b| b.name())
                .chain(["rules"])
                .enumerate()
            {
                let y = y_of(lane);
                p.text(
                    pos2(rect.left(), y),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(12.0),
                    FAINT,
                );
                p.line_segment(
                    [pos2(track.left(), y), pos2(track.right(), y)],
                    Stroke::new(1.0, RULE_LINE),
                );
            }
            let axis = track.bottom() + 2.0;
            for s in (0..=end).step_by(5 * TICKS_PER_SECOND as usize) {
                let x = x_of(s);
                p.line_segment(
                    [pos2(x, track.top()), pos2(x, axis + 3.0)],
                    Stroke::new(1.0, RULE_LINE),
                );
                p.text(
                    pos2(x, axis + 4.0),
                    Align2::CENTER_TOP,
                    format!("{}", s / TICKS_PER_SECOND),
                    FontId::proportional(11.0),
                    FAINT,
                );
            }

            for k in self.timeline.keys() {
                let dragged = self.drag.as_ref().filter(|d| d.id == k.id);
                let tick = dragged.map_or(k.tick, |d| d.to);
                let x0 = x_of(tick);
                let x1 = x_of(tick + self.timeline.span(k.id)).max(x0);
                let y = y_of(lane_of(&k.body));
                let picked = self.selected == Some(k.id);
                let hot = picked || hovered == Some(k.id);
                if dragged.is_some() && tick != k.tick {
                    // Where it was, until it's let go.
                    p.circle_stroke(pos2(x_of(k.tick), y), 4.0, Stroke::new(1.0, FAINT));
                }
                match &k.body {
                    Body::Stroke(st) => {
                        let color = swatch(st.brush);
                        if x1 - x0 > 1.0 {
                            p.line_segment(
                                [pos2(x0, y), pos2(x1, y)],
                                Stroke::new(4.0, color.gamma_multiply(0.6)),
                            );
                        }
                        p.circle_filled(pos2(x0, y), if hot { 5.5 } else { 4.0 }, color);
                    }
                    Body::Rule { on, .. } => {
                        let r = if hot { 6.5 } else { 5.0 };
                        let c = pos2(x0, y);
                        let pts = vec![
                            c + vec2(0.0, -r),
                            c + vec2(r, 0.0),
                            c + vec2(0.0, r),
                            c + vec2(-r, 0.0),
                        ];
                        let fill = if *on { DOT } else { PAPER };
                        p.add(Shape::convex_polygon(pts, fill, Stroke::new(1.2, DOT)));
                    }
                    Body::Drag { .. } => {
                        let color = swatch(Brush::Mimic);
                        if x1 - x0 > 1.0 {
                            p.line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(2.0, color.gamma_multiply(0.6)));
                        }
                        p.circle_stroke(pos2(x0, y), if hot { 5.5 } else { 4.0 }, Stroke::new(1.5, color));
                    }
                    body => {
                        // A note read, a cut, a pin, a ruling: small squares.
                        let r = if hot { 4.5 } else { 3.5 };
                        let fill = match body {
                            Body::Note { .. } => swatch(Brush::Mimic),
                            Body::Verdict { keep: true, .. } | Body::Pin { on: true, .. } => DOT,
                            _ => PAPER,
                        };
                        p.rect(
                            Rect::from_center_size(pos2(x0, y), vec2(r * 2.0, r * 2.0)),
                            CornerRadius::same(1),
                            fill,
                            Stroke::new(1.2, swatch(Brush::Mimic)),
                            egui::StrokeKind::Inside,
                        );
                    }
                }
                if picked {
                    p.circle_stroke(pos2(x0, y), 8.5, Stroke::new(1.2, INK));
                }
            }

            let x = x_of(now);
            p.line_segment(
                [pos2(x, track.top() - 4.0), pos2(x, axis)],
                Stroke::new(1.5, INK),
            );
            p.circle_filled(pos2(x, track.top() - 4.0), 3.0, INK);
            if !self.timeline.caught_up() {
                // How far the canvas has been worked out so far.
                let shown = x_of(self.timeline.tick());
                p.line_segment(
                    [pos2(shown, track.top()), pos2(shown, axis)],
                    Stroke::new(1.0, DOT),
                );
            }
        });

        // What the picked (or hovered) keyframe is, in words.
        let about = self.selected.or(self.drag.as_ref().map(|d| d.id));
        let line = about.and_then(|id| self.timeline.key(id)).map(|k| {
            let at = k.tick as f32 / TICKS_PER_SECOND as f32;
            let what = match &k.body {
                Body::Stroke(s) => format!("{} stroke at {at:.2} s", s.brush.name()),
                Body::Rule { rule, on } => format!(
                    "“{}” switched {} at {at:.2} s",
                    self.timeline
                        .rules()
                        .get(rule)
                        .map_or(format!("{rule} (no such note)"), |n| n.title.clone()),
                    if *on { "on" } else { "off" }
                ),
                Body::Note { title, .. } => format!("a mimic reads “{title}” at {at:.2} s"),
                Body::Drag { samples, .. } => format!(
                    "a mimic dragged for {:.1} s at {at:.2} s",
                    samples.last().map_or(0, |s| s.dt) as f32 / TICKS_PER_SECOND as f32
                ),
                Body::Cut { .. } => format!("a link cut at {at:.2} s"),
                Body::Depth { on } => format!("mimics {} at {at:.2} s", if *on { "in 3D" } else { "flat again" }),
                Body::Pin { on, .. } => format!("a mimic {} at {at:.2} s", if *on { "pinned" } else { "let go" }),
                Body::Verdict { a, b, keep } => {
                    let name = |n: &String| self.note_texts.get(n).map_or(n.clone(), |t| swarm::title(t));
                    format!(
                        "“{}” and “{}” {} at {at:.2} s",
                        name(a),
                        name(b),
                        if *keep { "kept together" } else { "turned down" }
                    )
                }
            };
            format!("{what}  ·  drag to move, delete to remove, esc to let go")
        });
        ui.horizontal(|ui| {
            ui.add_space(24.0 + 120.0 + 64.0 + 8.0);
            ui.label(
                RichText::new(line.unwrap_or_default())
                    .size(14.0)
                    .color(MUTED),
            );
        });
        ui.add_space(6.0);
    }

    fn canvas(&mut self, ui: &mut egui::Ui) {
        let avail = ui.available_rect_before_wrap().shrink2(vec2(12.0, 6.0));
        let scale = (avail.width() / WIDTH).min(avail.height() / HEIGHT);
        let size = vec2(WIDTH, HEIGHT) * scale;
        let sheet = Rect::from_center_size(avail.center(), size);
        let cam = swarm::Camera::new(sheet.min, scale, self.view);
        let to_screen = |p: glam::Vec2| cam.flat(p);
        // Where the pointer is on the paper (the canvas may be turned).
        let to_world = |p: Pos2| cam.unproject(p, 0.0);

        let response = ui.allocate_rect(sheet, Sense::drag());
        let pointer = response.hover_pos();
        self.marks.sheet(sheet);
        // Dragging with the right button turns the canvas, to see in depth.
        if response.dragged_by(egui::PointerButton::Secondary) {
            self.view.turn(response.drag_delta());
        }

        if response.hovered() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y);
            if scroll != 0.0 {
                self.radius = (self.radius * (scroll * 0.004).exp()).clamp(2.0, 24.0);
            }
            ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair);
        }

        // A press on a mimic takes hold of it rather than painting: it goes
        // where it's dragged, while time runs, and pulls its partners along.
        let swarm_now = &self.timeline.state().swarm;
        let on_mimic = |p: Pos2| swarm::mimic_at(swarm_now, &cam, p);
        // Where the pointer is at a mimic's depth.
        let at_depth = |id: u64, p: Pos2| cam.unproject(p, swarm_now.mimic(id).map_or(0.0, |m| m.core.z));
        let pressed_mimic = response
            .drag_started_by(egui::PointerButton::Primary)
            .then(|| response.interact_pointer_pos())
            .flatten()
            .filter(|_| !self.selecting)
            .and_then(|p| on_mimic(p).map(|id| (id, p)));
        let double = response.hovered() && ui.input(|i| i.pointer.button_double_clicked(egui::PointerButton::Primary));
        let pin = double.then(|| pointer.and_then(on_mimic)).flatten().map(|id| {
            (id, !swarm_now.mimic(id).is_some_and(|m| m.pinned))
        });
        let right = response.hovered() && ui.input(|i| i.pointer.secondary_clicked());
        let cut = right
            .then(|| pointer.and_then(|p| swarm::link_at(swarm_now, &cam, p)))
            .flatten();
        let held = self.holding.and_then(|k| match self.timeline.key(k).map(|k| &k.body) {
            Some(Body::Drag { mimic, .. }) => Some(*mimic),
            _ => None,
        });
        let dragged_to = held
            .zip(response.interact_pointer_pos())
            .map(|(id, p)| at_depth(id, p));
        let pressed_mimic = pressed_mimic.map(|(id, p)| (id, at_depth(id, p)));
        if let Some((id, at)) = pressed_mimic {
            self.selected = None;
            self.holding = Some(self.timeline.begin_drag(id, at));
        }
        if let Some(drag) = self.holding {
            if response.dragged_by(egui::PointerButton::Primary) {
                if let Some(at) = dragged_to {
                    self.timeline.extend_drag(drag, at);
                }
            } else {
                // A press that never moved isn't worth keeping.
                let moved = matches!(self.timeline.key(drag).map(|k| &k.body),
                    Some(Body::Drag { samples, .. }) if samples.len() > 1);
                if moved {
                    self.timeline.end_drag(drag);
                } else {
                    self.timeline.remove(drag);
                }
                self.holding = None;
            }
        }
        if let Some((id, on)) = pin {
            self.timeline.pin(id, on);
        }
        if let Some((a, b)) = cut {
            self.timeline.cut(a, b);
        }

        // Painting: one keyframe per stroke, grown while the button is held.
        if response.drag_started_by(egui::PointerButton::Primary)
            && !self.selecting
            && self.holding.is_none()
            && let Some(p) = response.interact_pointer_pos()
        {
            self.selected = None;
            self.marks.fresh = false;
            let id = self
                .timeline
                .begin_stroke(self.brush, self.radius, to_world(p));
            self.painting = Some((id, p.to_vec2()));
        }
        if let Some((id, last)) = self.painting {
            if response.dragged_by(egui::PointerButton::Primary) {
                if let Some(p) = response.interact_pointer_pos()
                    && (self.playing || (p.to_vec2() - last).length() > 0.75)
                {
                    self.timeline.extend_stroke(id, to_world(p));
                    self.painting = Some((id, p.to_vec2()));
                }
            } else {
                self.timeline.end_stroke(id);
                self.painting = None;
            }
        }

        let painter = ui.painter_at(sheet);
        painter.rect(
            sheet,
            CornerRadius::same(10),
            SHEET,
            Stroke::new(1.0, RULE_LINE),
            egui::StrokeKind::Inside,
        );

        let state = self.timeline.state();
        // With a keyframe picked, what it made stands out: a stroke's own
        // particles, or everything a rule note's switch converted.
        let focus = self
            .selected
            .and_then(|id| self.timeline.key(id))
            .map(|k| match k.body {
                Body::Rule { ref rule, .. } => {
                    MadeBy::Rule(self.timeline.rules().index(rule).unwrap_or(usize::MAX))
                }
                _ => MadeBy::Key(k.id),
            });
        let mut hard = Mesh::with_texture(self.hard.id());
        let mut soft = Mesh::with_texture(self.soft.id());
        let mut glow = Mesh::with_texture(self.soft.id());
        for layer in 0..6 {
            for p in &state.particles {
                if draw_layer(p) != layer {
                    continue;
                }
                let (color, size, is_soft) = look(p);
                let color = match focus {
                    Some(made_by) if p.made_by != made_by => color.gamma_multiply(0.12),
                    _ => color,
                };
                let rect = Rect::from_center_size(to_screen(p.pos), Vec2::splat(size * 2.0 * scale));
                let uv = Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0));
                let mesh = match (is_soft, p.material) {
                    (_, Material::Flame) => &mut glow,
                    (true, _) => &mut soft,
                    (false, _) => &mut hard,
                };
                mesh.add_rect_with_uv(rect, uv, color);
            }
        }
        painter.add(Shape::mesh(Arc::new(soft)));
        painter.add(Shape::mesh(Arc::new(hard)));
        painter.add(Shape::mesh(Arc::new(glow)));
        if self.view.turned() {
            swarm::draw_paper(&painter, &cam);
        }
        swarm::draw(&painter, &state.swarm, &cam, focus);
        // Hovering a mimic or a link says what it is.
        if let Some(p) = pointer.filter(|_| self.painting.is_none() && self.holding.is_none()) {
            let text = match swarm::mimic_at(&state.swarm, &cam, p) {
                Some(id) => Some(swarm::describe_mimic(&state.swarm, id)),
                None => swarm::link_at(&state.swarm, &cam, p).map(|l| swarm::describe_link(&state.swarm, l)),
            };
            if let Some(text) = text {
                swarm::tooltip(&painter, p, &text);
            }
        }
        let proposals = state.swarm.proposals();
        let ruling = swarm::proposals_ui(ui, sheet, &proposals, &self.note_texts);

        if let Some(p) = pointer.filter(|_| !self.selecting) {
            let r = match self.brush {
                Brush::Smudge => self.radius * 2.5,
                Brush::Tree => self.radius * 2.0,
                _ => self.radius,
            } * scale;
            painter.circle_stroke(p, r.max(2.0), Stroke::new(1.0, FAINT));
        }

        // An empty note that's switched on is worth saying out loud.
        let inert: Vec<_> = self
            .timeline
            .rules()
            .notes
            .iter()
            .enumerate()
            .filter(|(i, r)| r.inert() && state.rules_on[*i])
            .map(|(_, r)| format!("“{}” is on but does nothing: nothing in it says what to do.", r.title))
            .collect();
        for (k, line) in inert.iter().enumerate() {
            painter.text(
                sheet.left_bottom() + vec2(16.0, -16.0 - k as f32 * 22.0),
                Align2::LEFT_BOTTOM,
                line,
                FontId::proportional(16.0),
                DOT,
            );
        }
        if state.particles.is_empty() && self.timeline.keys().next().is_none() {
            painter.text(
                sheet.center(),
                Align2::CENTER_CENTER,
                "Paint something.",
                FontId::proportional(26.0),
                FAINT,
            );
        }
        if let Some((a, b, keep)) = ruling {
            self.timeline.rule_on_proposal(&a, &b, keep);
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, _ctx: &egui::Context, raw: &mut egui::RawInput) {
        // Before marks, and before any terminal drains the frame's events:
        // a shell chord never reaches the PTY, as a key or as text.
        let chords = shell_input::filter_shell_chords(&mut raw.events);
        self.chords.open_palette |= chords.open_palette;
        self.chords.exit_view |= chords.exit_view;
        self.chords.toggle_explorer |= chords.toggle_explorer;
        // An open palette, or one opening this frame, takes Esc first.
        self.marks.palette_open = self.palette.open || self.chords.open_palette;
        let (tool, radius) = (self.tool(), self.radius);
        self.marks.intercept(raw, tool, radius);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        // A black line around the whole window, following it as it resizes.
        space::board::paint_frame(ui.ctx());
        // Rule files edited anywhere (here, or in another editor) take
        // effect within half a second.
        let now = ui.input(|i| i.time);
        if now - self.last_poll > 0.5 {
            self.last_poll = now;
            self.reload_rules();
        }
        self.reread_by_meaning();
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(500));
        self.ide.begin_frame(ui.ctx());
        self.take_synced();
        self.marks.begin_frame();
        let selected = self.ide.term_selection();
        self.highlights
            .begin_frame(ui.ctx(), selected.as_ref(), self.ide.terminal_active());
        self.apply_chords();
        self.keyboard(ui);
        // The open palette has the keyboard: the views under it draw without
        // it, and it gets it back once they're drawn.
        let withheld = self
            .palette
            .open
            .then(|| ui.input_mut(|i| shell_input::withhold_keyboard(&mut i.events)));

        let top = egui::Panel::top("top").show(ui, |ui| self.top_bar(ui));
        self.marks.keep_clear(top.response.rect);
        // The research chip shows the worker's last status and counters.
        self.space.set_research(self.research.ui());
        if self.destination.is_hosted() {
            egui::CentralPanel::default().show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(8.0);
                    if quiet_link(ui, "back to the canvas", false).clicked() {
                        self.destination = shell::Destination::Graph;
                    }
                    if let shell::Destination::File(path) = self.destination.clone() {
                        self.file_header(ui, &path);
                    }
                });
                self.hosted_view(ui);
            });
        } else {
            // Settled count first: a switch's result is published before it
            // counts, so the view read after it is never older.
            let settled = self.vault_host.settled();
            let view = self.vault_host.view();
            self.explorer.settle_open(settled, &view);
            // The board is the whole window: the explorer shows only while
            // no vault is open, to choose one.
            let explorer = if view.snapshot.is_none() { shell::explorer(ui, &mut self.explorer, &view) } else { None };
            if let Some(action) = explorer {
                match action {
                    shell::ExplorerAction::OpenVault(path) => match self.vault_host.select_root(path) {
                        Ok(ticket) => {
                            self.explorer.pending_open = Some(ticket);
                            self.explorer.command_error = None;
                        }
                        Err(vault_host::SelectError::Busy) => {
                            self.explorer.command_error = Some(
                                "Vault switch is busy. Try opening the folder again in a moment."
                                    .into(),
                            );
                        }
                        // The host's own status says the worker stopped.
                        Err(vault_host::SelectError::Stopped) => {
                            self.explorer.command_error = Some(
                                "The vault worker stopped. Restart Tapestry to open another folder."
                                    .into(),
                            );
                        }
                    },
                    shell::ExplorerAction::Navigate(target) => {
                        self.space.navigate(&view, target);
                    }
                }
            }
            if let Some(snapshot) = &view.snapshot
                && let Some(goto) = self.goto.take()
            {
                let folder = tapestry_vault::index::key(&goto);
                let kind = if snapshot
                    .index
                    .folders
                    .keys()
                    .any(|rel| tapestry_vault::index::key(rel) == folder)
                {
                    shell::NavigationKind::Folder
                } else {
                    shell::NavigationKind::Note
                };
                let target = shell::NavigationTarget::new(kind, &goto);
                if !self.space.navigate_now(&view, target) {
                    eprintln!("TAPESTRY_GOTO: no folder or note {goto:?} in this vault");
                }
            }
            // Marks don't follow pan and zoom, so they never start over the canvas.
            let out = self.space.show(ui, &view);
            // A clicked card selects its explorer row; the camera stays put.
            if let Some(rel) = out.select_in_explorer {
                self.explorer.selected = Some(rel);
            }
            // Open link: an http(s) URL only (the space checked the scheme).
            if let Some(url) = out.open_url {
                ui.ctx().open_url(egui::OpenUrl::new_tab(url));
            }
            self.marks.keep_clear(out.canvas);
        }
        // The chip's popover asked to pause or set the daily cap; the worker
        // saves it to state.json and answers with its status and counters.
        for intent in self.space.take_research_intents() {
            match intent {
                space::chip::ResearchIntent::Pause(paused) => self.research.pause(paused),
                space::chip::ResearchIntent::SetCap(cap) => self.research.set_cap(cap),
                // Show is the space's own fly.
                space::chip::ResearchIntent::ShowLatest => {}
            }
        }
        // On every destination: research batches, statuses and saved
        // bodies move without waiting, then the one pump of the frame (the
        // space only queues writes; the worker's Store makes them).
        let view = self.vault_host.view();
        self.research.sync(&view);
        for batch in self.research.poll() {
            self.space.queue_research(&view, batch, now);
        }
        for (rel, body) in self.space.take_saved() {
            self.research.edited(rel, body);
        }
        self.space.pump(&self.vault_host);
        let explorer_shows = !self.destination.is_hosted();
        self.take_ide_handoffs();

        if let Some(events) = withheld {
            ui.input_mut(|i| i.events.extend(events));
        }
        let editor_tabs: Vec<_> = self.ide.buffers.keys().cloned().collect();
        let mut entries = shell::palette_entries(&self.vault_host.view(), &editor_tabs);
        // Research commands follow the worker's state and the selected source card.
        let paused = self.research.status() == Some(&tapestry_research::ResearchStatus::Paused);
        let selected = self.space.selected_source().map(|(_, look, openable)| (look, openable));
        entries.extend(shell::research_palette_entries(self.research.running(), paused, selected));
        if let Some(action) = shell::palette(ui.ctx(), &mut self.palette, &entries) {
            self.palette_action(action);
        }
        // Clicks on the palette or the floating explorer never start a mark.
        let overlays = shell::overlay_rects(
            ui.ctx(),
            &self.palette,
            explorer_shows.then_some(&self.explorer),
        );
        for rect in overlays {
            self.marks.keep_clear(rect);
        }

        // Over everything: the "+" over a selection. What it keeps is a note.
        let selected = self.ide.term_selection();
        let source = self.ide.editing.clone();
        if let Some(h) = self.highlights.show(ui.ctx(), selected, source) {
            self.notebook.add(&h.to_note());
        }
        self.marks.keep_clear(self.highlights.plus_rect());

        // In front of that: what the green brush picked and the notes it
        // leads to, then every mark over its pane.
        self.marks.read_selection(ui.ctx());
        for note in self.tabnote.show(ui.ctx(), &mut self.marks) {
            self.notebook.add(&note);
        }
        let (tool, radius) = (self.tool(), self.radius);
        self.marks
            .show(ui.ctx(), self.hard.id(), self.soft.id(), tool, radius);

        self.run_clock(ui);
        self.take_shot(ui);

        if let Some(inner) = ui.input(|i| i.viewport().inner_rect) {
            let at = ui.input(|i| i.viewport().outer_rect).map(|r| r.min);
            self.window = (inner.size(), at);
        }
        if now - self.layout_at > LAYOUT_EVERY {
            self.layout_at = now;
            self.save_layout();
        }
    }

    fn on_exit(&mut self) {
        wacom::quit();
        self.save_layout();
    }
}

impl App {
    fn palette_action(&mut self, action: shell::PaletteAction) {
        let mut next = shell::route_palette_action(&self.destination, &action);
        match action {
            shell::PaletteAction::OpenEditor(path) => {
                // Palette editor results are open buffers: select that
                // buffer by its own path, and load it only if it's gone.
                if !self.ide.buffers.contains_key(&path) {
                    self.ide.show(path.clone());
                }
                next = shell::resolve_editor(&self.destination, &path, |p| {
                    self.ide.buffers.contains_key(p)
                });
            }
            shell::PaletteAction::Navigate(target) => {
                self.space.navigate(&self.vault_host.view(), target);
            }
            shell::PaletteAction::OpenVault => {
                self.explorer.reopen();
                self.explorer.focus_path = true;
            }
            shell::PaletteAction::OpenExplorer => self.explorer.reopen(),
            shell::PaletteAction::NewNote => self.space.new_note(&self.vault_host.view()),
            shell::PaletteAction::NewDrawing => self.space.new_drawing(&self.vault_host.view()),

            shell::PaletteAction::ToggleResearch { pause } => self.research.pause(pause),
            shell::PaletteAction::ResearchSettings => self.space.open_research_popover(),
            shell::PaletteAction::KeepSource
            | shell::PaletteAction::DismissSource
            | shell::PaletteAction::OpenSourceLink => {
                let source = match action {
                    shell::PaletteAction::KeepSource => space::interact::SourceAction::Keep,
                    shell::PaletteAction::DismissSource => space::interact::SourceAction::Dismiss,
                    _ => space::interact::SourceAction::OpenLink,
                };
                if let Some((rel, _, _)) = self.space.selected_source() {
                    self.space.source_action(&self.vault_host.view(), &rel, source);
                }
            }
            shell::PaletteAction::OpenSimulation
            | shell::PaletteAction::OpenRules
            | shell::PaletteAction::OpenFiles
            | shell::PaletteAction::OpenTerminals
            | shell::PaletteAction::OpenNotes
            | shell::PaletteAction::OpenWorld
            | shell::PaletteAction::OpenRegions => {}
        }
        self.destination = next;
    }

    /// What the Ide asked of the window while it drew: a file wanting its
    /// own editor, or a terminal bringing its files forward. Buffers and
    /// terminal sessions stay with the Ide whichever view shows.
    fn take_ide_handoffs(&mut self) {
        let requests = std::mem::take(&mut self.ide.open_requests);
        let reveal = std::mem::take(&mut self.ide.reveal_files);
        if requests.is_empty() && !reveal {
            return;
        }
        let buffers = &self.ide.buffers;
        self.destination = shell::apply_ide_handoffs(&self.destination, &requests, reveal, |p| {
            buffers.contains_key(p)
        });
    }

    /// An editor's name, marked while it has unsaved changes, and a way to
    /// close it once they're saved. A closed editor leaves for the graph.
    fn file_header(&mut self, ui: &mut egui::Ui, path: &std::path::Path) {
        ui.add_space(24.0);
        ui.label(RichText::new(self.ide.tab_title(path)).size(15.0).color(MUTED));
        let dirty = self.ide.buffers.get(path).is_some_and(|b| b.dirty());
        if !dirty {
            ui.add_space(12.0);
            if quiet_link(ui, "close", false).clicked() {
                self.ide.close(path);
                self.destination = shell::Destination::Graph;
            }
        }
    }

    /// The hosted destination's existing panes, full-window. Simulation puts
    /// the brushes on the left and the timeline along the bottom of its
    /// canvas; every other destination is a single pane.
    fn hosted_view(&mut self, ui: &mut egui::Ui) {
        for (region, mut tab) in self.destination.regions() {
            let id = egui::Id::new(("hosted-pane", format!("{tab:?}")));
            match region {
                shell::Region::Left => {
                    egui::Panel::left(id)
                        .frame(egui::Frame::NONE.fill(PAPER))
                        .resizable(true)
                        .default_size(170.0)
                        .show(ui, |ui| self.hosted_pane(ui, &mut tab));
                }
                shell::Region::Bottom => {
                    egui::Panel::bottom(id)
                        .frame(egui::Frame::NONE.fill(PAPER))
                        .resizable(false)
                        .show(ui, |ui| self.hosted_pane(ui, &mut tab));
                }
                shell::Region::Center => self.hosted_pane(ui, &mut tab),
            }
        }
    }

    /// One pane, scrolling where it always has.
    fn hosted_pane(&mut self, ui: &mut egui::Ui, tab: &mut Tab) {
        if matches!(tab, Tab::Notes | Tab::Rules | Tab::Brushes | Tab::Terminals) {
            egui::ScrollArea::vertical()
                .id_salt(("hosted-scroll", format!("{tab:?}")))
                .auto_shrink(false)
                .show(ui, |ui| self.tab_ui(ui, tab));
        } else {
            self.tab_ui(ui, tab);
        }
    }

    fn tab_ui(&mut self, ui: &mut egui::Ui, tab: &mut Tab) {
        // Marks drawn here belong to this pane.
        let label = match &*tab {
            Tab::File(p) => p.display().to_string(),
            t => format!("{t:?}").to_lowercase(),
        };
        self.marks.pane(format!("{tab:?}"), ui.max_rect(), label);
        if *tab == Tab::Brushes {
            self.marks.keep_clear(ui.max_rect());
        }
        match tab {
            Tab::Canvas => self.canvas(ui),
            Tab::Brushes => self.palette(ui),
            Tab::Rules => {
                ui.add_space(4.0);
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(12, 0))
                    .show(ui, |ui| self.notes(ui));
            }
            Tab::Timeline => self.timeline_bar(ui),
            Tab::Files => self.ide.files_ui(ui),
            Tab::Terminals => {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(12, 0))
                    .show(ui, |ui| self.ide.terminals_ui(ui));
            }
            Tab::Notes => {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(12, 0))
                    .show(ui, |ui| self.notebook.ui(ui));
            }
            Tab::World => self.world_pane.ui(ui),
            Tab::Regions => {
                let vault = self.vault_host.view().snapshot.map(|s| s.root);
                self.regions.ui(ui, vault.as_deref());
                if let Some(diorama) = self.regions.take_diorama() {
                    self.world_pane.show_diorama(diorama);
                    self.destination = shell::Destination::World;
                }
            }
            Tab::File(path) => {
                let path = path.clone();
                self.ide.editor_ui(ui, &path);
            }
        }
    }

    fn take_shot(&mut self, ui: &egui::Ui) {
        let Some(shot) = &mut self.shot else {
            return;
        };
        if shot.take_due(self.started.elapsed()) {
            self.playing = false;
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        }
        let path = &shot.path;
        let image = ui.input(|i| {
            i.raw.events.iter().find_map(|e| match e {
                egui::Event::Screenshot { image, .. } => Some(image.clone()),
                _ => None,
            })
        });
        if let Some(image) = image {
            let [w, h] = image.size;
            let bytes: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
            let file = std::io::BufWriter::new(std::fs::File::create(&*path).unwrap());
            let mut png = png::Encoder::new(file, w as u32, h as u32);
            png.set_color(png::ColorType::Rgba);
            png.set_source_srgb(png::SrgbRenderingIntent::Perceptual);
            png.write_header().unwrap().write_image_data(&bytes).unwrap();
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        ui.ctx().request_repaint();
    }
}

/// Paint order, back to front.
fn draw_layer(p: &Particle) -> u8 {
    match p.material {
        Material::Water => 0,
        Material::Tree if p.trunk => 1,
        Material::Tree => 2,
        Material::Ink => 3,
        Material::Ash => 4,
        Material::Fire | Material::Flame => 5,
    }
}

/// Colour, drawn radius, and whether to use the soft dot.
fn look(p: &Particle) -> (Color32, f32, bool) {
    let shade = p.shade();
    match p.material {
        Material::Ink if p.wet > 0.05 => (rgba(40, 52, 78, 170), p.radius * 1.1, true),
        Material::Ink => (rgba(22, 25, 27, 235), p.radius, false),
        Material::Water => (rgba(74, 127, 193, 150), 12.0, true),
        Material::Tree if p.trunk => (rgba(107, 74, 47, 255), p.radius, false),
        Material::Tree => {
            let green = mix([79, 122, 58], [52, 92, 45], shade);
            let c = mix(green, [168, 112, 40], (p.heat).clamp(0.0, 1.0));
            (rgba(c[0], c[1], c[2], 240), p.radius * 1.15, false)
        }
        Material::Fire => {
            let flicker = 0.85 + 0.15 * ((p.age as f32 * 0.7 + shade * 9.0).sin());
            (rgba(232, 73, 42, 235), p.radius * 1.2 * flicker, false)
        }
        Material::Flame => {
            let a = p.age as f32 / TICKS_PER_SECOND as f32;
            let (c, alpha) = if a < 0.25 {
                (mix([255, 214, 110], [244, 140, 38], a / 0.25), 230.0)
            } else if a < 0.55 {
                (mix([244, 140, 38], [200, 64, 30], (a - 0.25) / 0.3), 190.0)
            } else {
                (mix([200, 64, 30], [130, 126, 120], ((a - 0.55) / 0.4).min(1.0)), 110.0)
            };
            (rgba(c[0], c[1], c[2], alpha as u8), p.radius * (1.25 + a * 1.4), true)
        }
        Material::Ash => {
            let c = mix([96, 94, 90], [140, 137, 131], shade);
            (rgba(c[0], c[1], c[2], 230), p.radius, false)
        }
    }
}

fn swatch(brush: Brush) -> Color32 {
    match brush {
        Brush::Ink => INK,
        Brush::Water => Color32::from_rgb(74, 127, 193),
        Brush::Tree => Color32::from_rgb(79, 122, 58),
        Brush::Fire => DOT,
        Brush::Smudge => Color32::from_rgb(190, 186, 178),
        Brush::Mimic => Color32::from_rgb(122, 76, 196),
    }
}

fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color32 {
    Color32::from_rgba_unmultiplied(r, g, b, a)
}

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    std::array::from_fn(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t) as u8)
}

/// Plain italic text that darkens under the pointer, like the AJAX page's
/// links. `strong` keeps it dark.
fn quiet_link(ui: &mut egui::Ui, text: &str, strong: bool) -> egui::Response {
    let galley = ui.painter().layout_no_wrap(
        text.to_owned(),
        FontId::proportional(19.0),
        Color32::PLACEHOLDER,
    );
    let (rect, response) = ui.allocate_exact_size(galley.size() + vec2(4.0, 8.0), Sense::click());
    let color = if strong || response.hovered() {
        INK
    } else {
        FAINT
    };
    ui.painter()
        .galley(rect.min + vec2(2.0, 4.0), galley, color);
    if strong && !matches!(text, "play" | "pause") || response.hovered() {
        let y = rect.bottom() - 2.0;
        ui.painter().line_segment(
            [pos2(rect.left() + 2.0, y), pos2(rect.right() - 2.0, y)],
            Stroke::new(1.0, color),
        );
    }
    if response.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    response
}

fn title(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("title".into()))
}

/// A round dot, white with alpha falling off from `core` (0..1) outward.
fn dot_texture(ctx: &egui::Context, name: &str, core: f32) -> TextureHandle {
    let n = 64;
    let mut rgba = Vec::with_capacity(n * n * 4);
    for y in 0..n {
        for x in 0..n {
            let d = vec2(x as f32 + 0.5, y as f32 + 0.5) / n as f32 * 2.0 - vec2(1.0, 1.0);
            let r = d.length();
            let a = if r >= 1.0 {
                0.0
            } else if r <= core {
                1.0
            } else {
                let t = (r - core) / (1.0 - core);
                let s = 1.0 - t;
                s * s * (3.0 - 2.0 * s)
            };
            rgba.extend_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    let image = egui::ColorImage::from_rgba_unmultiplied([n, n], &rgba);
    ctx.load_texture(name, image, egui::TextureOptions::LINEAR)
}

/// IBM Plex Serif italic stands in for the AJAX page's Sabon italic. If it
/// isn't installed, egui's own font is used.
fn install_fonts(ctx: &egui::Context) {
    const DIR: &str = "/usr/share/fonts/truetype/ibm-plex";
    let mut fonts = egui::FontDefinitions::default();
    let body = std::fs::read(format!("{DIR}/IBMPlexSerif-Italic.ttf"));
    let head = std::fs::read(format!("{DIR}/IBMPlexSerif-SemiBoldItalic.ttf"));
    if let Ok(bytes) = body {
        fonts.font_data.insert(
            "serif".into(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "serif".into());
    }
    let mut title = fonts.families[&FontFamily::Proportional].clone();
    if let Ok(bytes) = head {
        fonts.font_data.insert(
            "serif-title".into(),
            Arc::new(egui::FontData::from_owned(bytes)),
        );
        title.insert(0, "serif-title".into());
    }
    fonts
        .families
        .insert(FontFamily::Name("title".into()), title);
    // The faces a page's text can be set in.
    space::tools::install_faces(&mut fonts);
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_destination() -> Vec<shell::Destination> {
        use shell::Destination as D;
        vec![
            D::Graph,
            D::Simulation,
            D::Rules,
            D::Files,
            D::Terminals,
            D::Notes,
            D::File("/vault/a.md".into()),
        ]
    }

    #[test]
    fn fresh_runs_never_write_the_saved_shell() {
        let default = shell::ShellState::default().to_json();
        // A fresh run's first save would otherwise find a change against the
        // empty baseline and write the default shell over the saved one.
        assert!(!shell_write_due(true, &default, ""));
        assert!(!shell_write_due(true, &default, "{\"older\":1}"));
        assert!(shell_write_due(false, &default, ""));
        assert!(!shell_write_due(false, &default, &default));
        assert!(!shell_write_due(false, "", "x"));
    }

    #[test]
    fn screenshot_routing_hidden_simulation_does_no_clock_work() {
        for destination in every_destination() {
            let step = clock_step(&destination, true, 0.01, 1.0 / 60.0);
            if destination == shell::Destination::Simulation {
                assert!(step.is_some());
            } else {
                assert_eq!(step, None, "{destination:?}");
            }
        }
    }

    #[test]
    fn screenshot_routing_visible_simulation_advances_its_clock() {
        let sim = shell::Destination::Simulation;
        let (mut clock, mut ticks) = (0.0, 0);
        for _ in 0..60 {
            let (c, t) = clock_step(&sim, true, clock, 1.0 / 60.0).unwrap();
            clock = c;
            ticks += t;
        }
        assert!(ticks > 0);
        // Paused or behind: the clock resets and the playhead holds.
        assert_eq!(clock_step(&sim, false, 0.3, 1.0 / 60.0), Some((0.0, 0)));
    }

    #[test]
    fn screenshot_routing_fires_by_wall_clock_from_every_view() {
        for destination in every_destination() {
            let mut shot = shell::ShotSchedule::parse("target/shell.png:0.5").unwrap();
            let (mut clock, mut tick, mut fired) = (0.0, 0, Vec::new());
            for frame in 1..=60u32 {
                let elapsed = std::time::Duration::from_secs_f64(f64::from(frame) / 60.0);
                if let Some((c, t)) = clock_step(&destination, true, clock, 1.0 / 60.0) {
                    clock = c;
                    tick += t;
                }
                if shot.take_due(elapsed) {
                    fired.push(frame);
                }
            }
            // Half a second in, once, whether or not the simulation moved.
            assert_eq!(fired, vec![30], "{destination:?}");
            if destination == shell::Destination::Simulation {
                assert!(tick > 0);
            } else {
                assert_eq!(tick, 0, "{destination:?}");
            }
        }
    }
}
