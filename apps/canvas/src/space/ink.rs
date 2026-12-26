//! Ink: the pen layer of a note's page.
//!
//! Every note's page has one flat drawing plane over its text. Strokes are
//! drawn with plain round brushes (a colour and a size, no texture).
//!
//! Only the inputs are stored: the brushes (colour, size and pressure
//! curve), and each stroke as its brush and its samples (position and
//! pressure, plus the pen's time, tilt, rotation and tangential pressure
//! when it reports them), delta-encoded integers in card-local units. The picture is redrawn from them every frame, at any zoom, never
//! kept as pixels. A note's ink lives at `<vault>/.tapestry/ink/<rel>.json`,
//! so the Markdown stays plain for Obsidian (the scan skips dot folders).

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use eframe::egui;
use egui::{Color32, Mesh, Pos2, Rect, Vec2, vec2};
use serde::{Deserialize, Serialize};

/// Stored positions are tenths of a card-local unit.
pub const Q: f32 = 10.0;
/// Stored pressure runs 0..=PRESSURE_MAX (data-drawing's 16 bits), so even
/// the lightest touch is kept.
pub const PRESSURE_MAX: i32 = 65535;
/// Files written before the pressure curve stored pressure in 0..=255.
const PRESSURE_MAX_V1: i32 = 255;
/// The ink file format this build writes.
pub const FORMAT: u32 = 2;
/// Stored tilt and tangential pressure are thousandths, rotation tenths of
/// a degree, time milliseconds.
const TILT_Q: f32 = 1000.0;
const ROT_Q: f32 = 10.0;
const TIME_Q: f64 = 1000.0;
/// A stroke narrower than this on screen is drawn this wide, fainter in
/// proportion, so the lightest pressure still leaves a mark.
const HAIRLINE_PX: f32 = 0.5;
/// The anti-aliased band outside every edge.
const EDGE_PX: f32 = 0.5;
/// A drawn stroke's curve is cut into pieces about this long on screen.
const SMOOTH_STEP_PX: f32 = 2.0;
/// Samples closer than this on screen are merged while drawing.
const MIN_STEP_PX: f32 = 0.6;
/// The pressure of a pointer that reports none (a mouse).
pub const MOUSE_PRESSURE: f32 = 1.0;
/// Steps of a round cap's half circle.
const CAP_STEPS: usize = 8;
/// Knots of a pressure curve (data-drawing's `emit.hpp`).
pub const CURVE_KNOTS: usize = 17;
/// How many changes undo remembers.
const HISTORY: usize = 200;
/// A mask eraser's brush description.
pub const ERASER: &str = "eraser";

/// The straight curve: width follows pressure one to one, from zero.
pub fn identity_curve() -> Vec<u32> {
    (0..CURVE_KNOTS as u32).map(|i| (i * 4096).min(65535)).collect()
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Brush {
    pub id: u32,
    pub description: String,
    pub color: [u8; 3],
    /// Half the stroke's width at full pressure, in card-local units.
    pub radius: f32,
    /// The share of the half width that fades out (0 a hard edge, 1 all
    /// soft): the brush's blur.
    pub feather: f32,
    /// Pressure to width: 17 knots from pressure 0 to 1, each 0..=65535
    /// (data-drawing's curve). No floor: pressure 0 is width 0.
    #[serde(default = "identity_curve")]
    pub curve: Vec<u32>,
}

impl Brush {
    /// The pen: the spec's pencil black (`#1C1C1C`), a raw round brush.
    /// Its radius is in the note's own units, which the full-window view
    /// scales up several times, so it is small.
    pub fn pen() -> Brush {
        Brush {
            id: 1,
            description: "pen".into(),
            color: [0x1c, 0x1c, 0x1c],
            radius: 0.5,
            feather: 0.0,
            curve: identity_curve(),
        }
    }

    /// The share of the full width at `pressure` (0..=1), through the curve.
    pub fn weight(&self, pressure: f32) -> f32 {
        let k = &self.curve;
        if k.len() < 2 {
            return pressure.clamp(0.0, 1.0);
        }
        let x = pressure.clamp(0.0, 1.0) * (k.len() - 1) as f32;
        let i = (x.floor() as usize).min(k.len() - 2);
        let f = x - i as f32;
        (k[i] as f32 + (k[i + 1] as f32 - k[i] as f32) * f) / 65535.0
    }

    /// A mask eraser's stroke: it takes away what was drawn before it
    /// where it passes, instead of drawing.
    pub fn is_eraser(&self) -> bool {
        self.description == ERASER
    }

    /// The same brush apart from its id.
    fn same(&self, other: &Brush) -> bool {
        self.description == other.description
            && self.color == other.color
            && (self.radius - other.radius).abs() < 1e-4
            && (self.feather - other.feather).abs() < 1e-4
            && self.curve == other.curve
    }
}

/// One stroke: its brush and its samples, delta-encoded: `pts` holds
/// `[x, y, pressure]` for the first sample and the change from the one
/// before for the rest. A pen's telemetry rides alongside, the same way,
/// when there is any: `t` the time, `tilt` `[x, y]`, `rot` the barrel
/// rotation, `tan` the tangential pressure.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Stroke {
    pub brush: u32,
    pub pts: Vec<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub t: Vec<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tilt: Vec<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rot: Vec<i32>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tan: Vec<i32>,
}

/// A sample in card-local units, with what the pen said.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Sample {
    pub pos: Vec2,
    /// 0..=1.
    pub pressure: f32,
    /// -1..=1 on each axis.
    pub tilt: [f32; 2],
    /// Degrees.
    pub rotation: f32,
    /// -1..=1.
    pub tangential: f32,
    /// Seconds (any origin; only differences are kept).
    pub time: f64,
}

impl Sample {
    pub fn at(pos: Vec2, pressure: f32) -> Sample {
        Sample { pos, pressure, ..Default::default() }
    }
}

/// Appends `now` to a delta-encoded list.
fn push_delta(out: &mut Vec<i32>, last: &mut Vec<i32>, now: &[i32]) {
    if last.is_empty() {
        last.resize(now.len(), 0);
    }
    for k in 0..now.len() {
        out.push(now[k] - last[k]);
        last[k] = now[k];
    }
}

/// Decodes a delta-encoded list of `width`-wide records.
fn undelta(list: &[i32], width: usize) -> Vec<Vec<i32>> {
    let mut acc = vec![0i32; width];
    list.chunks_exact(width)
        .map(|d| {
            for k in 0..width {
                acc[k] += d[k];
            }
            acc.clone()
        })
        .collect()
}

impl Stroke {
    pub fn encode(brush: u32, samples: &[Sample]) -> Stroke {
        let q = |v: f32, k: f32| (v * k).round() as i32;
        let has_time = samples.iter().any(|s| s.time != 0.0);
        let has_tilt = samples.iter().any(|s| s.tilt != [0.0; 2]);
        let has_rot = samples.iter().any(|s| s.rotation != 0.0);
        let has_tan = samples.iter().any(|s| s.tangential != 0.0);
        let t0 = samples.first().map_or(0.0, |s| s.time);
        let mut st = Stroke { brush, pts: Vec::new(), t: Vec::new(), tilt: Vec::new(), rot: Vec::new(), tan: Vec::new() };
        let (mut lp, mut lt, mut ltl, mut lr, mut ln) = (Vec::new(), Vec::new(), Vec::new(), Vec::new(), Vec::new());
        let mut prev: Option<[i32; 7]> = None;
        for s in samples {
            let p = (s.pressure.clamp(0.0, 1.0) * PRESSURE_MAX as f32).round() as i32;
            let key = [
                q(s.pos.x, Q),
                q(s.pos.y, Q),
                p,
                q(s.tilt[0], TILT_Q),
                q(s.tilt[1], TILT_Q),
                q(s.rotation, ROT_Q),
                q(s.tangential, TILT_Q),
            ];
            if prev == Some(key) {
                continue;
            }
            prev = Some(key);
            push_delta(&mut st.pts, &mut lp, &key[..3]);
            if has_time {
                push_delta(&mut st.t, &mut lt, &[((s.time - t0) * TIME_Q).round() as i32]);
            }
            if has_tilt {
                push_delta(&mut st.tilt, &mut ltl, &key[3..5]);
            }
            if has_rot {
                push_delta(&mut st.rot, &mut lr, &key[5..6]);
            }
            if has_tan {
                push_delta(&mut st.tan, &mut ln, &key[6..7]);
            }
        }
        st
    }

    /// The samples, with pressure read at `pressure_max` (see `Drawing`).
    pub fn samples(&self, pressure_max: i32) -> Vec<Sample> {
        let pts = undelta(&self.pts, 3);
        let t = undelta(&self.t, 1);
        let tilt = undelta(&self.tilt, 2);
        let rot = undelta(&self.rot, 1);
        let tan = undelta(&self.tan, 1);
        pts.iter()
            .enumerate()
            .map(|(i, p)| Sample {
                pos: vec2(p[0] as f32 / Q, p[1] as f32 / Q),
                pressure: p[2] as f32 / pressure_max as f32,
                tilt: tilt.get(i).map_or([0.0; 2], |v| [v[0] as f32 / TILT_Q, v[1] as f32 / TILT_Q]),
                rotation: rot.get(i).map_or(0.0, |v| v[0] as f32 / ROT_Q),
                tangential: tan.get(i).map_or(0.0, |v| v[0] as f32 / TILT_Q),
                time: t.get(i).map_or(0.0, |v| v[0] as f64 / TIME_Q),
            })
            .collect()
    }
}

/// One note's drawing layer.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Drawing {
    /// The file format: 2 stores pressure in 16 bits; a file without it
    /// is the first format (8 bits).
    #[serde(default = "first_format")]
    pub v: u32,
    /// Its place against the note's other layers (kept for later; a
    /// drawing has only this one).
    #[serde(default)]
    pub z: i32,
    #[serde(default)]
    pub brushes: Vec<Brush>,
    #[serde(default)]
    pub strokes: Vec<Stroke>,
}

fn first_format() -> u32 {
    1
}

impl Default for Drawing {
    fn default() -> Self {
        Drawing { v: FORMAT, z: 0, brushes: Vec::new(), strokes: Vec::new() }
    }
}

impl Drawing {
    pub fn brush(&self, id: u32) -> Brush {
        self.brushes.iter().find(|b| b.id == id).cloned().unwrap_or_else(Brush::pen)
    }

    /// The top of this file's stored pressure.
    pub fn pressure_max(&self) -> i32 {
        if self.v >= 2 { PRESSURE_MAX } else { PRESSURE_MAX_V1 }
    }

    /// A file from before 16-bit pressure moves up as a whole.
    fn upgrade(&mut self) {
        if self.v < FORMAT {
            for s in &mut self.strokes {
                for p in s.pts.iter_mut().skip(2).step_by(3) {
                    *p = (*p as i64 * PRESSURE_MAX as i64 / PRESSURE_MAX_V1 as i64) as i32;
                }
            }
            self.v = FORMAT;
        }
    }

    /// The id of a brush like `brush` in this file, defining it the first
    /// time it is used (a new colour or size is a new brush; ids are per
    /// file).
    fn brush_id(&mut self, brush: &Brush) -> u32 {
        match self.brushes.iter().find(|b| b.same(brush)) {
            Some(b) => b.id,
            None => {
                let id = self.brushes.iter().map(|b| b.id).max().unwrap_or(0) + 1;
                self.brushes.push(Brush { id, ..brush.clone() });
                id
            }
        }
    }

    /// Adds a stroke.
    pub fn add(&mut self, brush: &Brush, samples: &[Sample]) {
        self.upgrade();
        let id = self.brush_id(brush);
        self.strokes.push(Stroke::encode(id, samples));
    }

    /// Erases within `r` of `at` (both in local units): whole strokes it
    /// touches, or only the parts it passes over, cutting strokes in two.
    /// Whether anything went.
    pub fn erase(&mut self, at: Vec2, r: f32, whole: bool) -> bool {
        self.upgrade();
        let pm = self.pressure_max();
        let mut changed = false;
        let mut out = Vec::with_capacity(self.strokes.len());
        for st in std::mem::take(&mut self.strokes) {
            let brush = self.brush(st.brush);
            if brush.is_eraser() {
                out.push(st);
                continue;
            }
            let samples = st.samples(pm);
            // The stroke's own width counts: touching its edge erases.
            let reach = r + brush.radius;
            if !touches(&samples, at, reach) {
                out.push(st);
                continue;
            }
            changed = true;
            if whole {
                continue;
            }
            let mut run: Vec<Sample> = Vec::new();
            for s in densify(&samples, (r * 0.4).max(0.05)) {
                if (s.pos - at).length() > reach {
                    run.push(s);
                } else {
                    if run.len() >= 2 {
                        out.push(Stroke::encode(st.brush, &run));
                    }
                    run.clear();
                }
            }
            if run.len() >= 2 {
                out.push(Stroke::encode(st.brush, &run));
            }
        }
        self.strokes = out;
        changed
    }

    /// The strokes mostly inside the loop `poly` (local units), and the
    /// mask erasers that erased only those (so an erasure moves, recolours
    /// and goes with the ink it took away).
    pub fn pick(&self, poly: &[Vec2]) -> Vec<usize> {
        if poly.len() < 3 {
            return Vec::new();
        }
        let pm = self.pressure_max();
        let mut picked: Vec<usize> = self
            .strokes
            .iter()
            .enumerate()
            .filter(|(_, st)| !self.brush(st.brush).is_eraser())
            .filter(|(_, st)| {
                let s = st.samples(pm);
                let n = s.iter().filter(|s| inside(s.pos, poly)).count();
                !s.is_empty() && n * 2 >= s.len()
            })
            .map(|(i, _)| i)
            .collect();
        let erasers: Vec<usize> = (0..self.strokes.len())
            .filter(|&j| self.brush(self.strokes[j].brush).is_eraser())
            .filter(|&j| {
                let under = self.erased_by(j);
                !under.is_empty() && under.iter().all(|i| picked.contains(i))
            })
            .collect();
        picked.extend(erasers);
        picked.sort_unstable();
        picked
    }

    /// The ink strokes before mask eraser `j` that it passes over.
    pub fn erased_by(&self, j: usize) -> Vec<usize> {
        let pm = self.pressure_max();
        let Some(eraser) = self.strokes.get(j) else {
            return Vec::new();
        };
        let er = self.brush(eraser.brush).radius;
        let es = eraser.samples(pm);
        (0..j)
            .filter(|&i| {
                let b = self.brush(self.strokes[i].brush);
                if b.is_eraser() {
                    return false;
                }
                let s = self.strokes[i].samples(pm);
                es.iter().any(|e| touches(&s, e.pos, er + b.radius))
            })
            .collect()
    }

    /// The local box around strokes `idx`, their widths included.
    pub fn bounds(&self, idx: &[usize]) -> Option<Rect> {
        let pm = self.pressure_max();
        let mut r: Option<Rect> = None;
        for &i in idx {
            let Some(st) = self.strokes.get(i) else { continue };
            if self.brush(st.brush).is_eraser() {
                continue;
            }
            let pad = self.brush(st.brush).radius;
            for s in st.samples(pm) {
                let b = Rect::from_center_size(s.pos.to_pos2(), egui::vec2(pad * 2.0, pad * 2.0));
                r = Some(r.map_or(b, |r| r.union(b)));
            }
        }
        r
    }

    /// Moves strokes `idx` by `delta` (local units).
    pub fn shift(&mut self, idx: &[usize], delta: Vec2) {
        let (dx, dy) = ((delta.x * Q).round() as i32, (delta.y * Q).round() as i32);
        for &i in idx {
            if let Some(st) = self.strokes.get_mut(i)
                && st.pts.len() >= 2
            {
                st.pts[0] += dx;
                st.pts[1] += dy;
            }
        }
    }

    /// Takes out strokes `idx`.
    pub fn remove(&mut self, idx: &[usize]) {
        let mut i = 0;
        self.strokes.retain(|_| {
            i += 1;
            !idx.contains(&(i - 1))
        });
    }

    /// Gives strokes `idx` the colour `c`.
    pub fn recolor(&mut self, idx: &[usize], c: [u8; 3]) {
        for &i in idx {
            let Some(st) = self.strokes.get(i) else { continue };
            if self.brush(st.brush).is_eraser() {
                continue;
            }
            let brush = Brush { color: c, ..self.brush(st.brush) };
            let id = self.brush_id(&brush);
            self.strokes[i].brush = id;
        }
    }
}

/// Where a note's ink is kept.
pub fn ink_path(root: &Path, rel: &str) -> PathBuf {
    root.join(tapestry_vault::journal::DIR).join("ink").join(format!("{rel}.json"))
}

/// A note's ink file: the layers-and-frames document, or (a file from
/// before layers) one drawing, read as the first layer's first frame.
pub fn load(root: &Path, rel: &str) -> Option<Document> {
    let text = std::fs::read_to_string(ink_path(root, rel)).ok()?;
    let value: serde_json::Value = serde_json::from_str(&text).ok()?;
    let mut doc = if value.get("layers").is_some() {
        serde_json::from_value(value).ok()?
    } else {
        Document::from_drawing(serde_json::from_value(value).ok()?)
    };
    doc.fix();
    Some(doc)
}

/// Writes through a temporary file, so a crash never leaves half a drawing.
pub fn save(root: &Path, rel: &str, doc: &Document) -> std::io::Result<()> {
    let path = ink_path(root, rel);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("json.tmp");
    std::fs::write(&tmp, serde_json::to_string(doc).map_err(std::io::Error::other)?)?;
    std::fs::rename(tmp, path)
}

/// One layer of a note's ink.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LayerMeta {
    pub id: u32,
    pub name: String,
    #[serde(default = "yes")]
    pub visible: bool,
    #[serde(default = "one")]
    pub opacity: f32,
}

fn yes() -> bool {
    true
}

fn one() -> f32 {
    1.0
}

/// One layer's strokes on one frame. Its id stays with it when frames
/// around it come and go (its tiles are kept by id).
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Cel {
    pub id: u32,
    pub layer: u32,
    pub frame: usize,
    pub drawing: Drawing,
}

/// The file format with layers and frames.
pub const DOC_FORMAT: u32 = 3;

/// A note's ink: layers (bottom first) with the note's text among them,
/// frames played at `fps`, and each layer's drawing on each frame.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Document {
    pub v: u32,
    pub fps: f32,
    pub frames: usize,
    /// How many layers are under the note's text; the rest are over it.
    pub text_z: usize,
    pub text_visible: bool,
    pub layers: Vec<LayerMeta>,
    pub cels: Vec<Cel>,
    /// The layer drawn on, and the frame shown.
    pub layer: u32,
    pub frame: usize,
    /// The frame before shown faintly under this one.
    pub onion: bool,
}

impl Default for Document {
    fn default() -> Self {
        Document {
            v: DOC_FORMAT,
            fps: 12.0,
            frames: 1,
            text_z: 0,
            text_visible: true,
            layers: vec![LayerMeta { id: 1, name: "Layer 1".into(), visible: true, opacity: 1.0 }],
            cels: Vec::new(),
            layer: 1,
            frame: 0,
            onion: false,
        }
    }
}

impl Document {
    /// A drawing from before layers, as the first layer's first frame.
    pub fn from_drawing(d: Drawing) -> Document {
        let mut doc = Document::default();
        if !d.strokes.is_empty() || !d.brushes.is_empty() {
            doc.cels.push(Cel { id: 1, layer: 1, frame: 0, drawing: d });
        }
        doc
    }

    /// Puts everything back in range: a layer, a frame, the active ones
    /// real, the text among the layers.
    pub fn fix(&mut self) {
        if self.layers.is_empty() {
            self.layers.push(LayerMeta { id: 1, name: "Layer 1".into(), visible: true, opacity: 1.0 });
        }
        self.frames = self.frames.max(1);
        self.frame = self.frame.min(self.frames - 1);
        if self.layer_index(self.layer).is_none() {
            self.layer = self.layers[self.layers.len() - 1].id;
        }
        self.text_z = self.text_z.min(self.layers.len());
        self.fps = self.fps.clamp(1.0, 60.0);
        let frames = self.frames;
        let layers: Vec<u32> = self.layers.iter().map(|l| l.id).collect();
        self.cels.retain(|c| c.frame < frames && layers.contains(&c.layer));
        self.v = DOC_FORMAT;
    }

    pub fn layer_index(&self, id: u32) -> Option<usize> {
        self.layers.iter().position(|l| l.id == id)
    }

    pub fn cel(&self, layer: u32, frame: usize) -> Option<&Cel> {
        self.cels.iter().find(|c| c.layer == layer && c.frame == frame)
    }

    /// The drawing on the active layer at the frame shown.
    pub fn active_drawing(&self) -> Option<&Drawing> {
        self.cel(self.layer, self.frame).map(|c| &c.drawing)
    }

    /// The active cel, made when there is none yet.
    pub fn active_mut(&mut self) -> &mut Cel {
        let (layer, frame) = (self.layer, self.frame);
        let i = match self.cels.iter().position(|c| c.layer == layer && c.frame == frame) {
            Some(i) => i,
            None => {
                let id = self.cels.iter().map(|c| c.id).max().unwrap_or(0) + 1;
                self.cels.push(Cel { id, layer, frame, drawing: Drawing::default() });
                self.cels.len() - 1
            }
        };
        &mut self.cels[i]
    }

    pub fn has_ink(&self, layer: u32, frame: usize) -> bool {
        self.cel(layer, frame).is_some_and(|c| !c.drawing.strokes.is_empty())
    }

    /// A new layer just above the active one, made active.
    pub fn add_layer(&mut self) -> u32 {
        let id = self.layers.iter().map(|l| l.id).max().unwrap_or(0) + 1;
        let at = self.layer_index(self.layer).map_or(self.layers.len(), |i| i + 1);
        let n = self.layers.len() + 1;
        self.layers.insert(at, LayerMeta { id, name: format!("Layer {n}"), visible: true, opacity: 1.0 });
        // A layer made under the text stays under it.
        if at < self.text_z {
            self.text_z += 1;
        }
        self.layer = id;
        id
    }

    /// Takes a layer and its drawings out (never the last one).
    pub fn delete_layer(&mut self, id: u32) {
        if self.layers.len() <= 1 {
            return;
        }
        let Some(i) = self.layer_index(id) else { return };
        self.layers.remove(i);
        self.cels.retain(|c| c.layer != id);
        if i < self.text_z {
            self.text_z -= 1;
        }
        if self.layer == id {
            self.layer = self.layers[i.min(self.layers.len() - 1)].id;
        }
    }

    /// Moves a layer one place up or down the stack, the text counting as
    /// a place.
    pub fn move_layer(&mut self, id: u32, up: bool) {
        let Some(i) = self.layer_index(id) else { return };
        if up {
            if i + 1 == self.text_z {
                self.text_z -= 1;
            } else if i + 1 < self.layers.len() {
                self.layers.swap(i, i + 1);
            }
        } else if i == self.text_z && self.text_z < self.layers.len() {
            self.text_z += 1;
        } else if i > 0 {
            self.layers.swap(i, i - 1);
        }
    }

    pub fn move_text(&mut self, up: bool) {
        self.text_z = if up { (self.text_z + 1).min(self.layers.len()) } else { self.text_z.saturating_sub(1) };
    }

    /// A frame after the one shown, empty or a copy of it, and shown.
    pub fn add_frame(&mut self, duplicate: bool) {
        let at = self.frame + 1;
        for c in &mut self.cels {
            if c.frame >= at {
                c.frame += 1;
            }
        }
        if duplicate {
            let mut next = self.cels.iter().map(|c| c.id).max().unwrap_or(0);
            let copies: Vec<Cel> = self
                .cels
                .iter()
                .filter(|c| c.frame == self.frame)
                .map(|c| {
                    next += 1;
                    Cel { id: next, frame: at, ..c.clone() }
                })
                .collect();
            self.cels.extend(copies);
        }
        self.frames += 1;
        self.frame = at;
    }

    /// Takes the frame shown out (the last one left is only emptied).
    pub fn delete_frame(&mut self) {
        let f = self.frame;
        self.cels.retain(|c| c.frame != f);
        if self.frames > 1 {
            for c in &mut self.cels {
                if c.frame > f {
                    c.frame -= 1;
                }
            }
            self.frames -= 1;
            self.frame = f.min(self.frames - 1);
        }
    }

    /// The visible layers' cels at `frame` in stack order, bottom first,
    /// with their opacity, and where the text goes among them.
    pub fn stack(&self, frame: usize) -> (Vec<(u32, f32)>, usize) {
        let mut out = Vec::new();
        let mut text_at = 0;
        for (i, l) in self.layers.iter().enumerate() {
            if i == self.text_z {
                text_at = out.len();
            }
            if l.visible
                && let Some(c) = self.cel(l.id, frame)
                && !c.drawing.strokes.is_empty()
            {
                out.push((c.id, l.opacity));
            }
        }
        if self.text_z >= self.layers.len() {
            text_at = out.len();
        }
        (out, text_at)
    }

    pub fn cel_by_id(&self, id: u32) -> Option<&Cel> {
        self.cels.iter().find(|c| c.id == id)
    }
}

/// How a layer is drawn this frame.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    /// Multiplies every stroke's alpha.
    pub opacity: f32,
    /// Fade toward the card's edges: the card's screen rect and the fade's
    /// width in px.
    pub fade: Option<(Rect, f32)>,
}

impl Look {
    pub const FULL: Look = Look { opacity: 1.0, fade: None };

    pub(crate) fn alpha_at(&self, p: Pos2) -> f32 {
        let fade = match self.fade {
            Some((r, w)) if w > 0.0 => {
                let d = (p.x - r.min.x).min(r.max.x - p.x).min(p.y - r.min.y).min(r.max.y - p.y);
                let t = (d / w).clamp(0.0, 1.0);
                t * t * (3.0 - 2.0 * t)
            }
            _ => 1.0,
        };
        self.opacity * fade
    }
}

/// Maps card-local units to the screen for one card drawn at `rect`,
/// turned by `rot` about `origin` (a rotated page).
#[derive(Clone, Copy, Debug)]
pub struct Place {
    pub origin: Pos2,
    pub px_per_local: f32,
    pub rot: egui::emath::Rot2,
}

impl Place {
    pub fn of(rect: Rect, px_per_local: f32) -> Place {
        Place { origin: rect.min, px_per_local, rot: egui::emath::Rot2::IDENTITY }
    }

    pub fn to_screen(&self, local: Vec2) -> Pos2 {
        self.origin + self.rot * (local * self.px_per_local)
    }

    pub fn to_local(&self, screen: Pos2) -> Vec2 {
        (self.rot.inverse() * (screen - self.origin)) / self.px_per_local
    }
}

fn color(c: [u8; 3], a: f32) -> Color32 {
    Color32::from_rgba_unmultiplied(c[0], c[1], c[2], (a.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// One stroke as a filled ribbon: a solid core and an anti-aliased edge,
/// with round caps. Its width follows pressure through the brush's curve,
/// with no floor: a stroke thinner than a hairline is drawn as a hairline,
/// fainter in proportion, so the lightest touch still shows.
pub fn stroke_mesh(samples: &[Sample], brush: &Brush, place: Place, look: Look) -> Mesh {
    let mut mesh = Mesh::default();
    // Screen points, half widths and coverage, near-duplicates merged.
    let mut pts: Vec<(Pos2, f32)> = Vec::with_capacity(samples.len());
    for s in samples {
        let p = place.to_screen(s.pos);
        let half = brush.radius * place.px_per_local * brush.weight(s.pressure);
        if let Some(last) = pts.last_mut()
            && (p - last.0).length() < MIN_STEP_PX
        {
            last.1 = last.1.max(half);
            continue;
        }
        pts.push((p, half));
    }
    if pts.iter().all(|(_, h)| *h <= 0.0) {
        return mesh;
    }
    let pts = smooth(&pts);
    // (outer, inner, coverage) for a half width.
    let widths = |half: f32| {
        let cover = (half / HAIRLINE_PX).clamp(0.0, 1.0);
        let half = half.max(HAIRLINE_PX);
        let band = (half * brush.feather.clamp(0.0, 1.0)).max(EDGE_PX);
        (half + EDGE_PX, (half - band).max(0.0), cover)
    };
    if pts.len() == 1 {
        let (p, half) = pts[0];
        disc(&mut mesh, p, widths(half), brush.color, look);
        return mesh;
    }
    let dir = |i: usize| {
        let a = pts[i.saturating_sub(1)].0;
        let b = pts[(i + 1).min(pts.len() - 1)].0;
        (b - a).normalized()
    };
    for (i, &(p, half)) in pts.iter().enumerate() {
        let n = dir(i).rot90();
        let (outer, inner, cover) = widths(half);
        let a = look.alpha_at(p) * cover;
        let base = mesh.vertices.len() as u32;
        for (off, alpha) in [(-outer, 0.0), (-inner, a), (inner, a), (outer, 0.0)] {
            mesh.colored_vertex(p + n * off, color(brush.color, alpha));
        }
        if i > 0 {
            let prev = base - 4;
            for k in 0..3 {
                mesh.add_triangle(prev + k, prev + k + 1, base + k);
                mesh.add_triangle(base + k, prev + k + 1, base + k + 1);
            }
        }
    }
    let (first, last) = (pts[0], pts[pts.len() - 1]);
    cap(&mut mesh, first.0, -dir(0), widths(first.1), brush.color, look);
    cap(&mut mesh, last.0, dir(pts.len() - 1), widths(last.1), brush.color, look);
    mesh
}

/// A smooth curve through a stroke's points, cut into pieces about
/// SMOOTH_STEP_PX long: centripetal Catmull-Rom, which passes through every
/// sample and never loops or overshoots at a sharp turn. Width is
/// interpolated linearly. Drawing only; the samples are what is stored.
fn smooth(pts: &[(Pos2, f32)]) -> Vec<(Pos2, f32)> {
    if pts.len() < 3 {
        return pts.to_vec();
    }
    let at = |i: isize| pts[i.clamp(0, pts.len() as isize - 1) as usize];
    let mut out = Vec::with_capacity(pts.len() * 4);
    for i in 0..pts.len() - 1 {
        let (p0, p1, p2, p3) = (at(i as isize - 1).0, at(i as isize).0, at(i as isize + 1).0, at(i as isize + 2).0);
        let (h1, h2) = (pts[i].1, pts[i + 1].1);
        out.push(pts[i]);
        let len = (p2 - p1).length();
        // The curve runs longer than the straight line between samples.
        let n = (len * 1.5 / SMOOTH_STEP_PX).ceil() as usize;
        if n < 2 {
            continue;
        }
        // Knot spacing by the square root of distance (centripetal).
        let knot = |a: Pos2, b: Pos2| (b - a).length().sqrt().max(1e-4);
        let (t1, t2, t3) = (knot(p0, p1), knot(p1, p2), knot(p2, p3));
        let (t0, t1, t2, t3) = (0.0, t1, t1 + t2, t1 + t2 + t3);
        let lerp = |a: Pos2, b: Pos2, ta: f32, tb: f32, t: f32| {
            let w = (t - ta) / (tb - ta);
            a + (b - a) * w
        };
        for k in 1..n {
            let t = t1 + (t2 - t1) * k as f32 / n as f32;
            let a1 = lerp(p0, p1, t0, t1, t);
            let a2 = lerp(p1, p2, t1, t2, t);
            let a3 = lerp(p2, p3, t2, t3, t);
            let b1 = lerp(a1, a2, t0, t2, t);
            let b2 = lerp(a2, a3, t1, t3, t);
            let c = lerp(b1, b2, t1, t2, t);
            let f = k as f32 / n as f32;
            out.push((c, h1 + (h2 - h1) * f));
        }
    }
    out.push(pts[pts.len() - 1]);
    out
}

/// A half circle at a stroke's end, facing `out`.
fn cap(mesh: &mut Mesh, p: Pos2, out: Vec2, (outer, inner, cover): (f32, f32, f32), c: [u8; 3], look: Look) {
    let a = look.alpha_at(p) * cover;
    let n = out.rot90();
    let center = mesh.vertices.len() as u32;
    mesh.colored_vertex(p, color(c, a));
    for step in 0..=CAP_STEPS {
        let t = std::f32::consts::PI * step as f32 / CAP_STEPS as f32;
        let d = n * t.cos() + out * t.sin();
        mesh.colored_vertex(p + d * inner, color(c, a));
        mesh.colored_vertex(p + d * outer, color(c, 0.0));
    }
    for step in 0..CAP_STEPS as u32 {
        let (i0, o0, i1, o1) = (center + 1 + 2 * step, center + 2 + 2 * step, center + 3 + 2 * step, center + 4 + 2 * step);
        mesh.add_triangle(center, i0, i1);
        mesh.add_triangle(i0, o0, i1);
        mesh.add_triangle(i1, o0, o1);
    }
}

/// A single dab: two caps back to back.
fn disc(mesh: &mut Mesh, p: Pos2, widths: (f32, f32, f32), c: [u8; 3], look: Look) {
    cap(mesh, p, vec2(1.0, 0.0), widths, c, look);
    cap(mesh, p, vec2(-1.0, 0.0), widths, c, look);
}


/// The lasso's strokes, lit in `color` beneath their ink.
pub fn paint_picked(painter: &egui::Painter, drawing: &Drawing, idx: &[usize], place: Place, color: Color32) {
    let pm = drawing.pressure_max();
    for &i in idx {
        let Some(st) = drawing.strokes.get(i) else { continue };
        let mut b = drawing.brush(st.brush);
        if b.is_eraser() {
            continue;
        }
        b.color = [color.r(), color.g(), color.b()];
        b.radius += 3.0 / place.px_per_local.max(1e-3);
        b.feather = 0.6;
        b.curve = pressure_curve(false, 1.0);
        let mesh = stroke_mesh(&st.samples(pm), &b, place, Look { opacity: 0.45, fade: None });
        painter.add(egui::Shape::mesh(mesh));
    }
}

/// A stroke being drawn, with the brush it started with.
#[derive(Debug, Clone)]
pub struct Live {
    pub rel: String,
    pub samples: Vec<Sample>,
    pub brush: Brush,
}

/// The kinds of brush: one round brush, its edge softer or harder.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum BrushKind {
    #[default]
    Pen,
    Pencil,
    Marker,
    Soft,
}

impl BrushKind {
    pub const ALL: [BrushKind; 4] = [BrushKind::Pen, BrushKind::Pencil, BrushKind::Marker, BrushKind::Soft];

    pub fn name(self) -> &'static str {
        match self {
            BrushKind::Pen => "pen",
            BrushKind::Pencil => "pencil",
            BrushKind::Marker => "marker",
            BrushKind::Soft => "soft",
        }
    }

    /// The share of the half width that fades out.
    fn feather(self) -> f32 {
        match self {
            BrushKind::Pen => 0.0,
            BrushKind::Pencil => 0.45,
            BrushKind::Marker => 0.1,
            BrushKind::Soft => 1.0,
        }
    }
}

/// Pressure to width as 17 knots: off is full width whatever the
/// pressure; on is `pressure^response` (1 straight, below 1 softer, so a
/// light touch is wider; above 1 firmer). No floor: no pressure, no width.
pub fn pressure_curve(on: bool, response: f32) -> Vec<u32> {
    if !on {
        return vec![65535; CURVE_KNOTS];
    }
    if (response - 1.0).abs() < 1e-3 {
        return identity_curve();
    }
    let g = response.clamp(0.1, 10.0);
    (0..CURVE_KNOTS).map(|i| ((i as f32 / (CURVE_KNOTS - 1) as f32).powf(g) * 65535.0).round() as u32).collect()
}

/// The brush as the toolbar sets it.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(default)]
pub struct PenSettings {
    pub color: [u8; 3],
    /// The stroke's width on screen, in px, at full pressure.
    pub size_px: f32,
    pub kind: BrushKind,
    /// Whether pressure sets the width.
    pub pressure: bool,
    /// How width follows pressure: `pressure^response`.
    pub response: f32,
}

impl Default for PenSettings {
    fn default() -> Self {
        PenSettings { color: [0x1c, 0x1c, 0x1c], size_px: 4.0, kind: BrushKind::Pen, pressure: true, response: 1.0 }
    }
}

impl PenSettings {
    /// The brush for a page drawn at `px_per_local`: its radius in the
    /// note's units, rounded so the same setting is the same brush.
    pub fn brush(&self, px_per_local: f32) -> Brush {
        let radius = (self.size_px / 2.0 / px_per_local.max(1e-3) * 1000.0).round() / 1000.0;
        Brush {
            id: 0,
            description: self.kind.name().into(),
            color: self.color,
            radius,
            feather: self.kind.feather(),
            curve: pressure_curve(self.pressure, self.response),
        }
    }
}

/// What the eraser does.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Eq, Default)]
#[serde(rename_all = "lowercase")]
pub enum EraseMode {
    /// Drawn as a stroke of its own that masks out what is under it: the
    /// strokes stay as they were, any width of them can be taken away,
    /// and a soft or light pass fades ink instead of cutting it.
    #[default]
    Mask,
    /// Cuts the strokes it passes over into pieces.
    Partial,
    /// Takes away every stroke it touches.
    Whole,
}

/// The eraser as the toolbar sets it.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(default)]
pub struct EraserSettings {
    /// Its width on screen, in px, at full pressure.
    pub size_px: f32,
    /// Whether pressure sets its width.
    pub pressure: bool,
    pub mode: EraseMode,
}

impl Default for EraserSettings {
    fn default() -> Self {
        EraserSettings { size_px: 24.0, pressure: false, mode: EraseMode::Mask }
    }
}

impl EraserSettings {
    /// The mask eraser's brush on a page drawn at `px_per_local`.
    pub fn brush(&self, px_per_local: f32) -> Brush {
        let radius = (self.size_px / 2.0 / px_per_local.max(1e-3) * 1000.0).round() / 1000.0;
        Brush {
            id: 0,
            description: ERASER.into(),
            color: [255, 255, 255],
            radius,
            feather: 0.15,
            curve: pressure_curve(self.pressure, 1.0),
        }
    }

    /// Its radius on screen at `pressure`.
    pub fn radius_px(&self, pressure: f32) -> f32 {
        let k = if self.pressure { pressure.clamp(0.0, 1.0) } else { 1.0 };
        (self.size_px / 2.0 * k).max(1.0)
    }
}

/// The text tool's type: the face and the body size on a page
/// `REF_PAGE_PX` wide.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct TextSettings {
    pub font: String,
    pub size: f32,
}

impl Default for TextSettings {
    fn default() -> Self {
        TextSettings { font: "Georgia".into(), size: 18.2 }
    }
}

/// Every tool's settings and the favourite colours, kept per vault.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
#[serde(default)]
pub struct ToolPrefs {
    pub pen: PenSettings,
    pub eraser: EraserSettings,
    pub text: TextSettings,
    pub favorites: Vec<[u8; 3]>,
}

fn prefs_path(root: &Path) -> PathBuf {
    root.join(tapestry_vault::journal::DIR).join("tools.json")
}

impl ToolPrefs {
    pub fn load(root: &Path) -> ToolPrefs {
        std::fs::read(prefs_path(root)).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, root: &Path) -> std::io::Result<()> {
        let path = prefs_path(root);
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, serde_json::to_vec_pretty(self).map_err(std::io::Error::other)?)?;
        std::fs::rename(tmp, path)
    }
}

/// How far `p` is from the segment `a`–`b`.
fn segment_distance(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * t - p).length()
}

/// Whether a stroke's line passes within `reach` of `at`.
fn touches(samples: &[Sample], at: Vec2, reach: f32) -> bool {
    match samples {
        [] => false,
        [one] => (one.pos - at).length() <= reach,
        _ => samples.windows(2).any(|w| segment_distance(at, w[0].pos, w[1].pos) <= reach),
    }
}

fn lerp_sample(a: &Sample, b: &Sample, t: f32) -> Sample {
    let l = |x: f32, y: f32| x + (y - x) * t;
    Sample {
        pos: a.pos + (b.pos - a.pos) * t,
        pressure: l(a.pressure, b.pressure),
        tilt: [l(a.tilt[0], b.tilt[0]), l(a.tilt[1], b.tilt[1])],
        rotation: l(a.rotation, b.rotation),
        tangential: l(a.tangential, b.tangential),
        time: a.time + (b.time - a.time) * t as f64,
    }
}

/// The samples with points put in between so none is more than `step`
/// from the next (an eraser cuts between samples, not only at them).
fn densify(samples: &[Sample], step: f32) -> Vec<Sample> {
    let mut out = Vec::with_capacity(samples.len());
    for w in samples.windows(2) {
        out.push(w[0]);
        let n = (((w[1].pos - w[0].pos).length() / step).ceil() as usize).min(400);
        for k in 1..n {
            out.push(lerp_sample(&w[0], &w[1], k as f32 / n as f32));
        }
    }
    out.extend(samples.last().copied());
    out
}

/// Whether `p` is inside the polygon `poly`.
fn inside(p: Vec2, poly: &[Vec2]) -> bool {
    let mut odd = false;
    let mut j = poly.len().wrapping_sub(1);
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            odd = !odd;
        }
        j = i;
    }
    odd
}

/// One undo step: a cel's drawing as it was, or (a change to the layers or
/// frames) the whole document.
#[derive(Debug)]
enum Step {
    Cel { rel: String, cel: u32, before: Drawing },
    Doc { rel: String, before: Option<Document> },
}

/// The pen and every loaded note's ink.
#[derive(Default)]
pub struct Ink {
    /// The pen is down: a primary drag on a card draws instead of moving it.
    pub pen: bool,
    pub prefs: ToolPrefs,
    root: Option<PathBuf>,
    /// Loaded documents by rel (`None`: no ink file).
    docs: HashMap<String, Option<Document>>,
    pub live: Option<Live>,
    /// Each change as it was before, most recent last, for undo.
    history: Vec<Step>,
    /// Counts each cel's changes (by rel and cel id), for its tiles.
    gens: HashMap<(String, u32), u64>,
    /// Counts vaults opened, so a note in another vault never passes for
    /// one already drawn.
    epoch: u64,
    /// Documents changed but not saved (the frame shown, a slider moving).
    dirty: std::collections::HashSet<String>,
    /// The last write that failed, for the toolbar.
    pub error: Option<String>,
    /// The pen's last reported force, when it reports one.
    pub force: Option<f32>,
    /// Each loaded file's modified time as last read or written, to see a
    /// drawing another device synced in.
    stamps: HashMap<String, Option<std::time::SystemTime>>,
    checked: Option<std::time::Instant>,
}

fn modified(root: &Path, rel: &str) -> Option<std::time::SystemTime> {
    std::fs::metadata(ink_path(root, rel)).ok()?.modified().ok()
}

impl Ink {
    /// Points the store at a vault; another root forgets every layer.
    pub fn set_root(&mut self, root: Option<&Path>) {
        if self.root.as_deref() != root {
            self.root = root.map(Path::to_path_buf);
            self.docs.clear();
            self.stamps.clear();
            self.live = None;
            self.history.clear();
            self.dirty.clear();
            self.epoch += 1;
            self.prefs = self.root.as_deref().map(ToolPrefs::load).unwrap_or_default();
        }
    }

    /// Keeps the tool settings with the vault.
    pub fn save_prefs(&mut self) {
        if let Some(root) = self.root.clone()
            && let Err(e) = self.prefs.save(&root)
        {
            self.error = Some(format!("Couldn’t save the tool settings: {e}"));
        }
    }

    /// `rel`'s document, loaded from its file the first time.
    pub fn doc(&mut self, rel: &str) -> Option<&Document> {
        let root = self.root.clone()?;
        if !self.docs.contains_key(rel) {
            self.stamps.insert(rel.to_owned(), modified(&root, rel));
        }
        self.docs.entry(rel.to_owned()).or_insert_with(|| load(&root, rel)).as_ref()
    }

    /// Reads again, at most once a second, every loaded drawing whose file
    /// changed under it (synced in from another device), unless it is being
    /// drawn on. Its undo steps go: they belong to the old drawing.
    pub fn reload_changed(&mut self) {
        if self.checked.is_some_and(|t| t.elapsed() < std::time::Duration::from_secs(1)) {
            return;
        }
        self.checked = Some(std::time::Instant::now());
        let Some(root) = self.root.clone() else { return };
        let busy = self.live.as_ref().map(|l| l.rel.clone());
        let changed: Vec<String> = self
            .docs
            .keys()
            .filter(|rel| Some(*rel) != busy.as_ref() && !self.dirty.contains(*rel))
            .filter(|rel| self.stamps.get(*rel).is_some_and(|s| *s != modified(&root, rel)))
            .cloned()
            .collect();
        // Loaded for drawing without a look at the file's time: from now.
        let unstamped: Vec<String> = self.docs.keys().filter(|r| !self.stamps.contains_key(*r)).cloned().collect();
        for rel in unstamped {
            self.stamps.insert(rel.clone(), modified(&root, &rel));
        }
        for rel in changed {
            let fresh = load(&root, &rel);
            let old = self.docs.remove(&rel).flatten();
            for cel in old.iter().chain(fresh.iter()).flat_map(|d| d.cels.iter()) {
                *self.gens.entry((rel.clone(), cel.id)).or_insert(0) += 1;
            }
            self.history.retain(|step| match step {
                Step::Cel { rel: r, .. } | Step::Doc { rel: r, .. } => *r != rel,
            });
            self.stamps.insert(rel.clone(), modified(&root, &rel));
            self.docs.insert(rel, fresh);
        }
    }

    /// A document already loaded by [`Ink::doc`].
    pub fn doc_get(&self, rel: &str) -> Option<&Document> {
        self.docs.get(rel).and_then(Option::as_ref)
    }

    fn doc_mut(&mut self, rel: &str) -> Option<&mut Document> {
        let root = self.root.clone()?;
        let slot = self.docs.entry(rel.to_owned()).or_insert_with(|| load(&root, rel));
        Some(slot.get_or_insert_with(Document::default))
    }

    /// The active layer's drawing at the frame shown, loading the file.
    pub fn layer(&mut self, rel: &str) -> Option<&Drawing> {
        self.doc(rel)?.active_drawing()
    }

    /// [`Ink::layer`] for a document already loaded.
    pub fn get(&self, rel: &str) -> Option<&Drawing> {
        self.doc_get(rel)?.active_drawing()
    }

    /// A cel's drawing, by id.
    pub fn cel(&self, rel: &str, id: u32) -> Option<&Drawing> {
        self.doc_get(rel)?.cel_by_id(id).map(|c| &c.drawing)
    }

    /// How many times a cel has changed (or its vault been opened).
    pub fn cel_generation(&self, rel: &str, id: u32) -> u64 {
        (self.epoch << 40) | self.gens.get(&(rel.to_owned(), id)).copied().unwrap_or(0)
    }

    pub fn root(&self) -> Option<&Path> {
        self.root.as_deref()
    }

    /// The active cel's drawing to change, made when there is none.
    fn layer_mut(&mut self, rel: &str) -> Option<&mut Drawing> {
        let root = self.root.clone()?;
        let Ink { docs, gens, .. } = self;
        let slot = docs.entry(rel.to_owned()).or_insert_with(|| load(&root, rel));
        let cel = slot.get_or_insert_with(Document::default).active_mut();
        *gens.entry((rel.to_owned(), cel.id)).or_insert(0) += 1;
        Some(&mut cel.drawing)
    }

    /// Notes the active cel as it is now, for undo, before a change.
    pub fn checkpoint(&mut self, rel: &str) {
        let Some(before) = self.layer_mut(rel).map(|d| d.clone()) else { return };
        let Some(cel) = self.doc_get(rel).and_then(|d| d.cel(d.layer, d.frame)).map(|c| c.id) else { return };
        self.push(Step::Cel { rel: rel.to_owned(), cel, before });
    }

    fn push(&mut self, step: Step) {
        self.history.push(step);
        if self.history.len() > HISTORY {
            self.history.remove(0);
        }
    }

    /// Saves a change made since the last checkpoint (one that changed
    /// nothing leaves no undo step).
    pub fn commit(&mut self, rel: &str) {
        let now = self.get(rel).cloned().unwrap_or_default();
        if let Some(Step::Cel { rel: r, before, .. }) = self.history.last()
            && r == rel
            && *before == now
        {
            self.history.pop();
            return;
        }
        self.store(rel);
    }

    /// The active cel as of the last checkpoint, for a change redone from
    /// it each frame (a lasso move).
    pub fn base(&self, rel: &str) -> Option<Drawing> {
        let id = self.doc_get(rel).and_then(|d| d.cel(d.layer, d.frame)).map(|c| c.id)?;
        match self.history.last() {
            Some(Step::Cel { rel: r, cel, before }) if r == rel && *cel == id => Some(before.clone()),
            _ => None,
        }
    }

    /// Changes the active cel in memory (saved by `commit`).
    pub fn edit(&mut self, rel: &str, f: impl FnOnce(&mut Drawing)) {
        if let Some(layer) = self.layer_mut(rel) {
            f(layer);
        }
    }

    /// Changes the layers or frames as one undo step, and saves.
    pub fn doc_edit(&mut self, rel: &str, f: impl FnOnce(&mut Document)) {
        let before = self.doc(rel).cloned();
        let Some(doc) = self.doc_mut(rel) else { return };
        f(doc);
        doc.fix();
        let changed = before.as_ref() != Some(&*doc);
        if changed {
            self.push(Step::Doc { rel: rel.to_owned(), before });
            self.store(rel);
        }
    }

    /// Changes what is shown (the frame, the active layer, visibility,
    /// opacity, the speed): no undo step, saved by [`Ink::flush`].
    pub fn doc_set(&mut self, rel: &str, f: impl FnOnce(&mut Document)) {
        let Some(doc) = self.doc_mut(rel) else { return };
        let before = doc.clone();
        f(doc);
        doc.fix();
        if *doc != before {
            self.dirty.insert(rel.to_owned());
        }
    }

    /// Shows another frame without saving it (playback).
    pub fn show_frame(&mut self, rel: &str, frame: usize) {
        if let Some(Some(doc)) = self.docs.get_mut(rel) {
            doc.frame = frame.min(doc.frames.saturating_sub(1));
        }
    }

    /// Marks a document to be saved by [`Ink::flush`] (the frame playback
    /// stopped on).
    pub fn mark(&mut self, rel: &str) {
        if self.docs.get(rel).is_some_and(Option::is_some) {
            self.dirty.insert(rel.to_owned());
        }
    }

    /// Saves what [`Ink::doc_set`] changed.
    pub fn flush(&mut self) {
        for rel in std::mem::take(&mut self.dirty) {
            self.store(&rel);
        }
    }

    /// A piece of a mask eraser being drawn: added on top, so the tiles
    /// under it take it as a cheap change.
    pub fn mask_piece(&mut self, rel: &str, brush: &Brush, from: Sample, to: Sample) {
        if let Some(layer) = self.layer_mut(rel) {
            layer.add(brush, &[from, to]);
        }
    }

    /// The eraser lifts: its `pieces` become one stroke of all `samples`.
    pub fn mask_finish(&mut self, rel: &str, brush: &Brush, pieces: usize, samples: &[Sample]) {
        if let Some(layer) = self.layer_mut(rel) {
            let keep = layer.strokes.len().saturating_sub(pieces);
            layer.strokes.truncate(keep);
            if !samples.is_empty() {
                layer.add(brush, samples);
            }
        }
        self.commit(rel);
    }

    fn store(&mut self, rel: &str) {
        self.dirty.remove(rel);
        let (Some(root), Some(Some(doc))) = (self.root.clone(), self.docs.get(rel)) else {
            return;
        };
        self.error = save(&root, rel, doc).err().map(|e| format!("Couldn’t save the drawing: {e}"));
        self.stamps.insert(rel.to_owned(), modified(&root, rel));
    }

    /// Starts a stroke on a page drawn at `px_per_local`.
    pub fn begin(&mut self, rel: &str, at: Sample, px_per_local: f32) {
        let brush = self.prefs.pen.brush(px_per_local);
        self.live = Some(Live { rel: rel.to_owned(), samples: vec![at], brush });
    }

    pub fn extend(&mut self, at: Sample) {
        if let Some(live) = &mut self.live {
            live.samples.push(at);
        }
    }

    /// Ends the live stroke and saves it.
    pub fn finish(&mut self) {
        let Some(live) = self.live.take() else {
            return;
        };
        self.checkpoint(&live.rel);
        let Some(layer) = self.layer_mut(&live.rel) else {
            return;
        };
        layer.add(&live.brush, &live.samples);
        self.store(&live.rel);
    }

    /// Takes back the last change this session (a stroke, an erase, a
    /// lasso move, delete or recolour, or a change to layers or frames).
    pub fn undo(&mut self) -> bool {
        let Some(step) = self.history.pop() else {
            return false;
        };
        match step {
            Step::Cel { rel, cel, before } => {
                let Some(Some(doc)) = self.docs.get_mut(&rel) else { return false };
                if let Some(c) = doc.cels.iter_mut().find(|c| c.id == cel) {
                    c.drawing = before;
                }
                *self.gens.entry((rel.clone(), cel)).or_insert(0) += 1;
                self.store(&rel);
            }
            Step::Doc { rel, before } => {
                let doc = before.unwrap_or_default();
                for c in &doc.cels {
                    *self.gens.entry((rel.clone(), c.id)).or_insert(0) += 1;
                }
                self.docs.insert(rel.clone(), Some(doc));
                self.store(&rel);
            }
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::pos2;

    /// The drawing on a saved note's active layer and frame.
    fn drawn(root: &Path, rel: &str) -> Drawing {
        load(root, rel).and_then(|d| d.active_drawing().cloned()).unwrap_or_default()
    }

    fn s(x: f32, y: f32, p: f32) -> Sample {
        Sample::at(vec2(x, y), p)
    }

    fn temp_root(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tapestry-ink-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn strokes_round_trip_through_their_deltas() {
        let samples = vec![s(10.0, 20.0, 0.5), s(10.5, 21.25, 0.75), s(30.0, -4.0, 1.0)];
        let stroke = Stroke::encode(1, &samples);
        assert_eq!(stroke.pts.len(), 9);
        let back = stroke.samples(PRESSURE_MAX);
        for (a, b) in samples.iter().zip(&back) {
            assert!((a.pos - b.pos).length() < 0.06, "{a:?} {b:?}");
            assert!((a.pressure - b.pressure).abs() < 1e-4);
        }
        // After the first, deltas are small numbers: minimal instructions.
        assert_eq!(&stroke.pts[3..6], &[5, 13, 16383]);
    }

    #[test]
    fn repeated_samples_are_stored_once() {
        let stroke = Stroke::encode(1, &[s(1.0, 1.0, 1.0), s(1.0, 1.0, 1.0), s(2.0, 1.0, 1.0)]);
        assert_eq!(stroke.samples(PRESSURE_MAX).len(), 2);
    }

    #[test]
    fn a_drawing_saves_and_loads_beside_the_vault_journal() {
        let root = temp_root("save");
        let mut d = Drawing::default();
        d.add(&Brush::pen(), &[s(0.0, 0.0, 1.0), s(5.0, 5.0, 1.0)]);
        d.z = -1;
        let doc = Document::from_drawing(d);
        save(&root, "Folder/Idea.md", &doc).unwrap();
        assert!(root.join(".tapestry/ink/Folder/Idea.md.json").is_file());
        assert_eq!(load(&root, "Folder/Idea.md"), Some(doc));
        assert_eq!(load(&root, "Missing.md"), None);
    }

    #[test]
    fn a_file_from_before_layers_opens_as_the_first_layers_first_frame() {
        let root = temp_root("old-file");
        let mut d = Drawing::default();
        d.add(&Brush::pen(), &[s(0.0, 0.0, 1.0), s(5.0, 5.0, 1.0)]);
        let path = ink_path(&root, "Old.md");
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, serde_json::to_string(&d).unwrap()).unwrap();
        let doc = load(&root, "Old.md").unwrap();
        assert_eq!((doc.layers.len(), doc.frames, doc.text_z), (1, 1, 0), "one layer over the text");
        assert_eq!(doc.active_drawing(), Some(&d));
    }

    #[test]
    fn an_eraser_cuts_a_stroke_in_two_or_takes_it_whole() {
        let line = [s(0.0, 0.0, 1.0), s(100.0, 0.0, 1.0)];
        let mut d = Drawing::default();
        d.add(&Brush::pen(), &line);
        // Partial: a hole in the middle, two pieces either side of it.
        assert!(d.erase(vec2(50.0, 0.0), 5.0, false));
        assert_eq!(d.strokes.len(), 2);
        let pm = d.pressure_max();
        let ends: Vec<(f32, f32)> = d
            .strokes
            .iter()
            .map(|st| {
                let ss = st.samples(pm);
                (ss[0].pos.x, ss.last().unwrap().pos.x)
            })
            .collect();
        assert!(ends[0].0 < 1.0 && ends[0].1 < 45.0, "{ends:?}");
        assert!(ends[1].0 > 55.0 && ends[1].1 > 99.0, "{ends:?}");
        // Missing everything changes nothing.
        assert!(!d.erase(vec2(50.0, 40.0), 5.0, false));
        // Whole: a touch takes the stroke it lands on.
        assert!(d.erase(vec2(90.0, 0.0), 1.0, true));
        assert_eq!(d.strokes.len(), 1);
    }

    #[test]
    fn a_lasso_picks_moves_recolours_and_deletes_and_undo_takes_each_back() {
        let root = temp_root("lasso");
        let mut ink = Ink::default();
        ink.set_root(Some(&root));
        for y in [0.0, 50.0] {
            ink.begin("A.md", s(0.0, y, 1.0), 1.0);
            ink.extend(s(20.0, y, 1.0));
            ink.finish();
        }
        // A loop round the first stroke only.
        let poly = [vec2(-5.0, -5.0), vec2(25.0, -5.0), vec2(25.0, 5.0), vec2(-5.0, 5.0)];
        let picked = ink.get("A.md").unwrap().pick(&poly);
        assert_eq!(picked, [0]);
        // A move, redone from its start each frame, lands once.
        ink.checkpoint("A.md");
        for dx in [3.0, 7.0, 10.0] {
            let base = ink.base("A.md").unwrap();
            ink.edit("A.md", |d| {
                *d = base;
                d.shift(&picked, vec2(dx, 0.0));
            });
        }
        ink.commit("A.md");
        let d = drawn(&root, "A.md");
        assert_eq!(d.strokes[0].samples(d.pressure_max())[0].pos, vec2(10.0, 0.0));
        assert_eq!(d.strokes[1].samples(d.pressure_max())[0].pos, vec2(0.0, 50.0), "the other stays");
        // Recolour, then delete.
        ink.checkpoint("A.md");
        ink.edit("A.md", |d| d.recolor(&picked, [255, 0, 0]));
        ink.commit("A.md");
        let d = ink.get("A.md").unwrap();
        assert_eq!(d.brush(d.strokes[0].brush).color, [255, 0, 0]);
        assert_ne!(d.brush(d.strokes[1].brush).color, [255, 0, 0]);
        ink.checkpoint("A.md");
        ink.edit("A.md", |d| d.remove(&picked));
        ink.commit("A.md");
        assert_eq!(drawn(&root, "A.md").strokes.len(), 1);
        // Undo: back comes the stroke, then its colour, then its place.
        assert!(ink.undo());
        assert_eq!(ink.get("A.md").unwrap().strokes.len(), 2);
        assert!(ink.undo());
        let d = ink.get("A.md").unwrap();
        assert_ne!(d.brush(d.strokes[0].brush).color, [255, 0, 0]);
        assert!(ink.undo());
        let d = drawn(&root, "A.md");
        assert_eq!(d.strokes[0].samples(d.pressure_max())[0].pos, vec2(0.0, 0.0));
        // A checkpoint that changed nothing leaves no undo step.
        ink.checkpoint("A.md");
        ink.commit("A.md");
        assert!(ink.undo(), "the second stroke");
        assert!(ink.undo(), "the first");
        assert!(!ink.undo());
    }

    #[test]
    fn brush_kinds_and_pressure_set_the_brush_and_settings_keep_with_the_vault() {
        let mut p = PenSettings::default();
        assert_eq!(p.brush(1.0).curve, identity_curve(), "the default is the straight curve");
        p.pressure = false;
        assert_eq!(p.brush(1.0).weight(0.0), 1.0, "no pressure: full width at a touch");
        p.pressure = true;
        p.response = 2.0;
        assert!((p.brush(1.0).weight(0.5) - 0.25).abs() < 0.01);
        assert_eq!(p.brush(1.0).weight(0.0), 0.0, "still no floor");
        p.kind = BrushKind::Soft;
        assert_eq!(p.brush(1.0).feather, 1.0);
        let root = temp_root("prefs");
        let mut ink = Ink::default();
        ink.set_root(Some(&root));
        ink.prefs.pen = p;
        ink.prefs.favorites.push([1, 2, 3]);
        ink.prefs.text.font = "Verdana".into();
        ink.save_prefs();
        let mut again = Ink::default();
        again.set_root(Some(&root));
        assert_eq!(again.prefs, ink.prefs);
    }

    #[test]
    fn a_lasso_takes_a_strokes_erasures_with_it_but_not_ones_shared_with_others() {
        let mut d = Drawing::default();
        let thick = Brush { radius: 5.0, ..Brush::pen() };
        d.add(&thick, &[s(0.0, 0.0, 1.0), s(40.0, 0.0, 1.0)]); // 0
        d.add(&thick, &[s(0.0, 100.0, 1.0), s(40.0, 100.0, 1.0)]); // 1
        let eraser = EraserSettings::default().brush(1.0);
        d.add(&eraser, &[s(20.0, -2.0, 1.0), s(20.0, 2.0, 1.0)]); // 2: on 0 only
        d.add(&eraser, &[s(30.0, -5.0, 1.0), s(30.0, 105.0, 1.0)]); // 3: on 0 and 1
        let around_first = [vec2(-10.0, -10.0), vec2(50.0, -10.0), vec2(50.0, 10.0), vec2(-10.0, 10.0)];
        assert_eq!(d.pick(&around_first), [0, 2]);
        assert_eq!(d.erased_by(3), [0, 1]);
        // Erasers aren't drawn, recoloured or boxed as ink.
        assert_eq!(d.bounds(&[0, 2]), d.bounds(&[0]));
    }

    #[test]
    fn layers_stack_around_the_text_and_frames_come_and_go() {
        let mut d = Document::default();
        let one = d.layer;
        d.active_mut().drawing.add(&Brush::pen(), &[s(0.0, 0.0, 1.0), s(1.0, 0.0, 1.0)]);
        // A second layer goes above the first, and is drawn on.
        let two = d.add_layer();
        assert_eq!(d.layers.iter().map(|l| l.id).collect::<Vec<_>>(), [one, two]);
        d.active_mut().drawing.add(&Brush::pen(), &[s(0.0, 5.0, 1.0), s(1.0, 5.0, 1.0)]);
        // Both over the text (text_z 0).
        let (cels, text_at) = d.stack(0);
        assert_eq!((cels.len(), text_at), (2, 0));
        // Layer one down past the text: under it now.
        d.move_layer(one, false);
        assert_eq!(d.text_z, 1);
        assert_eq!(d.stack(0).1, 1, "one cel under the text, one over");
        // And back up over it, then the text itself up over everything.
        d.move_layer(one, true);
        assert_eq!(d.text_z, 0);
        d.move_text(true);
        d.move_text(true);
        assert_eq!(d.text_z, 2);
        d.move_text(true);
        assert_eq!(d.text_z, 2, "no further than the top");
        // Hidden layers and their opacity.
        d.layers[0].visible = false;
        d.layers[1].opacity = 0.5;
        assert_eq!(d.stack(0).0.iter().map(|c| c.1).collect::<Vec<_>>(), [0.5]);
        d.layers[0].visible = true;

        // A duplicate frame copies every layer's drawing, with new ids.
        d.add_frame(true);
        assert_eq!((d.frames, d.frame), (2, 1));
        assert!(d.has_ink(one, 1) && d.has_ink(two, 1));
        let ids: std::collections::HashSet<u32> = d.cels.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), 4);
        // An empty frame between them shifts the copy along, keeping its ids.
        d.frame = 0;
        let copy_ids: Vec<u32> = d.cels.iter().filter(|c| c.frame == 1).map(|c| c.id).collect();
        d.add_frame(false);
        assert_eq!(d.frames, 3);
        assert!(!d.has_ink(one, 1));
        assert_eq!(d.cels.iter().filter(|c| c.frame == 2).map(|c| c.id).collect::<Vec<_>>(), copy_ids);
        // Deleting the empty one brings it back; the last frame is only emptied.
        d.delete_frame();
        assert_eq!(d.frames, 2);
        assert!(d.has_ink(one, 1));
        d.delete_frame();
        d.delete_frame();
        assert_eq!(d.frames, 1);
        assert!(d.cels.is_empty());
        // The last layer can't go.
        d.delete_layer(two);
        d.delete_layer(one);
        assert_eq!(d.layers.len(), 1);
    }

    #[test]
    fn strokes_go_to_the_active_layer_and_frame_and_undo_covers_layers_too() {
        let root = temp_root("layers");
        let mut ink = Ink::default();
        ink.set_root(Some(&root));
        ink.begin("A.md", s(0.0, 0.0, 1.0), 1.0);
        ink.extend(s(9.0, 0.0, 1.0));
        ink.finish();
        ink.doc_edit("A.md", |d| {
            d.add_layer();
        });
        ink.begin("A.md", s(0.0, 9.0, 1.0), 1.0);
        ink.extend(s(9.0, 9.0, 1.0));
        ink.finish();
        let doc = load(&root, "A.md").unwrap();
        assert_eq!(doc.layers.len(), 2);
        assert!(doc.has_ink(doc.layers[0].id, 0) && doc.has_ink(doc.layers[1].id, 0));
        // Showing another frame isn't an undo step, and draws there.
        ink.doc_edit("A.md", |d| d.add_frame(false));
        ink.begin("A.md", s(0.0, 20.0, 1.0), 1.0);
        ink.extend(s(9.0, 20.0, 1.0));
        ink.finish();
        let doc = ink.doc_get("A.md").unwrap();
        assert_eq!((doc.frames, doc.frame), (2, 1));
        assert!(doc.has_ink(doc.layer, 1));
        // Undo: the stroke, the frame, the second layer's stroke, the layer.
        assert!(ink.undo());
        assert!(!ink.doc_get("A.md").unwrap().has_ink(ink.doc_get("A.md").unwrap().layer, 1));
        assert!(ink.undo());
        assert_eq!(ink.doc_get("A.md").unwrap().frames, 1);
        assert!(ink.undo());
        assert!(ink.undo());
        assert_eq!(drawn(&root, "A.md").strokes.len(), 1);
        assert_eq!(load(&root, "A.md").unwrap().layers.len(), 1);
    }

    #[test]
    fn the_store_draws_saves_and_undoes() {
        let root = temp_root("store");
        let mut ink = Ink::default();
        ink.set_root(Some(&root));
        assert!(ink.layer("A.md").is_none());
        ink.begin("A.md", s(0.0, 0.0, 1.0), 1.0);
        ink.extend(s(10.0, 0.0, 1.0));
        ink.finish();
        assert_eq!(ink.layer("A.md").unwrap().strokes.len(), 1);
        assert_eq!(drawn(&root, "A.md").strokes.len(), 1);
        assert!(ink.undo());
        assert!(drawn(&root, "A.md").strokes.is_empty());
        assert!(!ink.undo());
    }

    #[test]
    fn a_new_colour_or_size_is_a_new_brush_and_the_same_one_is_reused() {
        let mut d = Drawing::default();
        let a = PenSettings::default().brush(4.0);
        let b = PenSettings { color: [255, 0, 0], ..Default::default() }.brush(4.0);
        let c = PenSettings { size_px: 12.0, ..Default::default() }.brush(4.0);
        for brush in [&a, &b, &a, &c] {
            d.add(brush, &[s(0.0, 0.0, 1.0), s(1.0, 1.0, 1.0)]);
        }
        assert_eq!(d.brushes.len(), 3);
        assert_eq!(d.strokes.iter().map(|s| s.brush).collect::<Vec<_>>(), [1, 2, 1, 3]);
        assert_eq!(d.brush(3).radius, 1.5);
    }

    #[test]
    fn a_ribbon_has_a_solid_core_and_soft_edges() {
        let place = Place::of(Rect::from_min_size(pos2(0.0, 0.0), vec2(1.0, 1.0)), 4.0);
        let mesh = stroke_mesh(&[s(0.0, 0.0, 1.0), s(20.0, 0.0, 1.0)], &Brush::pen(), place, Look::FULL);
        assert!(!mesh.is_empty());
        let alphas: Vec<u8> = mesh.vertices.iter().map(|v| v.color.a()).collect();
        assert!(alphas.contains(&255) && alphas.contains(&0));
    }

    #[test]
    fn a_fade_softens_a_layer_toward_its_edges() {
        let r = Rect::from_min_size(pos2(0.0, 0.0), vec2(200.0, 100.0));
        let look = Look { opacity: 0.35, fade: Some((r, 20.0)) };
        assert_eq!(look.alpha_at(pos2(0.0, 50.0)), 0.0);
        assert!((look.alpha_at(pos2(100.0, 50.0)) - 0.35).abs() < 1e-6);
        let mid = look.alpha_at(pos2(10.0, 50.0));
        assert!(mid > 0.0 && mid < 0.35);
    }

    #[test]
    fn width_follows_pressure_from_zero_with_no_floor() {
        let pen = Brush::pen();
        assert_eq!(pen.weight(0.0), 0.0);
        assert!((pen.weight(0.5) - 0.5).abs() < 1e-3);
        assert!((pen.weight(1.0) - 1.0).abs() < 1e-3);
        // The lightest touch has some width.
        assert!(pen.weight(1.0 / 65535.0) > 0.0);
        // A curve bends it: a soft pen widens fast at the light end.
        let soft = Brush { curve: (0..17).map(|i| ((i as f32 / 16.0).sqrt() * 65535.0) as u32).collect(), ..pen };
        assert!(soft.weight(0.25) > 0.45);
    }

    #[test]
    fn the_lightest_pressure_still_leaves_a_faint_hairline() {
        let place = Place::of(Rect::from_min_size(pos2(0.0, 0.0), vec2(1.0, 1.0)), 4.0);
        let faint = stroke_mesh(&[s(0.0, 0.0, 0.01), s(20.0, 0.0, 0.01)], &Brush::pen(), place, Look::FULL);
        let alpha = faint.vertices.iter().map(|v| v.color.a()).max().unwrap();
        assert!(alpha > 0 && alpha < 255, "{alpha}");
        // Zero pressure is no mark at all.
        let none = stroke_mesh(&[s(0.0, 0.0, 0.0), s(20.0, 0.0, 0.0)], &Brush::pen(), place, Look::FULL);
        assert!(none.is_empty());
    }

    #[test]
    fn a_pens_telemetry_is_kept_with_its_stroke() {
        let a = Sample { pos: vec2(1.0, 2.0), pressure: 0.002, tilt: [0.25, -0.5], rotation: 30.0, tangential: 0.1, time: 100.0 };
        let b = Sample { pos: vec2(3.0, 2.0), pressure: 0.6, tilt: [0.3, -0.45], rotation: 31.5, tangential: 0.1, time: 100.008 };
        let stroke = Stroke::encode(1, &[a, b]);
        let back = stroke.samples(PRESSURE_MAX);
        assert!((back[0].pressure - 0.002).abs() < 1e-4, "light touches survive");
        assert_eq!(back[1].tilt, [0.3, -0.45]);
        assert_eq!(back[1].rotation, 31.5);
        assert!((back[1].time - 0.008).abs() < 1e-9, "times start at the stroke");
        // A mouse stroke carries none of it.
        let plain = Stroke::encode(1, &[s(0.0, 0.0, 1.0), s(1.0, 0.0, 1.0)]);
        assert!(plain.t.is_empty() && plain.tilt.is_empty() && plain.rot.is_empty() && plain.tan.is_empty());
        let json = serde_json::to_string(&plain).unwrap();
        assert!(!json.contains("tilt"), "{json}");
    }

    #[test]
    fn a_first_format_file_still_reads_and_moves_up_when_drawn_on() {
        let old = r#"{"z":1,"brushes":[{"id":1,"description":"pen","color":[0,0,0],"radius":1.0,"feather":0.0}],"strokes":[{"brush":1,"pts":[0,0,255,10,0,0]}]}"#;
        let mut d: Drawing = serde_json::from_str(old).unwrap();
        assert_eq!(d.v, 1);
        assert_eq!(d.brush(1).curve, identity_curve());
        assert_eq!(d.strokes[0].samples(d.pressure_max())[0].pressure, 1.0);
        d.add(&Brush::pen(), &[s(0.0, 0.0, 0.5), s(1.0, 0.0, 0.5)]);
        assert_eq!(d.v, FORMAT);
        assert_eq!(d.strokes[0].samples(d.pressure_max())[0].pressure, 1.0);
        assert!((d.strokes[1].samples(d.pressure_max())[0].pressure - 0.5).abs() < 1e-4);
    }

    #[test]
    fn a_fast_stroke_is_drawn_as_a_curve_through_its_samples() {
        // Four samples 40 px apart around a corner, as a fast flick leaves them.
        let pts = [(pos2(0.0, 0.0), 2.0), (pos2(40.0, 0.0), 2.0), (pos2(80.0, 40.0), 2.0), (pos2(80.0, 80.0), 2.0)];
        let curve = smooth(&pts);
        assert!(curve.len() > 50, "{}", curve.len());
        // It passes through every sample...
        for p in &pts {
            assert!(curve.iter().any(|c| (c.0 - p.0).length() < 1e-3));
        }
        // ...in pieces no longer than a few px, rounding the corner gently:
        // it bulges past the samples' box by under a tenth of their spacing
        // (centripetal Catmull-Rom makes no loops or spikes).
        let longest = curve.windows(2).map(|w| (w[1].0 - w[0].0).length()).fold(0.0, f32::max);
        assert!(longest <= 2.5, "{longest}");
        let (mx, my) = curve.iter().fold((f32::MIN, f32::MAX), |(a, b), c| (a.max(c.0.x), b.min(c.0.y)));
        assert!(mx - 80.0 < 4.0 && -my < 4.0, "max x {mx}, min y {my}");
    }

    #[test]
    fn a_single_tap_leaves_a_dot() {
        let place = Place::of(Rect::from_min_size(pos2(0.0, 0.0), vec2(1.0, 1.0)), 2.0);
        assert!(!stroke_mesh(&[s(3.0, 3.0, 1.0)], &Brush::pen(), place, Look::FULL).is_empty());
    }
}
