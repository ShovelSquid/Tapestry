//! Ink drawn through a cache of tiles: each note's strokes, in order,
//! rasterized into 256 px tiles (normal strokes painted on, mask erasers
//! taking away what came before them) and shown as textures.
//!
//! The tiles form a quadtree: level `L` draws `2^L` px per page unit, and
//! each tile is four tiles of the level below it. A page is drawn from the
//! level that is at least as sharp as the screen; a tile not ready yet is
//! stood in for by its nearest drawn ancestor (or its children, zooming
//! out), stretched.
//!
//! A tile remembers which strokes it holds (their content hashes, in
//! order). When strokes are only added on top, it paints just the new ones
//! over its pixels: the last snapshot plus the changes, never a replay.
//! Any other change (undo, a move, a delete) draws the tile again, only
//! where strokes changed. Drawing runs on worker threads; a tile left
//! alone for a moment is saved to disk under the hash of what it holds,
//! so a note opened again loads its tiles instead of drawing them.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, mpsc};

use eframe::egui;
use egui::{Color32, Mesh, Rect, TextureHandle, pos2, vec2};

use super::ink::{self, Drawing, Look, Place};
use super::raster::{Blend, Pixmap};

/// A tile's side in pixels.
pub const TILE: usize = 256;
const MIN_LEVEL: i32 = -12;
const MAX_LEVEL: i32 = 12;
/// Tiles kept (textures and pixels), least recently used first out.
const MAX_TILES: usize = 192;
/// The most tiles one page draws at once; more, and it draws a level
/// coarser.
const MAX_VISIBLE: usize = 96;
const WORKERS: usize = 3;
/// How long a note is left alone before its tiles are saved.
const PERSIST_IDLE: f64 = 1.0;
/// How many levels up a missing tile looks for a stand-in.
const FALLBACK_LEVELS: i32 = 8;

/// A note (by its rel's hash), a level and a tile's place in it.
type Key = (u64, i32, i32, i32);

/// FNV-1a: a hash that is the same on every run, for file names.
#[derive(Clone, Copy)]
struct Fnv(u64);

impl Fnv {
    fn new() -> Fnv {
        Fnv(0xcbf2_9ce4_8422_2325)
    }
    fn bytes(mut self, b: &[u8]) -> Fnv {
        for x in b {
            self.0 ^= *x as u64;
            self.0 = self.0.wrapping_mul(0x0100_0000_01b3);
        }
        self
    }
    fn ints(self, v: &[i32]) -> Fnv {
        let mut h = self.bytes(&(v.len() as u32).to_le_bytes());
        for x in v {
            h = h.bytes(&x.to_le_bytes());
        }
        h
    }
}

fn rel_hash(rel: &str) -> u64 {
    Fnv::new().bytes(rel.as_bytes()).0
}

/// What a stroke looks like, as one number: its samples and its brush.
fn stroke_hash(d: &Drawing, st: &ink::Stroke) -> u64 {
    let b = d.brush(st.brush);
    let mut h = Fnv::new().ints(&st.pts).bytes(&d.pressure_max().to_le_bytes());
    h = h.bytes(b.description.as_bytes()).bytes(&b.color).bytes(&b.radius.to_le_bytes());
    h = h.bytes(&b.feather.to_le_bytes());
    for k in &b.curve {
        h = h.bytes(&k.to_le_bytes());
    }
    h.0
}

/// One note's strokes as the tiles see them: a snapshot, each stroke's
/// box (page units, its width and smoothing included) and hash.
struct Index {
    generation: u64,
    drawing: Arc<Drawing>,
    boxes: Vec<Rect>,
    hashes: Vec<u64>,
    /// When it last changed, for saving tiles once it settles.
    changed_at: f64,
}

impl Index {
    fn build(drawing: &Drawing, generation: u64, old: Option<&Index>, now: f64) -> Index {
        let pm = drawing.pressure_max();
        let mut boxes = Vec::with_capacity(drawing.strokes.len());
        let mut hashes = Vec::with_capacity(drawing.strokes.len());
        for (i, st) in drawing.strokes.iter().enumerate() {
            // An unchanged stroke keeps its box and hash.
            if let Some(o) = old
                && o.drawing.strokes.get(i) == Some(st)
                && o.drawing.brush(st.brush) == drawing.brush(st.brush)
            {
                boxes.push(o.boxes[i]);
                hashes.push(o.hashes[i]);
                continue;
            }
            let r = drawing.brush(st.brush).radius;
            let mut b = Rect::NOTHING;
            for s in st.samples(pm) {
                b.extend_with(s.pos.to_pos2());
            }
            // The curve through the samples can bow out a little past them.
            let bow = 0.05 * b.size().max_elem().max(0.0);
            boxes.push(b.expand(r + bow + 0.01));
            hashes.push(stroke_hash(drawing, st));
        }
        Index { generation, drawing: Arc::new(drawing.clone()), boxes, hashes, changed_at: now }
    }

    /// The strokes a page rect touches, in order.
    fn within(&self, r: Rect) -> Vec<usize> {
        (0..self.boxes.len()).filter(|&i| self.boxes[i].intersects(r)).collect()
    }

    fn bounds(&self) -> Rect {
        self.boxes.iter().fold(Rect::NOTHING, |a, b| a.union(*b))
    }
}

/// A tile's page rect.
fn tile_rect(level: i32, x: i32, y: i32) -> Rect {
    let size = TILE as f32 / 2f32.powi(level);
    Rect::from_min_size(pos2(x as f32 * size, y as f32 * size), vec2(size, size))
}

/// Where a tile's page units land in its pixels.
fn tile_place(level: i32, x: i32, y: i32) -> Place {
    let t = TILE as f32;
    Place { origin: pos2(-(x as f32) * t, -(y as f32) * t), px_per_local: 2f32.powi(level), rot: egui::emath::Rot2::IDENTITY }
}

/// Draws strokes `idx` of `d` into a tile, over `base` when given.
fn render(d: &Drawing, idx: &[usize], level: i32, x: i32, y: i32, base: Option<&[u8]>) -> Vec<u8> {
    let mut pix = base.map_or_else(|| Pixmap::new(TILE), |b| Pixmap::from_bytes(TILE, b));
    let place = tile_place(level, x, y);
    let pm = d.pressure_max();
    for &i in idx {
        let Some(st) = d.strokes.get(i) else { continue };
        let brush = d.brush(st.brush);
        let mesh = ink::stroke_mesh(&st.samples(pm), &brush, place, Look::FULL);
        pix.fill(&mesh, egui::Vec2::ZERO, if brush.is_eraser() { Blend::Out } else { Blend::Over });
    }
    pix.to_bytes()
}

fn tile_file(root: &Path, rel_hash: u64, level: i32, x: i32, y: i32, stamp: u64) -> PathBuf {
    root.join(tapestry_vault::journal::DIR)
        .join("ink-tiles")
        .join(format!("{rel_hash:016x}"))
        .join(format!("{level}_{x}_{y}_{stamp:016x}.png"))
}

fn write_png(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("png.tmp");
    {
        let file = std::io::BufWriter::new(std::fs::File::create(&tmp)?);
        let mut enc = png::Encoder::new(file, TILE as u32, TILE as u32);
        enc.set_color(png::ColorType::Rgba);
        enc.set_depth(png::BitDepth::Eight);
        let mut w = enc.write_header().map_err(std::io::Error::other)?;
        w.write_image_data(bytes).map_err(std::io::Error::other)?;
    }
    std::fs::rename(tmp, path)
}

fn read_png(path: &Path) -> Option<Vec<u8>> {
    let file = std::io::BufReader::new(std::fs::File::open(path).ok()?);
    let mut reader = png::Decoder::new(file).read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    (info.width as usize == TILE && info.height as usize == TILE && info.buffer_size() == TILE * TILE * 4)
        .then(|| buf[..info.buffer_size()].to_vec())
}

/// Work for the drawing threads.
enum Work {
    Draw {
        key: Key,
        drawing: Arc<Drawing>,
        /// The strokes to draw, over `base` when there is one.
        idx: Vec<usize>,
        base: Option<Arc<Vec<u8>>>,
        /// What the tile holds when done.
        list: Vec<u64>,
        stamp: u64,
        /// Where a saved copy would be (tried before drawing from nothing).
        file: Option<PathBuf>,
    },
    Save {
        pixels: Arc<Vec<u8>>,
        file: PathBuf,
        old: Option<PathBuf>,
    },
}

struct Done {
    key: Key,
    list: Vec<u64>,
    stamp: u64,
    pixels: Arc<Vec<u8>>,
    /// Loaded from (so already saved at) this file.
    file: Option<PathBuf>,
}

fn work(w: Work) -> Option<Done> {
    match w {
        Work::Draw { key, drawing, idx, base, list, stamp, file } => {
            let (_, level, x, y) = key;
            if base.is_none()
                && let Some(f) = &file
                && let Some(bytes) = read_png(f)
            {
                return Some(Done { key, list, stamp, pixels: Arc::new(bytes), file: Some(f.clone()) });
            }
            let pixels = render(&drawing, &idx, level, x, y, base.as_deref().map(Vec::as_slice));
            Some(Done { key, list, stamp, pixels: Arc::new(pixels), file: None })
        }
        Work::Save { pixels, file, old } => {
            if write_png(&file, &pixels).is_ok()
                && let Some(old) = old
                && old != file
            {
                let _ = std::fs::remove_file(old);
            }
            None
        }
    }
}

struct Queue {
    jobs: Mutex<VecDeque<Work>>,
    ready: Condvar,
}

struct Workers {
    queue: Arc<Queue>,
    done: mpsc::Receiver<Done>,
}

impl Workers {
    fn start(ctx: &egui::Context) -> Workers {
        let queue = Arc::new(Queue { jobs: Mutex::new(VecDeque::new()), ready: Condvar::new() });
        let (tx, done) = mpsc::channel();
        for n in 0..WORKERS {
            let (queue, tx, ctx) = (queue.clone(), tx.clone(), ctx.clone());
            let _ = std::thread::Builder::new().name(format!("ink-tiles-{n}")).spawn(move || {
                loop {
                    let job = {
                        let Ok(mut jobs) = queue.jobs.lock() else { return };
                        loop {
                            // Newest first: what is on screen now.
                            if let Some(j) = jobs.pop_back() {
                                break j;
                            }
                            jobs = match queue.ready.wait(jobs) {
                                Ok(j) => j,
                                Err(_) => return,
                            };
                        }
                    };
                    if let Some(d) = work(job) {
                        if tx.send(d).is_err() {
                            return;
                        }
                        ctx.request_repaint();
                    }
                }
            });
        }
        Workers { queue, done }
    }

    fn push(&self, w: Work, urgent: bool) {
        if let Ok(mut jobs) = self.queue.jobs.lock() {
            if urgent {
                jobs.push_back(w);
            } else {
                jobs.push_front(w);
            }
        }
        self.queue.ready.notify_one();
    }
}

struct Entry {
    texture: Option<TextureHandle>,
    list: Vec<u64>,
    stamp: u64,
    pixels: Option<Arc<Vec<u8>>>,
    /// The file it is saved at, if any.
    file: Option<PathBuf>,
    used: u64,
}

/// Every note's tiles.
#[derive(Default)]
pub struct Tiles {
    indexes: HashMap<String, Index>,
    entries: HashMap<Key, Entry>,
    pending: HashSet<Key>,
    workers: Option<Workers>,
    /// Draw on the calling thread (tests): every tile is ready at once.
    pub inline: bool,
    frame: u64,
    received: u64,
}

impl Tiles {
    /// Tiles drawn on the calling thread.
    pub fn inline() -> Tiles {
        Tiles { inline: true, ..Tiles::default() }
    }

    fn take_done(&mut self, ctx: &egui::Context) {
        let pass = ctx.cumulative_pass_nr();
        if self.received == pass + 1 {
            return;
        }
        self.received = pass + 1;
        self.frame += 1;
        let Some(w) = &self.workers else { return };
        let done: Vec<Done> = w.done.try_iter().collect();
        for d in done {
            self.land(ctx, d);
        }
    }

    fn land(&mut self, ctx: &egui::Context, d: Done) {
        self.pending.remove(&d.key);
        let image = egui::ColorImage::from_rgba_premultiplied([TILE, TILE], &d.pixels);
        let name = format!("ink-tile-{:?}", d.key);
        let frame = self.frame;
        let e = self.entries.entry(d.key).or_insert_with(|| Entry {
            texture: None,
            list: Vec::new(),
            stamp: 0,
            pixels: None,
            file: None,
            used: frame,
        });
        match &mut e.texture {
            Some(t) => t.set(image, egui::TextureOptions::LINEAR),
            None => e.texture = Some(ctx.load_texture(name, image, egui::TextureOptions::LINEAR)),
        }
        e.list = d.list;
        e.stamp = d.stamp;
        e.pixels = Some(d.pixels);
        if d.file.is_some() {
            e.file = d.file;
        }
    }

    fn send(&mut self, ctx: &egui::Context, w: Work, urgent: bool) {
        if self.inline {
            if let Some(d) = work(w) {
                self.land(ctx, d);
            }
            return;
        }
        let workers = self.workers.get_or_insert_with(|| Workers::start(ctx));
        workers.push(w, urgent);
    }

    /// Draws `rel`'s ink through `place`, within `clip`.
    #[allow(clippy::too_many_arguments)]
    pub fn paint(
        &mut self,
        ctx: &egui::Context,
        painter: &egui::Painter,
        rel: &str,
        drawing: &Drawing,
        generation: u64,
        root: Option<&Path>,
        place: Place,
        clip: Rect,
        look: Look,
        now: f64,
    ) {
        self.take_done(ctx);
        if drawing.strokes.is_empty() {
            return;
        }
        // The note's index, rebuilt (reusing what didn't change) when its
        // strokes did.
        if self.indexes.get(rel).is_none_or(|i| i.generation != generation) {
            let old = self.indexes.remove(rel);
            let index = Index::build(drawing, generation, old.as_ref(), now);
            self.indexes.insert(rel.to_owned(), index);
        }
        let clip = clip.intersect(painter.clip_rect());
        if !clip.is_positive() || place.px_per_local <= 0.0 {
            return;
        }
        let painter = painter.with_clip_rect(clip);
        // The page area on screen, as page units.
        let corners = [clip.left_top(), clip.right_top(), clip.right_bottom(), clip.left_bottom()];
        let mut seen = Rect::NOTHING;
        for c in corners {
            seen.extend_with(place.to_local(c).to_pos2());
        }
        let index = &self.indexes[rel];
        let area = seen.intersect(index.bounds());
        if !area.is_positive() {
            return;
        }
        // The level at least as sharp as the screen, coarser if that is too
        // many tiles.
        let ppp = ctx.pixels_per_point();
        let mut level = (place.px_per_local * ppp).log2().ceil() as i32;
        level = level.clamp(MIN_LEVEL, MAX_LEVEL);
        let span = |level: i32| {
            let size = TILE as f32 / 2f32.powi(level);
            let (x0, y0) = ((area.min.x / size).floor() as i32, (area.min.y / size).floor() as i32);
            let (x1, y1) = ((area.max.x / size).ceil() as i32, (area.max.y / size).ceil() as i32);
            (x0, y0, x1, y1)
        };
        let (mut x0, mut y0, mut x1, mut y1) = span(level);
        while level > MIN_LEVEL && ((x1 - x0) as i64 * (y1 - y0) as i64) as usize > MAX_VISIBLE {
            level -= 1;
            (x0, y0, x1, y1) = span(level);
        }
        let rh = rel_hash(rel);
        let alpha = look.opacity.clamp(0.0, 1.0);
        let settled = now - index.changed_at > PERSIST_IDLE;
        let mut behind: Vec<usize> = Vec::new();
        for y in y0..y1 {
            for x in x0..x1 {
                let key = (rh, level, x, y);
                let index = &self.indexes[rel];
                let idx = index.within(tile_rect(level, x, y));
                if idx.is_empty() {
                    self.entries.remove(&key);
                    continue;
                }
                let list: Vec<u64> = idx.iter().map(|&i| index.hashes[i]).collect();
                let stamp = Fnv::new().bytes(&list.iter().flat_map(|h| h.to_le_bytes()).collect::<Vec<_>>()).0;
                let current = self.entries.get(&key).is_some_and(|e| e.stamp == stamp && e.texture.is_some());
                // While a tile catches up, strokes added on top of what it
                // shows are drawn as lines over it.
                if !current
                    && let Some(e) = self.entries.get(&key)
                    && e.texture.is_some()
                    && list.starts_with(&e.list)
                {
                    behind.extend(idx[e.list.len()..].iter().copied());
                }
                if !current && !self.pending.contains(&key) {
                    // Strokes only added on top: paint just those over the
                    // tile as it is. Anything else: draw it again.
                    let (draw, base) = match self.entries.get(&key) {
                        Some(e) if e.pixels.is_some() && list.starts_with(&e.list) && !e.list.is_empty() => {
                            (idx[e.list.len()..].to_vec(), e.pixels.clone())
                        }
                        _ => (idx.clone(), None),
                    };
                    let file = root.map(|r| tile_file(r, rh, level, x, y, stamp));
                    let w = Work::Draw { key, drawing: index.drawing.clone(), idx: draw, base, list, stamp, file };
                    self.pending.insert(key);
                    self.send(ctx, w, true);
                } else if current
                    && settled
                    && let Some(root) = root
                {
                    // Settled and not saved as it is now: save it (the
                    // copy of what it held before goes).
                    let file = tile_file(root, rh, level, x, y, stamp);
                    if let Some(e) = self.entries.get_mut(&key)
                        && e.file.as_ref() != Some(&file)
                        && let Some(pixels) = e.pixels.clone()
                    {
                        let old = e.file.replace(file.clone());
                        self.send(ctx, Work::Save { pixels, file, old }, false);
                    }
                }
                self.draw_tile(&painter, key, place, alpha);
            }
        }
        // Lines for strokes a tile hasn't taken in yet (once each).
        behind.sort_unstable();
        behind.dedup();
        let index = &self.indexes[rel];
        let pm = index.drawing.pressure_max();
        for i in behind {
            let st = &index.drawing.strokes[i];
            let brush = index.drawing.brush(st.brush);
            if !brush.is_eraser() {
                painter.add(egui::Shape::mesh(ink::stroke_mesh(&st.samples(pm), &brush, place, look)));
            }
        }
        self.evict();
        if !self.pending.is_empty() {
            ctx.request_repaint();
        }
    }

    /// A tile's texture, or a stand-in: its children zooming out, its
    /// nearest drawn ancestor otherwise.
    fn draw_tile(&mut self, painter: &egui::Painter, key: Key, place: Place, alpha: f32) {
        let (rh, level, x, y) = key;
        let frame = self.frame;
        let full = egui::Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        if let Some(e) = self.entries.get_mut(&key)
            && let Some(t) = &e.texture
        {
            e.used = frame;
            quad(painter, t.id(), tile_rect(level, x, y), full, place, alpha);
            return;
        }
        let children: Vec<Key> = (0..4).map(|k| (rh, level + 1, x * 2 + (k & 1), y * 2 + (k >> 1))).collect();
        if level < MAX_LEVEL && children.iter().all(|c| self.entries.get(c).is_some_and(|e| e.texture.is_some())) {
            for c in children {
                if let Some(e) = self.entries.get_mut(&c)
                    && let Some(t) = &e.texture
                {
                    e.used = frame;
                    quad(painter, t.id(), tile_rect(c.1, c.2, c.3), full, place, alpha);
                }
            }
            return;
        }
        for up in 1..=FALLBACK_LEVELS {
            let n = 1i32 << up;
            let (ax, ay) = (x.div_euclid(n), y.div_euclid(n));
            if let Some(e) = self.entries.get_mut(&(rh, level - up, ax, ay))
                && let Some(t) = &e.texture
            {
                e.used = frame;
                let (sx, sy) = ((x - ax * n) as f32 / n as f32, (y - ay * n) as f32 / n as f32);
                let uv = Rect::from_min_size(pos2(sx, sy), vec2(1.0 / n as f32, 1.0 / n as f32));
                quad(painter, t.id(), tile_rect(level, x, y), uv, place, alpha);
                return;
            }
        }
    }

    fn evict(&mut self) {
        if self.entries.len() <= MAX_TILES {
            return;
        }
        let mut by_age: Vec<(u64, Key)> = self.entries.iter().map(|(k, e)| (e.used, *k)).collect();
        by_age.sort_unstable();
        let extra = self.entries.len() - MAX_TILES;
        for (used, k) in by_age.into_iter().take(extra) {
            if used == self.frame || self.pending.contains(&k) {
                continue;
            }
            self.entries.remove(&k);
        }
    }

    #[cfg(test)]
    fn tile_pixels(&self, rel: &str, level: i32, x: i32, y: i32) -> Option<Pixmap> {
        let e = self.entries.get(&(rel_hash(rel), level, x, y))?;
        Some(Pixmap::from_bytes(TILE, e.pixels.as_deref()?))
    }
}

/// A texture's `uv` part over page rect `local`, through `place`.
fn quad(painter: &egui::Painter, tex: egui::TextureId, local: Rect, uv: Rect, place: Place, alpha: f32) {
    let mut mesh = Mesh::with_texture(tex);
    let c = Color32::WHITE.gamma_multiply(alpha);
    let corners = [
        (local.left_top(), uv.left_top()),
        (local.right_top(), uv.right_top()),
        (local.right_bottom(), uv.right_bottom()),
        (local.left_bottom(), uv.left_bottom()),
    ];
    for (p, t) in corners {
        mesh.vertices.push(egui::epaint::Vertex { pos: place.to_screen(p.to_vec2()), uv: t, color: c });
    }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    painter.add(egui::Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::space::ink::{Brush, EraserSettings, Sample};
    use egui::vec2;

    fn line(y: f32, x0: f32, x1: f32) -> [Sample; 2] {
        [Sample::at(vec2(x0, y), 1.0), Sample::at(vec2(x1, y), 1.0)]
    }

    fn thick() -> Brush {
        Brush { radius: 10.0, ..Brush::pen() }
    }

    /// The tile at level 0 holding page point (x, y), as a pixmap.
    fn paint_once(t: &mut Tiles, ctx: &egui::Context, d: &Drawing, generation: u64, root: Option<&Path>) {
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            // One page unit to one pixel: level 0.
            let place = Place::of(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 1000.0)), 1.0);
            let clip = Rect::from_min_size(pos2(0.0, 0.0), vec2(512.0, 512.0));
            t.paint(ui.ctx(), ui.painter(), "A.md", d, generation, root, place, clip, Look::FULL, 0.0);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn a_mask_eraser_takes_half_a_thick_line_and_only_what_came_before_it() {
        let ctx = egui::Context::default();
        let mut t = Tiles::inline();
        let mut d = Drawing::default();
        // A thick line along y = 100 (20 wide).
        d.add(&thick(), &line(100.0, 20.0, 200.0));
        // An eraser along its top edge (y = 93, 10 wide): the top half goes.
        let eraser = EraserSettings { size_px: 10.0, ..EraserSettings::default() }.brush(1.0);
        d.add(&eraser, &line(93.0, 0.0, 240.0));
        // A line drawn after the eraser, across it: untouched.
        d.add(&thick(), &[Sample::at(vec2(150.0, 60.0), 1.0), Sample::at(vec2(150.0, 140.0), 1.0)]);
        paint_once(&mut t, &ctx, &d, 1, None);
        let p = t.tile_pixels("A.md", 0, 0, 0).expect("the tile is drawn");
        assert!(p.alpha(80, 106) > 0.95, "the lower half stays: {}", p.alpha(80, 106));
        assert!(p.alpha(80, 93) < 0.05, "the upper half is gone: {}", p.alpha(80, 93));
        assert!(p.alpha(150, 93) > 0.95, "ink drawn later is not erased: {}", p.alpha(150, 93));
        // The strokes themselves are all still there.
        assert_eq!(d.strokes.len(), 3);
    }

    #[test]
    fn strokes_added_on_top_paint_over_the_tile_as_drawing_from_scratch_would() {
        let ctx = egui::Context::default();
        let mut t = Tiles::inline();
        let mut d = Drawing::default();
        d.add(&thick(), &line(100.0, 20.0, 200.0));
        paint_once(&mut t, &ctx, &d, 1, None);
        // On top: an eraser piece and another line.
        let eraser = EraserSettings::default().brush(1.0);
        d.add(&eraser, &line(100.0, 90.0, 110.0));
        d.add(&thick(), &line(160.0, 20.0, 200.0));
        paint_once(&mut t, &ctx, &d, 2, None);
        let added = t.tile_pixels("A.md", 0, 0, 0).unwrap();
        let mut fresh = Tiles::inline();
        paint_once(&mut fresh, &ctx, &d, 2, None);
        let scratch = fresh.tile_pixels("A.md", 0, 0, 0).unwrap();
        assert_eq!(added.to_bytes(), scratch.to_bytes());
        assert!(added.alpha(100, 100) < 0.05 && added.alpha(60, 100) > 0.95);
    }

    #[test]
    fn a_tile_is_saved_under_what_it_holds_and_loaded_instead_of_drawn() {
        let root = std::env::temp_dir().join(format!("tapestry-tiles-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let ctx = egui::Context::default();
        let mut d = Drawing::default();
        d.add(&thick(), &line(100.0, 20.0, 200.0));
        let mut t = Tiles::inline();
        paint_once(&mut t, &ctx, &d, 1, Some(&root));
        // Left alone past the idle time: saved.
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let place = Place::of(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 1000.0)), 1.0);
            let clip = Rect::from_min_size(pos2(0.0, 0.0), vec2(512.0, 512.0));
            t.paint(ui.ctx(), ui.painter(), "A.md", &d, 1, Some(&root), place, clip, Look::FULL, 5.0);
        });
        out.textures_delta.clear();
        let dir = root.join(tapestry_vault::journal::DIR).join("ink-tiles");
        let saved: Vec<_> = walk(&dir);
        assert_eq!(saved.len(), 1, "{saved:?}");
        // Another session finds it, and it is the same picture.
        let mut again = Tiles::inline();
        paint_once(&mut again, &ctx, &d, 1, Some(&root));
        let key = (rel_hash("A.md"), 0, 0, 0);
        assert_eq!(again.entries[&key].file.as_ref(), Some(&saved[0]), "loaded, not drawn");
        assert_eq!(again.tile_pixels("A.md", 0, 0, 0), t.tile_pixels("A.md", 0, 0, 0));
        let _ = std::fs::remove_dir_all(&root);
    }

    fn walk(dir: &Path) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
            let p = e.path();
            if p.is_dir() {
                out.extend(walk(&p));
            } else {
                out.push(p);
            }
        }
        out
    }

    #[test]
    fn a_missing_tile_borrows_its_ancestors_corner() {
        // Level 2, tile (5, 3) sits in level 0's tile (1, 0), at its
        // quarter (1, 3).
        let (x, y, up) = (5i32, 3i32, 2i32);
        let n = 1 << up;
        assert_eq!((x.div_euclid(n), y.div_euclid(n)), (1, 0));
        assert_eq!((x - n, y), (1, 3));
        // And below zero the same way.
        assert_eq!((-1i32).div_euclid(4), -1);
        assert_eq!(tile_rect(1, -1, 0).min, pos2(-128.0, 0.0));
    }
}

