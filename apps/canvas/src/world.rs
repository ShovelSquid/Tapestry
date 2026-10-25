//! The world: paint strokes on planes in 3D and watch them grow.
//!
//! Every stroke is data-drawing's action list (a plane frame per stroke,
//! Q16.16 samples, a brush), so the drawing is the object's input and
//! everything else is regrown from it by `tapestry-grow` (GROW.md): strokes
//! fit into seeds, seeds grow into vectors, vectors into one surface. Ink
//! grows stems, lead lays anchors growth avoids, clay is mass it reaches
//! for, and rust ties two stems together. Strokes of one stem drawn on
//! different planes fuse into one 3D stem when "join views" is on.
//!
//! Growing starts under the pen and is shown as it happens: each level of a
//! seed extends from its parent on a shared clock, so the stroke being drawn
//! grows while it's drawn, and only what a stroke adds grows; what was
//! already whole stays.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke as Line, pos2, vec2};
use eframe::{egui_wgpu, wgpu};
use glam::{Mat4, Vec3, Vec4Swizzles};
use tapestry_grow::strokes::{Action, FitOptions, Sample, Simplify, demo_session, fit_strokes, preset_brushes};
use tapestry_grow::surface::{SurfaceOptions, mesh};
use tapestry_grow::views::fit_session;
use tapestry_grow::{Description, Vector, expand, stage_with};
use tapestry_render::{Camera, MeshInput, MeshRenderer};

use crate::diorama;
use crate::{FAINT, INK, MUTED};

const Q: f64 = 65536.0;
/// Lattice spacing of the grown surface, in world units.
const CELL: f64 = 0.05;
/// A new sample only once the pen has moved this far on its plane.
const SAMPLE_STEP: f64 = 0.02;
const WOOD: [f32; 4] = [0.36, 0.27, 0.18, 1.0];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Brush {
    Ink,
    Lead,
    Clay,
    Rust,
}

impl Brush {
    const ALL: [Brush; 4] = [Brush::Ink, Brush::Lead, Brush::Clay, Brush::Rust];

    /// Its data-drawing brush version (`preset_brushes`).
    fn version(self) -> u32 {
        match self {
            Brush::Ink => 1,
            Brush::Rust => 2,
            Brush::Clay => 3,
            Brush::Lead => 4,
        }
    }

    fn of_version(v: u32) -> Brush {
        match v {
            2 => Brush::Rust,
            3 => Brush::Clay,
            4 => Brush::Lead,
            _ => Brush::Ink,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Brush::Ink => "ink",
            Brush::Lead => "lead",
            Brush::Clay => "clay",
            Brush::Rust => "rust",
        }
    }

    fn does(self) -> &'static str {
        match self {
            Brush::Ink => "grows a stem",
            Brush::Lead => "an anchor growth avoids",
            Brush::Clay => "mass growth reaches for",
            Brush::Rust => "ties two stems together",
        }
    }

    fn color(self) -> Color32 {
        match self {
            Brush::Ink => INK,
            Brush::Lead => Color32::from_rgb(0x7a, 0x7d, 0x80),
            Brush::Clay => Color32::from_rgb(0xb8, 0x86, 0x4b),
            Brush::Rust => Color32::from_rgb(0xc4, 0x4a, 0x24),
        }
    }
}

/// The plane strokes land on: right and up span it, and it sits `depth`
/// along its normal (right × up).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plane {
    Front,
    Side,
    Top,
}

impl Plane {
    fn name(self) -> &'static str {
        match self {
            Plane::Front => "front",
            Plane::Side => "side",
            Plane::Top => "top",
        }
    }

    fn axes(self) -> (Vec3, Vec3) {
        match self {
            Plane::Front => (Vec3::X, Vec3::Y),
            Plane::Side => (Vec3::Z, Vec3::Y),
            Plane::Top => (Vec3::X, Vec3::Z),
        }
    }


    /// The camera turn that looks straight at it.
    fn facing(self) -> (f32, f32) {
        match self {
            Plane::Front => (0.0, 0.0),
            Plane::Side => (-std::f32::consts::FRAC_PI_2, 0.0),
            Plane::Top => (0.0, 1.45),
        }
    }
}

/// The sheet strokes land on: a plane through `center`, spanned by `right`
/// and `up`, facing along right × up. Any orientation: a preset, or turned
/// to face the camera (R).
#[derive(Clone, Copy, Debug)]
struct Sheet {
    center: Vec3,
    right: Vec3,
    up: Vec3,
    /// The preset it matches, if it still does.
    named: Option<Plane>,
}

impl Sheet {
    fn preset(p: Plane, center: Vec3) -> Sheet {
        let (right, up) = p.axes();
        Sheet { center, right, up, named: Some(p) }
    }

    /// Turned to face the camera, through the same centre.
    fn facing(camera: &Camera, center: Vec3) -> Sheet {
        let forward = (camera.target - camera.eye).normalize();
        let right = forward.cross(Vec3::Y).try_normalize().unwrap_or(Vec3::X);
        let up = right.cross(forward);
        Sheet { center, right, up, named: None }
    }

    fn normal(&self) -> Vec3 {
        self.right.cross(self.up)
    }

    fn frame(&self) -> (Vec3, Vec3, Vec3) {
        (self.center, self.right, self.up)
    }

    fn name(&self) -> &'static str {
        self.named.map_or("turned", Plane::name)
    }
}

struct Orbit {
    target: Vec3,
    yaw: f32,
    pitch: f32,
    distance: f32,
}

impl Orbit {
    fn camera(&self) -> Camera {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let eye = self.target + Vec3::new(cp * sy, sp, cp * cy) * self.distance;
        Camera { eye, target: self.target, fov_y: 40f32.to_radians() }
    }
}

/// An image and its regions, sent from the regions pane.
pub struct DioramaSource {
    pub image: PathBuf,
    pub shapes: Vec<diorama::Shape>,
}

struct Diorama {
    source: DioramaSource,
    size: [f32; 2],
    pieces: Vec<diorama::Piece>,
    opts: diorama::Options,
}

/// A point on a drawn stroke, under the pointer.
#[derive(Clone, Copy, Debug)]
struct Hover {
    stroke: u32,
    point: Vec3,
}

/// How near the pointer must be to a stroke on screen to pick it, in points.
const PICK: f32 = 14.0;

/// A stroke being drawn.
struct Live {
    brush: Brush,
    plane: [i64; 9],
    origin: Vec3,
    right: Vec3,
    up: Vec3,
    samples: Vec<Sample>,
    started: Instant,
}

impl Live {
    /// The stroke as data-drawing actions, ended where the pen is now.
    fn actions(&self, id: u32) -> [Action; 3] {
        [
            Action::StrokeBegin { stroke_id: id, brush_version_id: self.brush.version(), start_tick: 0, pressure_source: 0, plane: self.plane },
            Action::StrokeSamples { stroke_id: id, samples: self.samples.clone() },
            Action::StrokeEnd { stroke_id: id, end_tick: self.samples.last().map_or(0, |s| s.tick) },
        ]
    }
}

/// When each (seed, level) first appeared.
type Births = HashMap<(String, u32), Instant>;

/// What a growth job sends: a frame, or why it can't grow the drawing.
type Frame = Result<Grown, String>;

/// One frame of a growth job: the surface as it stands, and on the last
/// frame, which seeds and level are now whole.
struct Grown {
    generation: u64,
    /// The last frame: everything is fully grown.
    done: bool,
    /// The level growing in this frame.
    growing_level: u32,
    positions: Vec<f32>,
    normals: Vec<f32>,
    indices: Vec<u32>,
    seeds: usize,
    vectors: usize,
    stems: usize,
    millis: u128,
}

pub struct World {
    /// The drawing: brush definitions, then strokes.
    actions: Vec<Action>,
    brush: Brush,
    sheet: Sheet,
    level: u32,
    join_views: bool,
    show_strokes: bool,
    orbit: Orbit,
    live: Option<Live>,
    /// The drawn point under the pointer, if it's near a stroke on screen.
    hover: Option<Hover>,
    /// Where the camera is turning to look, eased there over a few frames.
    aim: Option<Vec3>,
    gpu: Option<egui_wgpu::RenderState>,
    renderer: Option<MeshRenderer>,
    /// The grown surface last received: positions, normals, indices.
    surface: (Vec<f32>, Vec<f32>, Vec<u32>),
    /// An image's regions stood up in the world.
    diorama: Option<Diorama>,
    texture: Option<egui::TextureId>,
    jobs: (mpsc::Sender<Frame>, mpsc::Receiver<Frame>),
    generation: u64,
    /// The newest job's generation, so overtaken jobs stop meshing.
    latest: Arc<AtomicU64>,
    growing: Option<u32>,
    /// When each seed's level first appeared, shared with every job: growth
    /// runs on this clock, so a newer job carries on where an older one was
    /// rather than starting over.
    births: Arc<Mutex<Births>>,
    /// When the live stroke last started a job.
    live_grown: Option<Instant>,
    /// The newest job hasn't sent a frame yet. A fit can't be stopped
    /// midway, so the pen waits for one before starting another.
    waiting: bool,
    status: String,
    /// Where the drawing is kept between runs; `None` on a fresh or
    /// screenshot run, which must never write over the user's.
    save_to: Option<PathBuf>,
}

impl World {
    pub fn new(gpu: Option<egui_wgpu::RenderState>, fresh: bool) -> Self {
        let save_to = (!fresh).then(|| crate::ide::state_dir().map(|d| d.join("world").join("drawing.json"))).flatten();
        let saved: Option<Vec<Action>> = save_to
            .as_ref()
            .and_then(|p| std::fs::read_to_string(p).ok())
            .and_then(|t| serde_json::from_str(&t).ok());
        let renderer = gpu.as_ref().map(|g| MeshRenderer::new(&g.device, &g.queue));
        let mut world = World {
            actions: saved.unwrap_or_else(preset_brushes),
            brush: Brush::Ink,
            sheet: Sheet::preset(Plane::Front, Vec3::new(0.0, 2.0, 0.0)),
            level: 4,
            join_views: true,
            show_strokes: true,
            orbit: Orbit { target: Vec3::new(0.0, 2.0, 0.0), yaw: 0.6, pitch: 0.35, distance: 11.0 },
            live: None,
            hover: None,
            aim: None,
            gpu,
            renderer,
            surface: Default::default(),
            diorama: None,
            texture: None,
            jobs: mpsc::channel(),
            generation: 0,
            latest: Arc::new(AtomicU64::new(0)),
            growing: None,
            births: Arc::default(),
            live_grown: None,
            waiting: false,
            status: String::new(),
            save_to,
        };
        // `TAPESTRY_WORLD=<demo>` opens with spike 018's sapling or lantern.
        if let Some(demo) = std::env::var("TAPESTRY_WORLD").ok().and_then(|n| demo_session(&n)) {
            world.actions = demo;
        }
        // `TAPESTRY_VIEW=yaw,pitch` turns the world too, for screenshots.
        if let Some((y, p)) = std::env::var("TAPESTRY_VIEW").ok().and_then(|v| {
            let (y, p) = v.split_once(',')?;
            Some((y.trim().parse().ok()?, p.trim().parse().ok()?))
        }) {
            world.orbit.yaw = y;
            world.orbit.pitch = p;
        }
        world
    }

    fn strokes(&self) -> usize {
        self.actions.iter().filter(|a| matches!(a, Action::StrokeEnd { .. })).count()
    }

    fn next_stroke_id(&self) -> u32 {
        self.actions
            .iter()
            .filter_map(|a| match a {
                Action::StrokeBegin { stroke_id, .. } => Some(*stroke_id),
                _ => None,
            })
            .max()
            .unwrap_or(0)
            + 1
    }

    fn save(&self) {
        let Some(path) = &self.save_to else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        if let Ok(text) = serde_json::to_string(&self.actions) {
            let tmp = path.with_extension("json.tmp");
            if std::fs::write(&tmp, text).is_ok() {
                let _ = std::fs::rename(tmp, path);
            }
        }
    }

    /// The drawing changed: keep it and regrow.
    fn changed(&mut self, ctx: &egui::Context) {
        self.save();
        self.regrow(ctx);
    }

    fn regrow(&mut self, ctx: &egui::Context) {
        self.grow_from(self.actions.clone(), ctx);
    }

    /// Starts growing `actions`: the drawing, or the drawing plus the stroke
    /// still under the pen.
    fn grow_from(&mut self, actions: Vec<Action>, ctx: &egui::Context) {
        self.generation += 1;
        self.latest.store(self.generation, Ordering::SeqCst);
        self.growing = Some(0);
        self.waiting = true;
        let job = Job {
            generation: self.generation,
            actions,
            level: self.level,
            join_views: self.join_views,
            births: self.births.clone(),
            latest: self.latest.clone(),
        };
        let tx = self.jobs.0.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            job.run(|frame| {
                let _ = tx.send(frame);
                ctx.request_repaint();
            })
        });
    }

    /// Everything grows again from nothing: a new drawing replaced the old.
    fn replant(&mut self) {
        if let Ok(mut b) = self.births.lock() {
            b.clear();
        }
    }

    /// Takes in growth frames, keeping the newest; frames from a job that a
    /// newer drawing overtook are dropped.
    fn poll(&mut self) {
        let mut newest = None;
        while let Ok(result) = self.jobs.1.try_recv() {
            match result {
                Ok(g) if g.generation == self.generation => newest = Some(g),
                Ok(_) => {}
                Err(e) => {
                    self.growing = None;
                    self.waiting = false;
                    self.status = format!("can't grow this: {e}");
                }
            }
        }
        let Some(g) = newest else { return };
        self.waiting = false;
        match g.done {
            false => self.growing = Some(g.growing_level),
            true => {
                self.growing = None;
                self.status = if g.indices.is_empty() {
                    String::new()
                } else {
                    let stems = if g.stems > 0 { format!(" · {} joined stems", g.stems) } else { String::new() };
                    format!(
                        "{} seeds · {} vectors · {}k triangles{stems} · grew in {:.1} s",
                        g.seeds,
                        g.vectors,
                        g.indices.len() / 3 / 1000,
                        g.millis as f64 / 1000.0
                    )
                };
            }
        }
        self.surface = (g.positions, g.normals, g.indices);
        self.upload();
    }

    /// Sends the grown surface and the diorama's pieces to the renderer.
    fn upload(&mut self) {
        let (Some(gpu), Some(r)) = (&self.gpu, &mut self.renderer) else { return };
        let (positions, normals, indices) = &self.surface;
        let mut meshes = vec![MeshInput { positions, normals, indices, color: WOOD, uvs: None }];
        if let Some(d) = &self.diorama {
            for p in &d.pieces {
                meshes.push(MeshInput { positions: &p.positions, normals: &p.normals, indices: &p.indices, color: WOOD, uvs: Some(&p.uvs) });
            }
        }
        r.set_meshes(&gpu.device, &gpu.queue, &meshes);
    }

    /// Stands an image's regions up as a diorama in front of the camera.
    pub fn show_diorama(&mut self, source: DioramaSource) {
        let picture = match image::open(&source.image) {
            Ok(i) => i.to_rgba8(),
            Err(e) => {
                self.status = format!("can't read {}: {e}", source.image.display());
                return;
            }
        };
        let size = [picture.width() as f32, picture.height() as f32];
        if let (Some(gpu), Some(r)) = (&self.gpu, &mut self.renderer) {
            r.set_picture(&gpu.device, &gpu.queue, picture.as_raw(), picture.width(), picture.height());
        }
        let opts = self.diorama.as_ref().map_or_else(diorama::Options::default, |d| d.opts);
        let pieces = diorama::build(size, &source.shapes, opts);
        let back = pieces.iter().map(|p| p.layer).fold(0.0f32, f32::max) * opts.spacing;
        self.orbit.target = Vec3::new(0.0, opts.center_y, back * 0.5);
        self.orbit.yaw = 0.55;
        self.orbit.pitch = 0.12;
        self.orbit.distance = opts.width * 1.5;
        self.sheet.center = Vec3::new(0.0, opts.center_y, back + 0.5);
        self.diorama = Some(Diorama { source, size, pieces, opts });
        self.upload();
    }

    /// Rebuilds the diorama after its options change.
    fn rebuild_diorama(&mut self) {
        if let Some(d) = &mut self.diorama {
            d.pieces = diorama::build(d.size, &d.source.shapes, d.opts);
        }
        self.upload();
    }

    pub fn ui(&mut self, ui: &mut egui::Ui) {
        if self.generation == 0 {
            self.regrow(ui.ctx());
        }
        self.poll();
        ui.add_space(6.0);
        self.toolbar(ui);
        ui.add_space(4.0);
        let (rect, response) = ui.allocate_exact_size(ui.available_size(), Sense::click_and_drag());
        let pointer = response.hover_pos().filter(|_| self.live.is_none() && !response.dragged());
        self.hover = pointer.and_then(|p| self.pick_stroke(p, rect));
        self.keys(ui, &response, rect);
        self.navigate(ui, &response, rect);
        self.ease_aim(ui.ctx());
        let view_proj = self.orbit.camera().view_proj(rect.aspect_ratio().max(1e-3));
        self.draw_input(ui, &response, rect);

        self.render(ui, rect);
        let painter = ui.painter_at(rect);
        if self.show_strokes {
            self.stroke_lines(&painter, rect, view_proj);
        }
        self.cursors(&painter, rect, view_proj, pointer);
        self.diorama_labels(&painter, rect, view_proj);
        let hint = if self.strokes() == 0 && self.live.is_none() {
            "Draw on the grid. Right-drag to turn, scroll to zoom. 1-4 brushes, F/S/T planes, R turns the plane to face you, [ ] move it, C centres it under the pointer."
        } else if self.hover.is_some() {
            "C: centre the plane on this stroke"
        } else if let Some(level) = self.growing {
            &format!("growing · level {level}")
        } else {
            &self.status
        };
        painter.text(rect.left_bottom() + vec2(12.0, -10.0), egui::Align2::LEFT_BOTTOM, hint, egui::FontId::proportional(13.0), MUTED);
    }

    fn toolbar(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            for b in Brush::ALL {
                let text = egui::RichText::new(b.name()).color(b.color());
                if ui.selectable_label(self.brush == b, text).on_hover_text(b.does()).clicked() {
                    self.brush = b;
                }
            }
            ui.separator();
            for p in [Plane::Front, Plane::Side, Plane::Top] {
                if ui.selectable_label(self.sheet.named == Some(p), p.name()).on_hover_text("draw on this plane, and face it").clicked() {
                    self.set_plane(p);
                }
            }
            if ui.selectable_label(self.sheet.named.is_none(), "R face me").on_hover_text("turn the plane to face the camera, around the same centre").clicked() {
                self.face_camera();
            }
            ui.label(egui::RichText::new(format!("{} at {:+.2}", self.sheet.name(), self.sheet.center.dot(self.sheet.normal()))).color(FAINT));
            ui.separator();
            let level = ui.add(egui::Slider::new(&mut self.level, 0..=6).text("growth"));
            if level.changed() {
                self.regrow(&ctx);
            }
            if ui.checkbox(&mut self.join_views, "join views").on_hover_text("ink strokes of one stem drawn on different planes fuse into one 3D stem").changed() {
                self.regrow(&ctx);
            }
            ui.checkbox(&mut self.show_strokes, "strokes");
            ui.separator();
            if ui.add_enabled(self.strokes() > 0, egui::Button::new("undo")).clicked() {
                self.undo(&ctx);
            }
            if ui.add_enabled(self.strokes() > 0, egui::Button::new("clear")).clicked() {
                self.actions = preset_brushes();
                self.replant();
                self.changed(&ctx);
            }
            ui.menu_button("examples", |ui| {
                for name in ["sapling", "lantern"] {
                    if ui.button(name).clicked() {
                        if let Some(a) = demo_session(name) {
                            self.actions = a;
                            self.replant();
                            self.changed(&ctx);
                        }
                        ui.close();
                    }
                }
            });
        });
        let mut rebuild = false;
        let mut remove = false;
        if let Some(d) = &mut self.diorama {
            ui.horizontal(|ui| {
                ui.add_space(12.0);
                let name = d.source.image.file_name().unwrap_or_default().to_string_lossy().into_owned();
                ui.label(egui::RichText::new(format!("diorama of {name}: {} regions", d.source.shapes.len())).color(MUTED));
                rebuild |= ui.add(egui::Slider::new(&mut d.opts.puff, 0.0..=1.0).text("puff")).changed();
                rebuild |= ui.add(egui::Slider::new(&mut d.opts.spacing, 0.1..=3.0).text("depth")).changed();
                remove = ui.button("put away").clicked();
            });
        }
        if remove {
            self.diorama = None;
            self.upload();
        } else if rebuild {
            self.rebuild_diorama();
        }
    }

    fn face_camera(&mut self) {
        self.sheet = Sheet::facing(&self.orbit.camera(), self.sheet.center);
    }

    fn set_plane(&mut self, p: Plane) {
        self.sheet = Sheet::preset(p, self.sheet.center);
        let (yaw, pitch) = p.facing();
        self.orbit.yaw = yaw;
        self.orbit.pitch = pitch;
    }

    fn undo(&mut self, ctx: &egui::Context) {
        let Some(last) = self.actions.iter().rev().find_map(|a| match a {
            Action::StrokeEnd { stroke_id, .. } => Some(*stroke_id),
            _ => None,
        }) else {
            return;
        };
        self.actions.retain(|a| match a {
            Action::StrokeBegin { stroke_id, .. } | Action::StrokeSamples { stroke_id, .. } | Action::StrokeEnd { stroke_id, .. } => {
                *stroke_id != last
            }
            Action::DefineBrush { .. } => true,
        });
        self.changed(ctx);
    }

    fn keys(&mut self, ui: &egui::Ui, response: &egui::Response, rect: Rect) {
        if !response.hovered() || ui.ctx().egui_wants_keyboard_input() {
            return;
        }
        let ctx = ui.ctx().clone();
        ui.input(|i| {
            use egui::Key;
            for (key, b) in [(Key::Num1, Brush::Ink), (Key::Num2, Brush::Lead), (Key::Num3, Brush::Clay), (Key::Num4, Brush::Rust)] {
                if i.key_pressed(key) {
                    self.brush = b;
                }
            }
            for (key, p) in [(Key::F, Plane::Front), (Key::S, Plane::Side), (Key::T, Plane::Top)] {
                if i.key_pressed(key) && i.modifiers.is_none() {
                    self.set_plane(p);
                }
            }
            if i.key_pressed(Key::R) && i.modifiers.is_none() {
                self.face_camera();
            }
            if i.key_pressed(Key::C) && i.modifiers.is_none() {
                // On a stroke: the plane moves there. Elsewhere: it slides
                // within itself to the point under the pointer.
                let target = self.hover.map(|h| h.point).or_else(|| {
                    response.hover_pos().and_then(|p| self.on_plane(p, rect)).map(|(p, _, _)| p)
                });
                if let Some(c) = target {
                    self.sheet.center = c;
                    self.aim = Some(c);
                }
            }
            if i.key_pressed(Key::OpenBracket) {
                self.sheet.center -= self.sheet.normal() * 0.25;
            }
            if i.key_pressed(Key::CloseBracket) {
                self.sheet.center += self.sheet.normal() * 0.25;
            }
            if i.key_pressed(Key::Z) && i.modifiers.command {
                self.undo(&ctx);
            }
        });
    }

    /// Right or middle drag turns, shift-drag pans, scroll or pinch zooms.
    fn navigate(&mut self, ui: &egui::Ui, response: &egui::Response, rect: Rect) {
        let d = response.drag_delta();
        let shift = ui.input(|i| i.modifiers.shift);
        if response.dragged_by(egui::PointerButton::Secondary) || response.dragged_by(egui::PointerButton::Middle) {
            if shift {
                let cam = self.orbit.camera();
                let forward = (cam.target - cam.eye).normalize();
                let right = forward.cross(Vec3::Y).normalize();
                let up = right.cross(forward);
                let scale = self.orbit.distance / rect.height().max(1.0);
                self.orbit.target += (-right * d.x + up * d.y) * scale;
            } else {
                self.orbit.yaw -= d.x * 0.008;
                self.orbit.pitch = (self.orbit.pitch + d.y * 0.008).clamp(-1.5, 1.5);
            }
        }
        if response.hovered() {
            let (scroll, zoom) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
            self.orbit.distance = (self.orbit.distance * (-scroll * 0.002).exp() / zoom).clamp(1.0, 80.0);
        }
    }

    /// The point on the active plane under `pos`, as world point and plane
    /// coordinates. The ray comes from the camera's own basis, not by
    /// unprojecting through the depth range, which loses ~1e-3 in f32.
    fn on_plane(&self, pos: Pos2, rect: Rect) -> Option<(Vec3, f64, f64)> {
        let x = (pos.x - rect.left()) / rect.width() * 2.0 - 1.0;
        let y = 1.0 - (pos.y - rect.top()) / rect.height() * 2.0;
        let cam = self.orbit.camera();
        let forward = (cam.target - cam.eye).normalize();
        let right = forward.cross(Vec3::Y).normalize();
        let up = right.cross(forward);
        let t = (cam.fov_y * 0.5).tan();
        let dir = (forward + right * (x * t * rect.aspect_ratio()) + up * (y * t)).normalize();
        let (o, r, u) = self.sheet.frame();
        let n = r.cross(u);
        let denom = dir.dot(n);
        if denom.abs() < 1e-4 {
            return None;
        }
        let along = (o - cam.eye).dot(n) / denom;
        if along <= 0.0 {
            return None;
        }
        let p = cam.eye + dir * along;
        Some((p, (p - o).dot(r) as f64, (p - o).dot(u) as f64))
    }

    fn draw_input(&mut self, ui: &egui::Ui, response: &egui::Response, rect: Rect) {
        let shift = ui.input(|i| i.modifiers.shift);
        let pos = response.interact_pointer_pos();
        if response.drag_started_by(egui::PointerButton::Primary) && !shift {
            let (o, r, u) = self.sheet.frame();
            let q = |v: Vec3| [v.x, v.y, v.z].map(|c| (c as f64 * Q).round() as i64);
            let (qo, qr, qu) = (q(o), q(r), q(u));
            self.live = Some(Live {
                brush: self.brush,
                plane: [qo[0], qo[1], qo[2], qr[0], qr[1], qr[2], qu[0], qu[1], qu[2]],
                origin: o,
                right: r,
                up: u,
                samples: Vec::new(),
                started: Instant::now(),
            });
        }
        let hit = pos.filter(|_| response.dragged_by(egui::PointerButton::Primary)).and_then(|p| self.on_plane(p, rect));
        if let (Some(live), Some((_, u, v))) = (&mut self.live, hit) {
            let far_enough = live.samples.last().is_none_or(|s| {
                let (du, dv) = (u - s.u as f64 / Q, v - s.v as f64 / Q);
                (du * du + dv * dv).sqrt() >= SAMPLE_STEP
            });
            if far_enough {
                let force = ui.input(|i| {
                    i.events.iter().find_map(|e| match e {
                        egui::Event::Touch { force: Some(f), .. } => Some(*f),
                        _ => None,
                    })
                });
                let pressure = (force.unwrap_or(0.75).clamp(0.05, 1.0) * 65535.0).round() as u32;
                live.samples.push(Sample {
                    tick: (live.started.elapsed().as_secs_f64() * 120.0) as i64,
                    index: live.samples.len() as u32,
                    pressure,
                    u: (u * Q).round() as i64,
                    v: (v * Q).round() as i64,
                    tilt_x: 0,
                    tilt_y: 0,
                    twist: 0,
                    flags: 0,
                });
            }
        }
        // Growth starts under the pen: the drawing plus the stroke so far,
        // under the id it will keep, at most every LIVE_EVERY.
        if response.dragged_by(egui::PointerButton::Primary)
            && let Some(live) = &self.live
            && live.samples.len() >= 2
            && self.live_grown.is_none_or(|t| t.elapsed() >= LIVE_EVERY)
            && !self.waiting
        {
            let mut actions = self.actions.clone();
            actions.extend(live.actions(self.next_stroke_id()));
            self.live_grown = Some(Instant::now());
            self.grow_from(actions, ui.ctx());
        }
        if response.drag_stopped_by(egui::PointerButton::Primary)
            && let Some(live) = self.live.take()
            && live.samples.len() >= 2
        {
            let id = self.next_stroke_id();
            self.actions.extend(live.actions(id));
            self.live_grown = None;
            self.changed(ui.ctx());
        }
    }

    fn render(&mut self, ui: &egui::Ui, rect: Rect) {
        let grid = self.plane_grid();
        let (Some(gpu), Some(renderer)) = (&self.gpu, &mut self.renderer) else {
            ui.painter().text(rect.center(), egui::Align2::CENTER_CENTER, "the world needs the wgpu renderer", egui::FontId::proportional(14.0), MUTED);
            return;
        };
        let ppp = ui.ctx().pixels_per_point();
        let size = [(rect.width() * ppp) as u32, (rect.height() * ppp) as u32];
        renderer.set_lines(&gpu.device, &gpu.queue, &grid);
        let recreated = renderer.render(&gpu.device, &gpu.queue, size, &self.orbit.camera());
        let view = renderer.target_view().expect("rendered at least once");
        let mut egui_renderer = gpu.renderer.write();
        match self.texture {
            None => self.texture = Some(egui_renderer.register_native_texture(&gpu.device, view, wgpu::FilterMode::Linear)),
            Some(id) if recreated => egui_renderer.update_egui_texture_from_wgpu_texture(&gpu.device, view, wgpu::FilterMode::Linear, id),
            Some(_) => {}
        }
        drop(egui_renderer);
        if let Some(id) = self.texture {
            ui.painter_at(rect).image(id, rect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
        }
    }

    /// The active plane as a grid for the renderer, one line per world
    /// unit around its centre, its own axes darker.
    fn plane_grid(&self) -> Vec<f32> {
        let (o, r, u) = self.sheet.frame();
        let (v0, v1) = (-5, 5);
        let mut out = Vec::new();
        let mut line = |a: Vec3, b: Vec3, axis: bool| {
            let color = if axis { [0.30, 0.30, 0.28, 0.55] } else { [0.30, 0.29, 0.26, 0.22] };
            for p in [a, b] {
                out.extend_from_slice(&[p.x, p.y, p.z]);
                out.extend_from_slice(&color);
            }
        };
        for k in -5..=5 {
            let k = k as f32;
            line(o + r * k + u * v0 as f32, o + r * k + u * v1 as f32, k == 0.0);
        }
        for k in v0..=v1 {
            let k = k as f32;
            line(o + u * k - r * 5.0, o + u * k + r * 5.0, k == 0.0);
        }
        out
    }

    /// Each diorama piece's name, floating in front of it.
    fn diorama_labels(&self, painter: &egui::Painter, rect: Rect, view_proj: Mat4) {
        let Some(d) = &self.diorama else { return };
        for p in d.pieces.iter().filter(|p| !p.name.is_empty()) {
            if let Some(at) = project(view_proj, rect, Vec3::from(p.label_at)) {
                let galley = painter.layout_no_wrap(p.name.clone(), egui::FontId::proportional(12.0), Color32::WHITE);
                let label = Rect::from_center_size(at, galley.size() + vec2(8.0, 3.0));
                painter.rect_filled(label, 3.0, INK.gamma_multiply(0.7));
                painter.galley(label.min + vec2(4.0, 1.5), galley, Color32::WHITE);
            }
        }
    }

    /// Every finished stroke as world points, with its brush.
    fn drawn(&self) -> Vec<(u32, Brush, Vec<Vec3>)> {
        let mut begun = HashMap::new();
        for a in &self.actions {
            if let Action::StrokeBegin { stroke_id, brush_version_id, plane, .. } = a {
                begun.insert(*stroke_id, (Brush::of_version(*brush_version_id), *plane));
            }
        }
        self.actions
            .iter()
            .filter_map(|a| match a {
                Action::StrokeSamples { stroke_id, samples } => {
                    let (b, plane) = begun.get(stroke_id)?;
                    let f = |i: usize| plane[i] as f32 / Q as f32;
                    let (o, r, u) = (Vec3::new(f(0), f(1), f(2)), Vec3::new(f(3), f(4), f(5)), Vec3::new(f(6), f(7), f(8)));
                    let pts = samples.iter().map(|s| o + r * (s.u as f64 / Q) as f32 + u * (s.v as f64 / Q) as f32).collect();
                    Some((*stroke_id, *b, pts))
                }
                _ => None,
            })
            .collect()
    }

    /// The drawn point nearest the pointer on screen, within `PICK`. Along a
    /// segment the point is interpolated at the same fraction as on screen,
    /// close enough for samples a pen's width apart.
    fn pick_stroke(&self, pos: Pos2, rect: Rect) -> Option<Hover> {
        let view_proj = self.orbit.camera().view_proj(rect.aspect_ratio().max(1e-3));
        let mut best: Option<(f32, Hover)> = None;
        for (id, _, pts) in self.drawn() {
            for w in pts.windows(2) {
                let (Some(a), Some(b)) = (project(view_proj, rect, w[0]), project(view_proj, rect, w[1])) else { continue };
                let ab = b - a;
                let t = if ab.length_sq() > 0.0 { ((pos - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
                let d = (a + ab * t).distance(pos);
                if d <= PICK && best.is_none_or(|(bd, _)| d < bd) {
                    best = Some((d, Hover { stroke: id, point: w[0].lerp(w[1], t) }));
                }
            }
        }
        best.map(|(_, h)| h)
    }

    /// Turns the camera toward `aim` a little each frame.
    fn ease_aim(&mut self, ctx: &egui::Context) {
        let Some(aim) = self.aim else { return };
        let gap = aim - self.orbit.target;
        if gap.length() < 1e-3 {
            self.orbit.target = aim;
            self.aim = None;
        } else {
            self.orbit.target += gap * 0.25;
            ctx.request_repaint();
        }
    }

    /// The plane's centre, the hovered stroke (shown even with strokes
    /// hidden, so you can see what you're placing against) and where the
    /// pen would land.
    fn cursors(&self, painter: &egui::Painter, rect: Rect, view_proj: Mat4, pointer: Option<Pos2>) {
        let (c, r, u) = self.sheet.frame();
        let cross = |p: Vec3, size: f32, color: Color32, width: f32| {
            for axis in [r, u] {
                if let (Some(a), Some(b)) = (project(view_proj, rect, p - axis * size), project(view_proj, rect, p + axis * size)) {
                    painter.line_segment([a, b], Line::new(width, color));
                }
            }
        };
        cross(c, 0.25, crate::DOT.gamma_multiply(0.8), 1.5);
        if let Some(h) = self.hover {
            if let Some((_, b, pts)) = self.drawn().into_iter().find(|(id, _, _)| *id == h.stroke) {
                let line: Vec<Pos2> = pts.iter().filter_map(|&p| project(view_proj, rect, p)).collect();
                painter.add(egui::Shape::line(line, Line::new(3.0, b.color())));
            }
            if let Some(at) = project(view_proj, rect, h.point) {
                painter.circle_stroke(at, 6.0, Line::new(2.0, crate::DOT));
            }
        } else if let Some((p, _, _)) = pointer.and_then(|p| self.on_plane(p, rect)) {
            cross(p, 0.12, MUTED, 1.0);
        }
    }

    fn stroke_lines(&self, painter: &egui::Painter, rect: Rect, view_proj: Mat4) {
        for (_, b, pts) in self.drawn() {
            let line: Vec<Pos2> = pts.iter().filter_map(|&p| project(view_proj, rect, p)).collect();
            painter.add(egui::Shape::line(line, Line::new(1.5, b.color().gamma_multiply(0.55))));
        }
        if let Some(live) = &self.live {
            let pts: Vec<Pos2> = live
                .samples
                .iter()
                .filter_map(|s| project(view_proj, rect, live.origin + live.right * (s.u as f64 / Q) as f32 + live.up * (s.v as f64 / Q) as f32))
                .collect();
            painter.add(egui::Shape::line(pts, Line::new(2.5, live.brush.color())));
        }
    }
}

/// A world point on screen, or `None` behind the camera.
fn project(view_proj: Mat4, rect: Rect, p: Vec3) -> Option<Pos2> {
    let clip = view_proj * p.extend(1.0);
    if clip.w <= 1e-4 {
        return None;
    }
    let ndc = clip.xyz() / clip.w;
    Some(pos2(rect.left() + (ndc.x * 0.5 + 0.5) * rect.width(), rect.top() + (0.5 - ndc.y * 0.5) * rect.height()))
}

/// A drawing to grow, on the shared birth clock.
struct Job {
    generation: u64,
    actions: Vec<Action>,
    level: u32,
    join_views: bool,
    births: Arc<Mutex<Births>>,
    latest: Arc<AtomicU64>,
}

/// How long one level takes to grow out of its parent.
const LEVEL_TIME: Duration = Duration::from_millis(300);
/// The shortest gap between frames.
const FRAME: Duration = Duration::from_millis(33);
/// How often the stroke under the pen starts a new job.
const LIVE_EVERY: Duration = Duration::from_millis(120);

impl Job {
    /// Fits and grows the drawing, then meshes it as it grows, sending each
    /// frame until everything is whole. Growth runs on the birth clock: a
    /// seed's level k starts when it first appeared or when level k-1
    /// finished, whichever is later, so a new stroke grows only what it adds,
    /// and a job that replaces another picks up exactly where it was. Stops
    /// early once a newer job has started.
    fn run(self, send: impl Fn(Frame)) {
        let started = Instant::now();
        let opts = fit_options();
        let fitted = if self.join_views {
            fit_session(&self.actions, &opts, 0.1).map(|f| (f.description, f.stems.len()))
        } else {
            fit_strokes(&self.actions, &opts).map(|f| (f.0, 0))
        };
        let (description, stems): (Description, usize) = match fitted {
            Ok(d) => d,
            Err(e) => return send(Err(e)),
        };
        let growth = match expand(&description, self.level) {
            Ok(g) => g,
            Err(e) => return send(Err(e)),
        };
        // When each seed's level starts growing.
        let mut starts: HashMap<(String, u32), Instant> = HashMap::new();
        {
            let Ok(mut births) = self.births.lock() else { return };
            let mut keys: Vec<(String, u32)> = growth.all().map(|v| (v.seed.clone(), v.level)).collect();
            keys.sort();
            keys.dedup();
            for key in keys {
                let born = *births.entry(key.clone()).or_insert(started);
                let after_parent = key.1.checked_sub(1).and_then(|k| starts.get(&(key.0.clone(), k))).map(|&t| t + LEVEL_TIME);
                starts.insert(key, after_parent.map_or(born, |p| p.max(born)));
            }
        }
        loop {
            if self.latest.load(Ordering::SeqCst) != self.generation {
                return;
            }
            let now = Instant::now();
            let share = |v: &Vector| {
                let start = starts[&(v.seed.clone(), v.level)];
                ease(now.saturating_duration_since(start).as_secs_f64() / LEVEL_TIME.as_secs_f64())
            };
            let vectors = stage_with(&growth, share);
            let done = vectors.len() == growth.all().count() && growth.all().all(|v| share(v) >= 1.0);
            let growing_level = growth.all().filter(|v| share(v) < 1.0).map(|v| v.level).min().unwrap_or(self.level);
            let m = mesh(&vectors, &SurfaceOptions { cell: CELL, normals: true, ..Default::default() });
            send(Ok(Grown {
                generation: self.generation,
                done,
                growing_level,
                positions: m.positions.iter().map(|&x| x as f32).collect(),
                normals: m.normals.unwrap_or_default(),
                indices: m.indices,
                seeds: description.seeds.len(),
                vectors: growth.all().count(),
                stems,
                millis: started.elapsed().as_millis(),
            }));
            if done {
                return;
            }
            std::thread::sleep(FRAME.saturating_sub(now.elapsed()));
        }
    }
}

/// How the pane fits strokes: streaming, so a stroke's early seeds stay put
/// while it's drawn, and a fanout no drawing will outgrow.
fn fit_options() -> FitOptions {
    FitOptions { simplify: Simplify::Streaming, fanout: 1 << 16, ..Default::default() }
}

/// Fast at first, settling at the end, like a shoot.
fn ease(f: f64) -> f64 {
    let f = f.clamp(0.0, 1.0);
    1.0 - (1.0 - f) * (1.0 - f)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A point drawn on any plane, seen from any turn, lands back on the
    /// plane where it was: the pen puts samples where the eye sees them.
    #[test]
    fn the_pen_lands_where_the_plane_is_seen() {
        let rect = Rect::from_min_size(pos2(40.0, 60.0), vec2(1200.0, 800.0));
        let mut w = World::new(None, true);
        for plane in [Some(Plane::Front), Some(Plane::Side), Some(Plane::Top), None] {
            for (yaw, pitch, depth) in [(0.6, 0.35, 0.0), (-1.2, 0.8, 1.25), (2.5, -0.3, -0.5)] {
                w.orbit.yaw = yaw;
                w.orbit.pitch = pitch;
                let center = Vec3::new(0.3, 2.0, depth);
                w.sheet = match plane {
                    Some(p) => Sheet::preset(p, center),
                    // Turned to face a camera a little off this one.
                    None => Sheet::facing(&Orbit { target: center, yaw: yaw + 0.4, pitch: pitch * 0.5, distance: 9.0 }.camera(), center),
                };
                let view_proj = w.orbit.camera().view_proj(rect.aspect_ratio());
                let (o, r, u) = w.sheet.frame();
                for (a, b) in [(0.0, 1.0), (1.5, 2.25), (-2.0, 0.5)] {
                    let p = o + r * a + u * b;
                    let Some(screen) = project(view_proj, rect, p) else { continue };
                    let (hit, ua, vb) = w.on_plane(screen, rect).expect("the plane is in view");
                    assert!((hit - p).length() < 2e-4, "{plane:?} {yaw} {pitch}: {hit} vs {p}");
                    assert!((ua - a as f64).abs() < 2e-4 && (vb - b as f64).abs() < 2e-4);
                }
            }
        }
    }

    #[test]
    fn brush_versions_are_the_presets() {
        for b in Brush::ALL {
            assert_eq!(Brush::of_version(b.version()), b);
            let preset = preset_brushes().into_iter().find_map(|a| match a {
                Action::DefineBrush { brush_version_id, description, .. } if brush_version_id == b.version() => Some(description),
                _ => None,
            });
            assert_eq!(preset.as_deref(), Some(b.name()));
        }
    }

    fn run(job: Job) -> Vec<Grown> {
        let frames = std::sync::Mutex::new(Vec::new());
        job.run(|f| frames.lock().unwrap().push(f.expect("grows")));
        frames.into_inner().unwrap()
    }

    fn job(actions: Vec<Action>, births: &Arc<Mutex<Births>>) -> Job {
        Job { generation: 1, actions, level: 2, join_views: true, births: births.clone(), latest: Arc::new(AtomicU64::new(1)) }
    }

    /// Growth runs on one clock across jobs: once grown, a drawing doesn't
    /// grow again, and a new stroke grows only what it adds.
    #[test]
    fn growth_carries_on_across_jobs() {
        let births: Arc<Mutex<Births>> = Arc::default();
        let sapling = demo_session("sapling").unwrap();
        let first = run(job(sapling.clone(), &births));
        assert!(first.len() > 3, "it grew over {} frames", first.len());
        assert!(first[0].indices.len() < first.last().unwrap().indices.len(), "it started small");
        assert!(first.last().unwrap().done);
        let whole = first.last().unwrap().indices.len();

        let again = run(job(sapling.clone(), &births));
        assert_eq!(again.len(), 1, "a grown drawing shows whole at once");
        assert_eq!(again[0].indices.len(), whole);

        // A new ink stroke beside it: the old growth is all there from the
        // first frame, and only the new stroke grows.
        let mut more = sapling;
        let live = Live {
            brush: Brush::Ink,
            plane: [0, 0, 0, 65536, 0, 0, 0, 65536, 0],
            origin: Vec3::ZERO,
            right: Vec3::X,
            up: Vec3::Y,
            samples: (0..40)
                .map(|i| Sample { tick: i, index: i as u32, pressure: 50000, u: (3.0 * Q) as i64 + i * 800, v: i * 4000, tilt_x: 0, tilt_y: 0, twist: 0, flags: 0 })
                .collect(),
            started: Instant::now(),
        };
        more.extend(live.actions(99));
        let grown = run(job(more, &births));
        assert!(grown.len() > 1, "the new stroke grew");
        assert!(grown[0].indices.len() >= whole, "nothing old shrank back");
    }

    /// R turns the plane to face the camera and keeps its centre.
    #[test]
    fn facing_the_camera_keeps_the_centre() {
        let mut w = World::new(None, true);
        w.sheet.center = Vec3::new(1.0, 2.5, -0.5);
        w.orbit.yaw = 0.9;
        w.orbit.pitch = 0.4;
        w.face_camera();
        let cam = w.orbit.camera();
        assert_eq!(w.sheet.center, Vec3::new(1.0, 2.5, -0.5));
        let toward_eye = (cam.eye - cam.target).normalize();
        assert!(w.sheet.normal().dot(toward_eye) > 0.999, "the plane faces the eye");
        assert!(w.sheet.right.dot(w.sheet.up).abs() < 1e-6 && (w.sheet.right.length() - 1.0).abs() < 1e-6);
    }

    /// Pointing at a drawn stroke picks the point under the pointer, from
    /// any turn of the camera; pointing away picks nothing.
    #[test]
    fn the_pointer_picks_the_stroke_point_under_it() {
        let rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0));
        let mut w = World::new(None, true);
        w.actions = demo_session("lantern").unwrap();
        for (yaw, pitch) in [(0.6, 0.35), (-1.0, 0.9), (2.2, -0.2)] {
            w.orbit.yaw = yaw;
            w.orbit.pitch = pitch;
            let view_proj = w.orbit.camera().view_proj(rect.aspect_ratio());
            for (id, _, pts) in w.drawn() {
                let p = pts[pts.len() / 2];
                let Some(at) = project(view_proj, rect, p) else { continue };
                let h = w.pick_stroke(at, rect).expect("a stroke is under the pointer");
                // Strokes can cross on screen; whichever is picked, the point
                // is where the pointer is.
                let seen = project(view_proj, rect, h.point).unwrap();
                assert!(seen.distance(at) < 1.0, "stroke {id}: picked {:?} at {seen:?}, pointer at {at:?}", h.stroke);
            }
        }
        assert!(w.pick_stroke(pos2(2.0, 2.0), rect).is_none());
    }
}
