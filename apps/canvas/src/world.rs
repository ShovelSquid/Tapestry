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
//! Growing runs on a thread after each pen-up; the pane keeps drawing the
//! last surface until the new one lands.

use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Instant;

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke as Line, pos2, vec2};
use eframe::{egui_wgpu, wgpu};
use glam::{Mat4, Vec3, Vec4Swizzles};
use tapestry_grow::strokes::{Action, FitOptions, Sample, demo_session, fit_strokes, preset_brushes};
use tapestry_grow::surface::{SurfaceOptions, mesh};
use tapestry_grow::views::fit_session;
use tapestry_grow::{Description, expand};
use tapestry_render::{Camera, MeshInput, MeshRenderer};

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

    fn frame(self, depth: f32) -> (Vec3, Vec3, Vec3) {
        let (r, u) = self.axes();
        (r.cross(u) * depth, r, u)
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

/// What a growth job sends back.
type Job = Result<Grown, String>;

/// What a growth job made.
struct Grown {
    generation: u64,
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
    plane: Plane,
    depth: f32,
    level: u32,
    join_views: bool,
    show_strokes: bool,
    orbit: Orbit,
    live: Option<Live>,
    gpu: Option<egui_wgpu::RenderState>,
    renderer: Option<MeshRenderer>,
    texture: Option<egui::TextureId>,
    jobs: (mpsc::Sender<Job>, mpsc::Receiver<Job>),
    generation: u64,
    growing: bool,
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
        let renderer = gpu.as_ref().map(|g| MeshRenderer::new(&g.device));
        let mut world = World {
            actions: saved.unwrap_or_else(preset_brushes),
            brush: Brush::Ink,
            plane: Plane::Front,
            depth: 0.0,
            level: 4,
            join_views: true,
            show_strokes: true,
            orbit: Orbit { target: Vec3::new(0.0, 2.0, 0.0), yaw: 0.6, pitch: 0.35, distance: 11.0 },
            live: None,
            gpu,
            renderer,
            texture: None,
            jobs: mpsc::channel(),
            generation: 0,
            growing: false,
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
        self.generation += 1;
        self.growing = true;
        let generation = self.generation;
        let actions = self.actions.clone();
        let (level, join) = (self.level, self.join_views);
        let tx = self.jobs.0.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(grow(generation, &actions, level, join));
            ctx.request_repaint();
        });
    }

    /// Takes in finished growth; a job overtaken by a newer drawing is dropped.
    fn poll(&mut self) {
        while let Ok(result) = self.jobs.1.try_recv() {
            match result {
                Ok(g) if g.generation == self.generation => {
                    self.growing = false;
                    self.status = if g.indices.is_empty() {
                        String::new()
                    } else {
                        let stems = if g.stems > 0 { format!(" · {} joined stems", g.stems) } else { String::new() };
                        format!(
                            "{} seeds · {} vectors · {}k triangles{stems} · grown in {} ms",
                            g.seeds,
                            g.vectors,
                            g.indices.len() / 3 / 1000,
                            g.millis
                        )
                    };
                    if let (Some(gpu), Some(r)) = (&self.gpu, &mut self.renderer) {
                        let m = MeshInput { positions: &g.positions, normals: &g.normals, indices: &g.indices, color: WOOD };
                        r.set_meshes(&gpu.device, &gpu.queue, &[m]);
                    }
                }
                Ok(_) => {}
                Err(e) => {
                    self.growing = false;
                    self.status = format!("can't grow this: {e}");
                }
            }
        }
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
        self.keys(ui, &response);
        self.navigate(ui, &response, rect);
        let view_proj = self.orbit.camera().view_proj(rect.aspect_ratio().max(1e-3));
        self.draw_input(ui, &response, rect);

        self.render(ui, rect);
        let painter = ui.painter_at(rect);
        if self.show_strokes {
            self.stroke_lines(&painter, rect, view_proj);
        }
        let hint = if self.strokes() == 0 && self.live.is_none() {
            "Draw on the grid. Right-drag to turn, scroll to zoom. 1-4 brushes, F/S/T planes, [ ] move the plane."
        } else if self.growing {
            "growing…"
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
                if ui.selectable_label(self.plane == p, p.name()).on_hover_text("draw on this plane, and face it").clicked() {
                    self.set_plane(p);
                }
            }
            ui.label(egui::RichText::new(format!("at {:+.2}", self.depth)).color(FAINT));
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
                self.changed(&ctx);
            }
            ui.menu_button("examples", |ui| {
                for name in ["sapling", "lantern"] {
                    if ui.button(name).clicked() {
                        if let Some(a) = demo_session(name) {
                            self.actions = a;
                            self.changed(&ctx);
                        }
                        ui.close();
                    }
                }
            });
        });
    }

    fn set_plane(&mut self, p: Plane) {
        self.plane = p;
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

    fn keys(&mut self, ui: &egui::Ui, response: &egui::Response) {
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
            if i.key_pressed(Key::OpenBracket) {
                self.depth -= 0.25;
            }
            if i.key_pressed(Key::CloseBracket) {
                self.depth += 0.25;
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
        let (o, r, u) = self.plane.frame(self.depth);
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
            let (o, r, u) = self.plane.frame(self.depth);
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
        if response.drag_stopped_by(egui::PointerButton::Primary)
            && let Some(live) = self.live.take()
            && live.samples.len() >= 2
        {
            let id = self.next_stroke_id();
            let end_tick = live.samples.last().map_or(0, |s| s.tick);
            self.actions.push(Action::StrokeBegin {
                stroke_id: id,
                brush_version_id: live.brush.version(),
                start_tick: 0,
                pressure_source: 0,
                plane: live.plane,
            });
            self.actions.push(Action::StrokeSamples { stroke_id: id, samples: live.samples });
            self.actions.push(Action::StrokeEnd { stroke_id: id, end_tick });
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
    /// unit, its own axes darker. Upright planes start at the ground.
    fn plane_grid(&self) -> Vec<f32> {
        let (o, r, u) = self.plane.frame(self.depth);
        let (v0, v1) = if self.plane == Plane::Top { (-5, 5) } else { (0, 8) };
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

    fn stroke_lines(&self, painter: &egui::Painter, rect: Rect, view_proj: Mat4) {
        let mut brushes = std::collections::HashMap::new();
        let mut planes = std::collections::HashMap::new();
        for a in &self.actions {
            if let Action::StrokeBegin { stroke_id, brush_version_id, plane, .. } = a {
                brushes.insert(*stroke_id, Brush::of_version(*brush_version_id));
                planes.insert(*stroke_id, *plane);
            }
        }
        let point = |plane: &[i64; 9], s: &Sample| {
            let f = |i: usize| plane[i] as f32 / Q as f32;
            let (o, r, u) = (Vec3::new(f(0), f(1), f(2)), Vec3::new(f(3), f(4), f(5)), Vec3::new(f(6), f(7), f(8)));
            o + r * (s.u as f64 / Q) as f32 + u * (s.v as f64 / Q) as f32
        };
        for a in &self.actions {
            if let Action::StrokeSamples { stroke_id, samples } = a
                && let (Some(b), Some(plane)) = (brushes.get(stroke_id), planes.get(stroke_id))
            {
                let pts: Vec<Pos2> = samples.iter().filter_map(|s| project(view_proj, rect, point(plane, s))).collect();
                painter.add(egui::Shape::line(pts, Line::new(1.5, b.color().gamma_multiply(0.55))));
            }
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

/// Fit, grow and surface a drawing (the pen-up path).
fn grow(generation: u64, actions: &[Action], level: u32, join_views: bool) -> Result<Grown, String> {
    let started = Instant::now();
    let opts = FitOptions::default();
    let (description, stems): (Description, usize) = if join_views {
        let fit = fit_session(actions, &opts, 0.1)?;
        (fit.description, fit.stems.len())
    } else {
        (fit_strokes(actions, &opts)?.0, 0)
    };
    if description.seeds.is_empty() {
        return Ok(Grown { generation, positions: Vec::new(), normals: Vec::new(), indices: Vec::new(), seeds: 0, vectors: 0, stems, millis: 0 });
    }
    let growth = expand(&description, level)?;
    let m = mesh(growth.all(), &SurfaceOptions { cell: CELL, normals: true, ..Default::default() });
    Ok(Grown {
        generation,
        positions: m.positions.iter().map(|&x| x as f32).collect(),
        normals: m.normals.unwrap_or_default(),
        indices: m.indices,
        seeds: description.seeds.len(),
        vectors: growth.all().count(),
        stems,
        millis: started.elapsed().as_millis(),
    })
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
        for plane in [Plane::Front, Plane::Side, Plane::Top] {
            for (yaw, pitch, depth) in [(0.6, 0.35, 0.0), (-1.2, 0.8, 1.25), (2.5, -0.3, -0.5)] {
                w.plane = plane;
                w.depth = depth;
                w.orbit.yaw = yaw;
                w.orbit.pitch = pitch;
                let view_proj = w.orbit.camera().view_proj(rect.aspect_ratio());
                let (o, r, u) = plane.frame(depth);
                for (a, b) in [(0.0, 1.0), (1.5, 2.25), (-2.0, 0.5)] {
                    let p = o + r * a + u * b;
                    let Some(screen) = project(view_proj, rect, p) else { continue };
                    let (hit, ua, vb) = w.on_plane(screen, rect).expect("the plane is in view");
                    assert!((hit - p).length() < 1e-4, "{plane:?} {yaw} {pitch}: {hit} vs {p}");
                    assert!((ua - a as f64).abs() < 1e-4 && (vb - b as f64).abs() < 1e-4);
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
}
