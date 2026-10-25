//! Regions: select an area of any image and say what it is.
//!
//! Open a photo, a sketch or an abstract piece; lasso an area; name it. The
//! area becomes an object with a note in the vault, beside a copy of the
//! image, under `Regions/<image>/`: its outline in the frontmatter, and in the
//! body what it is, where it is and how it behaves, in your words. A line
//! like `- leans on [[Wall]]` relates it to another region, drawn on the image
//! as an arrow. The image is never changed, and the notes are plain Markdown
//! that Obsidian and the graph read like any other (docs/animated-vertices.md,
//! "Regions as objects").

use std::path::{Path, PathBuf};
use std::time::{Instant, SystemTime};

use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke as Line, Vec2, pos2, vec2};

use crate::{FAINT, INK, MUTED};

/// The folder in a vault that holds every image's regions.
const FOLDER: &str = "Regions";
/// Colours for regions, in turn by name.
const HUES: [Color32; 8] = [
    Color32::from_rgb(0xe8, 0x49, 0x2a),
    Color32::from_rgb(0x2a, 0x7a, 0xe8),
    Color32::from_rgb(0x2f, 0x9e, 0x5b),
    Color32::from_rgb(0xc9, 0x8a, 0x16),
    Color32::from_rgb(0x8e, 0x4b, 0xc9),
    Color32::from_rgb(0x1a, 0x9e, 0xa8),
    Color32::from_rgb(0xc4, 0x3d, 0x8f),
    Color32::from_rgb(0x6b, 0x6f, 0x2a),
];

/// One region as its note says.
#[derive(Clone, Debug, PartialEq)]
pub struct Region {
    pub file: PathBuf,
    /// The note's file name without `.md`: what links call it.
    pub name: String,
    /// Image pixels, in drawing order.
    pub outline: Vec<[f32; 2]>,
    /// Everything after the frontmatter, as written.
    pub body: String,
    /// The frontmatter block as written, `---` lines included, kept byte for
    /// byte when the body is saved.
    pub head: String,
    pub modified: Option<SystemTime>,
}

impl Region {
    /// `- <how> [[Other]]` lines anywhere in the body: (how, other).
    pub fn relations(&self) -> Vec<(String, String)> {
        self.body.lines().filter_map(relation).collect()
    }

    fn color(&self) -> Color32 {
        let h = self.name.bytes().fold(5381u32, |h, b| h.wrapping_mul(33) ^ b as u32);
        HUES[h as usize % HUES.len()]
    }

    pub fn contains(&self, p: [f32; 2]) -> bool {
        inside(&self.outline, p)
    }

    pub fn centroid(&self) -> [f32; 2] {
        centroid(&self.outline)
    }
}

/// `- leans on [[Wall]]` → ("leans on", "Wall"). The target drops any
/// `#heading`, `^block` or `|alias`.
fn relation(line: &str) -> Option<(String, String)> {
    let rest = line.trim().strip_prefix("- ").or_else(|| line.trim().strip_prefix("* "))?;
    let open = rest.find("[[")?;
    let close = rest[open..].find("]]")? + open;
    let how = rest[..open].trim();
    let target = rest[open + 2..close].split(['|', '#']).next()?.trim();
    (!how.is_empty() && !target.is_empty()).then(|| (how.to_string(), target.to_string()))
}

/// Ray casting: whether `p` is inside the closed polygon.
fn inside(poly: &[[f32; 2]], p: [f32; 2]) -> bool {
    let mut odd = false;
    let n = poly.len();
    for i in 0..n {
        let (a, b) = (poly[i], poly[(i + n - 1) % n]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd;
        }
    }
    odd
}

/// The area centroid of a polygon, or the mean of its points if it has none.
fn centroid(poly: &[[f32; 2]]) -> [f32; 2] {
    let n = poly.len();
    if n == 0 {
        return [0.0, 0.0];
    }
    let (mut a, mut cx, mut cy) = (0.0f64, 0.0f64, 0.0f64);
    for i in 0..n {
        let (p, q) = (poly[i], poly[(i + 1) % n]);
        let cross = p[0] as f64 * q[1] as f64 - q[0] as f64 * p[1] as f64;
        a += cross;
        cx += (p[0] + q[0]) as f64 * cross;
        cy += (p[1] + q[1]) as f64 * cross;
    }
    if a.abs() < 1e-6 {
        let s = poly.iter().fold([0.0, 0.0], |s, p| [s[0] + p[0], s[1] + p[1]]);
        return [s[0] / n as f32, s[1] / n as f32];
    }
    [(cx / (3.0 * a)) as f32, (cy / (3.0 * a)) as f32]
}

/// An outline as one frontmatter string: `x y, x y, ...` in image pixels.
/// A plain string, so Obsidian's properties never mistake it for links.
pub fn format_outline(outline: &[[f32; 2]]) -> String {
    outline.iter().map(|p| format!("{:.1} {:.1}", p[0], p[1])).collect::<Vec<_>>().join(", ")
}

pub fn parse_outline(text: &str) -> Option<Vec<[f32; 2]>> {
    text.split(',')
        .map(|pair| {
            let mut it = pair.split_whitespace().map(|n| n.parse::<f32>().ok());
            Some([it.next()??, it.next()??])
        })
        .collect::<Option<Vec<_>>>()
        .filter(|o| o.len() >= 3)
}

/// The frontmatter block (with its `---` lines) and the body.
fn split_note(text: &str) -> (&str, &str) {
    let Some(rest) = text.strip_prefix("---\n") else { return ("", text) };
    match rest.find("\n---\n") {
        Some(end) => text.split_at(4 + end + 5),
        None => ("", text),
    }
}

/// A `key: value` from a frontmatter block, unquoted.
fn field<'a>(head: &'a str, key: &str) -> Option<&'a str> {
    head.lines().find_map(|l| {
        let v = l.strip_prefix(key)?.strip_prefix(':')?.trim();
        Some(v.strip_prefix('"').and_then(|v| v.strip_suffix('"')).unwrap_or(v))
    })
}

/// Reads a region note; `None` for any other note.
pub fn read_region(file: &Path) -> Option<Region> {
    let text = std::fs::read_to_string(file).ok()?;
    let (head, body) = split_note(&text);
    if field(head, "kind") != Some("region") {
        return None;
    }
    Some(Region {
        file: file.to_path_buf(),
        name: file.file_stem()?.to_string_lossy().into_owned(),
        outline: parse_outline(field(head, "outline")?)?,
        body: body.to_string(),
        head: head.to_string(),
        modified: std::fs::metadata(file).and_then(|m| m.modified()).ok(),
    })
}

/// A new region note's text.
pub fn new_region_text(image: &str, name: &str, outline: &[[f32; 2]]) -> String {
    format!(
        "---\nkind: region\nimage: \"{image}\"\noutline: \"{}\"\n---\n# {name}\n\nWhat it is:\n\nWhere it is:\n\n## Relations\n",
        format_outline(outline)
    )
}

/// A name safe as a file name and a link: no path or link characters.
pub fn clean_name(name: &str) -> String {
    let cleaned: String = name.chars().filter(|c| !matches!(c, '/' | '\\' | ':' | '[' | ']' | '#' | '^' | '|' | '*' | '?' | '"' | '<' | '>')).collect();
    cleaned.trim().trim_start_matches('.').to_string()
}

/// Writes `text` to `file` through a temporary file, so a reader never
/// sees half a note.
fn write_atomic(file: &Path, text: &str) -> std::io::Result<()> {
    let tmp = file.with_extension("md.tmp");
    std::fs::write(&tmp, text)?;
    std::fs::rename(tmp, file)
}

/// Adds `- how [[other]]` under the body's `## Relations` heading, making
/// the heading if it's missing.
pub fn add_relation(body: &str, how: &str, other: &str) -> String {
    let line = format!("- {how} [[{other}]]");
    let mut lines: Vec<&str> = body.lines().collect();
    match lines.iter().position(|l| l.trim() == "## Relations") {
        Some(h) => {
            // After the heading's last list line.
            let mut at = h + 1;
            while at < lines.len() && (lines[at].trim().starts_with("- ") || lines[at].trim().is_empty() && at + 1 < lines.len() && lines[at + 1].trim().starts_with("- ")) {
                at += 1;
            }
            lines.insert(at, &line);
            lines.join("\n") + "\n"
        }
        None => format!("{}\n\n## Relations\n{line}\n", body.trim_end()),
    }
}

/// The image open in the pane.
struct Opened {
    /// The copy in the vault.
    path: PathBuf,
    folder: PathBuf,
    texture: egui::TextureHandle,
    size: Vec2,
}

/// The region being written in the side panel.
struct Editing {
    name: String,
    body: String,
    changed: Option<Instant>,
}

pub struct Regions {
    open: Option<Opened>,
    path_input: String,
    /// Image pixel at the centre of the view, and screen points per pixel.
    center: Vec2,
    zoom: f32,
    fitted: bool,
    lasso: Vec<[f32; 2]>,
    /// A closed outline waiting for its name.
    pending: Option<(Vec<[f32; 2]>, String)>,
    regions: Vec<Region>,
    selected: Option<String>,
    editing: Option<Editing>,
    relate: (Option<String>, String),
    scanned: Option<Instant>,
    status: String,
    /// The vault the open image belongs to.
    vault: Option<PathBuf>,
    /// `TAPESTRY_IMAGE`, opened once a vault is known.
    first: Option<PathBuf>,
    /// A diorama asked for, waiting for the world to take it.
    send: Option<crate::world::DioramaSource>,
}

impl Regions {
    pub fn new() -> Self {
        Regions {
            open: None,
            path_input: String::new(),
            center: Vec2::ZERO,
            zoom: 1.0,
            fitted: false,
            lasso: Vec::new(),
            pending: None,
            regions: Vec::new(),
            selected: None,
            editing: None,
            relate: (None, String::new()),
            scanned: None,
            status: String::new(),
            vault: None,
            first: std::env::var_os("TAPESTRY_IMAGE").map(PathBuf::from),
            send: None,
        }
    }

    /// The open image's regions as a diorama, once asked for.
    pub fn take_diorama(&mut self) -> Option<crate::world::DioramaSource> {
        self.send.take()
    }

    fn diorama(&self) -> Option<crate::world::DioramaSource> {
        let open = self.open.as_ref()?;
        let shapes = self
            .regions
            .iter()
            .map(|r| crate::diorama::Shape {
                name: r.name.clone(),
                outline: r.outline.clone(),
                relations: r.relations(),
                depth: field(&r.head, "depth").and_then(|d| d.parse().ok()),
            })
            .collect();
        Some(crate::world::DioramaSource { image: open.path.clone(), shapes })
    }

    /// Whether Esc belongs to the pane: a lasso or an unnamed region is open.
    pub fn claims_escape(&self) -> bool {
        !self.lasso.is_empty() || self.pending.is_some()
    }

    /// Opens `source` for `vault`: copies it into `Regions/<stem>/` unless it's
    /// already in the vault, and reads its regions.
    fn open_image(&mut self, ctx: &egui::Context, source: &Path, vault: &Path) {
        let result = (|| -> Result<Opened, String> {
            let decoded = image::open(source).map_err(|e| format!("can't read {}: {e}", source.display()))?.to_rgba8();
            let stem = source.file_stem().ok_or("no file name")?.to_string_lossy().into_owned();
            let in_vault = source.canonicalize().ok().zip(vault.canonicalize().ok()).is_some_and(|(s, v)| s.starts_with(v));
            let folder = if in_vault {
                source.parent().ok_or("no folder")?.to_path_buf()
            } else {
                vault.join(FOLDER).join(&stem)
            };
            std::fs::create_dir_all(&folder).map_err(|e| e.to_string())?;
            let path = if in_vault { source.to_path_buf() } else { folder.join(source.file_name().ok_or("no file name")?) };
            if !path.exists() {
                std::fs::copy(source, &path).map_err(|e| format!("can't copy the image into the vault: {e}"))?;
            }
            // The image's own note, so the folder reads in Obsidian too.
            let file_name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
            let note = folder.join(format!("{stem}.md"));
            if !note.exists() {
                let text = format!("---\nkind: image\nimage: \"{file_name}\"\n---\n# {stem}\n\n![[{file_name}]]\n");
                write_atomic(&note, &text).map_err(|e| e.to_string())?;
            }
            let size = [decoded.width() as usize, decoded.height() as usize];
            let pixels = egui::ColorImage::from_rgba_unmultiplied(size, decoded.as_flat_samples().as_slice());
            let texture = ctx.load_texture(format!("regions:{}", path.display()), pixels, egui::TextureOptions::LINEAR);
            Ok(Opened { path, folder, texture, size: vec2(size[0] as f32, size[1] as f32) })
        })();
        match result {
            Ok(o) => {
                self.status = format!("{} in {}", o.path.file_name().unwrap_or_default().to_string_lossy(), o.folder.display());
                self.path_input = source.display().to_string();
                self.open = Some(o);
                self.fitted = false;
                self.selected = None;
                self.editing = None;
                self.pending = None;
                self.lasso.clear();
                self.vault = Some(vault.to_path_buf());
                self.scan();
            }
            Err(e) => self.status = e,
        }
    }

    /// Rereads the open image's region notes: ones made here and ones
    /// edited elsewhere (the graph, Obsidian, an agent).
    fn scan(&mut self) {
        self.scanned = Some(Instant::now());
        let Some(open) = &self.open else { return };
        let image = open.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        let mut found: Vec<Region> = std::fs::read_dir(&open.folder)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "md"))
            .filter_map(|p| read_region(&p))
            .filter(|r| field(&r.head, "image") == Some(image.as_str()))
            .collect();
        found.sort_by(|a, b| a.name.cmp(&b.name));
        // An edit in progress isn't overwritten by its own file.
        if let Some(e) = &self.editing
            && e.changed.is_some()
            && let Some(r) = found.iter_mut().find(|r| r.name == e.name)
        {
            r.body = e.body.clone();
        }
        if let Some(e) = &mut self.editing
            && e.changed.is_none()
            && let Some(r) = found.iter().find(|r| r.name == e.name)
        {
            e.body = r.body.clone();
        }
        self.regions = found;
        if self.selected.as_ref().is_some_and(|s| !self.regions.iter().any(|r| &r.name == s)) {
            self.selected = None;
            self.editing = None;
        }
    }

    /// Writes a new region's note; whether it was made.
    fn create(&mut self, outline: &[[f32; 2]], name: &str) -> bool {
        let Some(open) = &self.open else { return false };
        let name = clean_name(name);
        if name.is_empty() {
            self.status = "a region needs a name".into();
            return false;
        }
        let file = open.folder.join(format!("{name}.md"));
        if file.exists() {
            self.status = format!("there's already a note called {name} here");
            return false;
        }
        let image = open.path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        match write_atomic(&file, &new_region_text(&image, &name, outline)) {
            Ok(()) => {
                self.scan();
                self.select(Some(name));
                true
            }
            Err(e) => {
                self.status = format!("can't write {}: {e}", file.display());
                false
            }
        }
    }

    fn select(&mut self, name: Option<String>) {
        self.save();
        self.editing = name
            .as_ref()
            .and_then(|n| self.regions.iter().find(|r| &r.name == n))
            .map(|r| Editing { name: r.name.clone(), body: r.body.clone(), changed: None });
        self.selected = name;
        self.relate = (None, String::new());
    }

    /// Writes the edited body under the note's own frontmatter.
    fn save(&mut self) {
        let Some(e) = &mut self.editing else { return };
        if e.changed.is_none() {
            return;
        }
        if let Some(r) = self.regions.iter_mut().find(|r| r.name == e.name) {
            match write_atomic(&r.file, &format!("{}{}", r.head, e.body)) {
                Ok(()) => {
                    r.body = e.body.clone();
                    e.changed = None;
                }
                Err(err) => self.status = format!("can't save {}: {err}", r.name),
            }
        }
    }

    /// Moves a region's note to the vault's `.trash` (Obsidian's own).
    fn delete(&mut self, name: &str) {
        let (Some(vault), Some(r)) = (&self.vault, self.regions.iter().find(|r| r.name == name)) else { return };
        let trash = vault.join(".trash");
        let _ = std::fs::create_dir_all(&trash);
        let mut to = trash.join(format!("{name}.md"));
        let mut k = 1;
        while to.exists() {
            k += 1;
            to = trash.join(format!("{name} {k}.md"));
        }
        match std::fs::rename(&r.file, &to) {
            Ok(()) => {
                self.status = format!("{name} moved to .trash");
                self.selected = None;
                self.editing = None;
                self.scan();
            }
            Err(e) => self.status = format!("can't move {name}: {e}"),
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, vault: Option<&Path>) {
        let ctx = ui.ctx().clone();
        if let (Some(first), Some(vault)) = (self.first.take(), vault) {
            self.open_image(&ctx, &first, vault);
        }
        // An image dropped on the window opens here.
        let dropped = ctx.input(|i| i.raw.dropped_files.first().map(|f| f.path().to_path_buf()).filter(|p| !p.as_os_str().is_empty()));
        if let (Some(path), Some(vault)) = (dropped, vault) {
            self.open_image(&ctx, &path, vault);
        }
        if self.scanned.is_none_or(|t| t.elapsed().as_secs_f32() > 1.0) {
            self.scan();
        }
        if self.editing.as_ref().and_then(|e| e.changed).is_some_and(|t| t.elapsed().as_secs_f32() > 0.6) {
            self.save();
        }

        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            let field = ui.add(egui::TextEdit::singleline(&mut self.path_input).hint_text("an image path, or drop one on the window").desired_width(420.0));
            let go = ui.button("open").clicked() || field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if go {
                match vault {
                    Some(v) => {
                        let path = PathBuf::from(self.path_input.trim());
                        self.open_image(&ctx, &path, v)
                    }
                    None => self.status = "open a vault first".into(),
                }
            }
            let can = self.open.is_some();
            if ui.add_enabled(can, egui::Button::new("diorama")).on_hover_text("stand the regions up in the world, ordered by their relations").clicked() {
                self.save();
                self.send = self.diorama();
            }
            ui.label(egui::RichText::new(&self.status).color(FAINT));
        });
        ui.add_space(4.0);

        let full = ui.available_rect_before_wrap();
        let side = Rect::from_min_max(pos2(full.right() - 330.0, full.top()), full.right_bottom());
        let canvas = Rect::from_min_max(full.left_top(), pos2(side.left() - 8.0, full.bottom()));
        ui.allocate_rect(full, Sense::hover());
        self.canvas(ui, canvas);
        ui.scope_builder(egui::UiBuilder::new().max_rect(side.shrink2(vec2(8.0, 4.0))), |ui| self.side(ui));
    }

    fn to_screen(&self, rect: Rect, p: [f32; 2]) -> Pos2 {
        rect.center() + (vec2(p[0], p[1]) - self.center) * self.zoom
    }

    fn to_image(&self, rect: Rect, p: Pos2) -> [f32; 2] {
        let v = self.center + (p - rect.center()) / self.zoom;
        [v.x, v.y]
    }

    fn canvas(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let response = ui.interact(rect, ui.id().with("regions-canvas"), Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 4.0, crate::SHEET);
        let Some(open) = &self.open else {
            painter.text(rect.center(), egui::Align2::CENTER_CENTER, "Open an image: a photo, a sketch, anything.\nThen lasso an area and say what it is.", egui::FontId::proportional(15.0), MUTED);
            return;
        };
        let size = open.size;
        let texture = open.texture.id();
        if !self.fitted {
            self.zoom = (rect.width() / size.x).min(rect.height() / size.y) * 0.95;
            self.center = size * 0.5;
            self.fitted = true;
        }

        // Right or middle drag pans; scroll zooms around the pointer.
        if response.dragged_by(egui::PointerButton::Secondary) || response.dragged_by(egui::PointerButton::Middle) {
            self.center -= response.drag_delta() / self.zoom;
        }
        if let Some(at) = response.hover_pos() {
            let scroll = ui.input(|i| i.smooth_scroll_delta.y) * 0.0015;
            let factor = scroll.exp() * ui.input(|i| i.zoom_delta());
            if factor != 1.0 {
                let before = self.to_image(rect, at);
                self.zoom = (self.zoom * factor).clamp(0.02, 40.0);
                let after = self.to_image(rect, at);
                self.center += vec2(before[0] - after[0], before[1] - after[1]);
            }
        }

        // Left drag lassos; a click selects the region under it.
        if self.pending.is_none() {
            if response.drag_started_by(egui::PointerButton::Primary) {
                self.lasso.clear();
            }
            if response.dragged_by(egui::PointerButton::Primary)
                && let Some(p) = response.interact_pointer_pos()
            {
                let q = self.to_image(rect, p);
                let far = self.lasso.last().is_none_or(|l| {
                    let d = vec2(q[0] - l[0], q[1] - l[1]) * self.zoom;
                    d.length() >= 3.0
                });
                if far {
                    self.lasso.push(q);
                }
            }
            if response.drag_stopped_by(egui::PointerButton::Primary) {
                let outline = std::mem::take(&mut self.lasso);
                if outline.len() >= 3 {
                    let n = self.regions.len() + 1;
                    self.pending = Some((outline, format!("Region {n}")));
                }
            }
            if response.clicked()
                && let Some(p) = response.interact_pointer_pos()
            {
                let q = self.to_image(rect, p);
                // The smallest region under the pointer: the one drawn inside another.
                let hit = self
                    .regions
                    .iter()
                    .filter(|r| r.contains(q))
                    .min_by(|a, b| area(&a.outline).total_cmp(&area(&b.outline)))
                    .map(|r| r.name.clone());
                self.select(hit);
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.lasso.clear();
            self.pending = None;
        }

        let top_left = self.to_screen(rect, [0.0, 0.0]);
        let image_rect = Rect::from_min_size(top_left, size * self.zoom);
        painter.image(texture, image_rect, Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);

        for r in &self.regions {
            let selected = self.selected.as_ref() == Some(&r.name);
            let pts: Vec<Pos2> = r.outline.iter().map(|&p| self.to_screen(rect, p)).collect();
            let c = r.color();
            painter.add(egui::Shape::closed_line(pts.clone(), Line::new(if selected { 3.0 } else { 1.5 }, c)));
            let at = self.to_screen(rect, r.centroid());
            let galley = painter.layout_no_wrap(r.name.clone(), egui::FontId::proportional(13.0), Color32::WHITE);
            let label = Rect::from_center_size(at, galley.size() + vec2(10.0, 4.0));
            painter.rect_filled(label, 3.0, c.gamma_multiply(if selected { 1.0 } else { 0.85 }));
            painter.galley(label.min + vec2(5.0, 2.0), galley, Color32::WHITE);
        }
        // Relations: an arrow from each region to the regions its note names.
        for r in &self.regions {
            for (how, other) in r.relations() {
                let Some(o) = self.regions.iter().find(|x| x.name == other) else { continue };
                let (a, b) = (self.to_screen(rect, r.centroid()), self.to_screen(rect, o.centroid()));
                let dir = (b - a).normalized();
                let (a, b) = (a + dir * 18.0, b - dir * 18.0);
                let c = INK.gamma_multiply(0.75);
                painter.arrow(a, b - a, Line::new(1.5, c));
                let mid = a + (b - a) * 0.5;
                let galley = painter.layout_no_wrap(how, egui::FontId::proportional(12.0), INK);
                let label = Rect::from_center_size(mid, galley.size() + vec2(8.0, 2.0));
                painter.rect_filled(label, 3.0, crate::PAPER.gamma_multiply(0.92));
                painter.galley(label.min + vec2(4.0, 1.0), galley, INK);
            }
        }
        if !self.lasso.is_empty() {
            let pts: Vec<Pos2> = self.lasso.iter().map(|&p| self.to_screen(rect, p)).collect();
            painter.add(egui::Shape::line(pts, Line::new(2.0, crate::DOT)));
        }
        if let Some((outline, _)) = &self.pending {
            let pts: Vec<Pos2> = outline.iter().map(|&p| self.to_screen(rect, p)).collect();
            painter.add(egui::Shape::closed_line(pts, Line::new(2.5, crate::DOT)));
        }
    }

    fn side(&mut self, ui: &mut egui::Ui) {
        if let Some((outline, mut name)) = self.pending.take() {
            ui.heading("Name this region");
            ui.add(egui::TextEdit::singleline(&mut name).desired_width(f32::INFINITY)).request_focus();
            ui.label(egui::RichText::new("Enter makes its note; Esc lets it go.").color(FAINT));
            let (mut make, mut cancel) = (ui.input(|i| i.key_pressed(egui::Key::Enter)), false);
            ui.horizontal(|ui| {
                make |= ui.button("make note").clicked();
                cancel = ui.button("cancel").clicked();
            });
            // Making it can fail (the name is taken); then the outline waits.
            let made = make && self.create(&outline, &name);
            if !made && !cancel {
                self.pending = Some((outline, name));
            }
            return;
        }

        let Some(selected) = self.selected.clone() else {
            ui.heading("Regions");
            if self.regions.is_empty() {
                ui.label(egui::RichText::new("Drag around an area of the image to outline it.").color(MUTED));
            }
            let names: Vec<String> = self.regions.iter().map(|r| r.name.clone()).collect();
            for n in names {
                if ui.link(&n).clicked() {
                    self.select(Some(n));
                }
            }
            ui.add_space(10.0);
            ui.label(egui::RichText::new("Left-drag outlines, click selects, right-drag pans, scroll zooms.").color(FAINT));
            return;
        };

        ui.horizontal(|ui| {
            ui.heading(&selected);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("done").clicked() {
                    self.select(None);
                }
            });
        });
        if let Some(r) = self.regions.iter().find(|r| r.name == selected) {
            ui.label(egui::RichText::new(r.file.display().to_string()).color(FAINT).small());
        }
        ui.add_space(4.0);
        if let Some(e) = &mut self.editing {
            let edit = egui::TextEdit::multiline(&mut e.body).desired_width(f32::INFINITY).desired_rows(14).font(egui::TextStyle::Monospace);
            if ui.add(edit).changed() {
                e.changed = Some(Instant::now());
            }
        }

        ui.add_space(8.0);
        ui.label(egui::RichText::new("Relate it to another region").strong());
        let others: Vec<String> = self.regions.iter().map(|r| r.name.clone()).filter(|n| n != &selected).collect();
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.relate.1).hint_text("leans on, behind, holds…").desired_width(130.0));
            egui::ComboBox::from_id_salt("relate-to")
                .selected_text(self.relate.0.clone().unwrap_or_else(|| "which?".into()))
                .show_ui(ui, |ui| {
                    for o in &others {
                        ui.selectable_value(&mut self.relate.0, Some(o.clone()), o);
                    }
                });
            let ready = self.relate.0.is_some() && !self.relate.1.trim().is_empty();
            if ui.add_enabled(ready, egui::Button::new("add")).clicked()
                && let (Some(other), Some(e)) = (self.relate.0.take(), &mut self.editing)
            {
                e.body = add_relation(&e.body, self.relate.1.trim(), &other);
                e.changed = Some(Instant::now());
                self.relate.1.clear();
                self.save();
            }
        });
        ui.add_space(12.0);
        if ui.button(egui::RichText::new("move to trash").color(crate::DOT)).clicked() {
            self.delete(&selected);
        }
    }
}

fn area(poly: &[[f32; 2]]) -> f32 {
    let n = poly.len();
    (0..n).map(|i| poly[i][0] * poly[(i + 1) % n][1] - poly[(i + 1) % n][0] * poly[i][1]).sum::<f32>().abs() * 0.5
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tapestry-regions-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn outlines_survive_their_note() {
        let outline = vec![[12.0, 40.5], [300.25, 44.0], [150.0, 280.0]];
        let text = format_outline(&outline);
        assert_eq!(parse_outline(&text).unwrap(), vec![[12.0, 40.5], [300.2, 44.0], [150.0, 280.0]]);
        assert!(parse_outline("1 2, 3 4").is_none(), "two points aren't an area");
        assert!(parse_outline("1 2, 3, 5 6").is_none());
    }

    #[test]
    fn a_region_note_reads_back_and_keeps_its_frontmatter() {
        let dir = temp("roundtrip");
        let file = dir.join("Gate.md");
        let outline = vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        std::fs::write(&file, new_region_text("yard.jpg", "Gate", &outline)).unwrap();
        let r = read_region(&file).unwrap();
        assert_eq!(r.name, "Gate");
        assert_eq!(r.outline, outline);
        assert_eq!(field(&r.head, "image"), Some("yard.jpg"));
        assert!(r.body.starts_with("# Gate"));
        assert!(r.contains([5.0, 5.0]) && !r.contains([15.0, 5.0]));
        assert_eq!(r.centroid(), [5.0, 5.0]);
        // Another app adds a property: saving the body keeps it.
        let edited = r.head.replace("kind: region\n", "kind: region\ntags: [yard]\n");
        std::fs::write(&file, format!("{edited}{}", r.body)).unwrap();
        let r = read_region(&file).unwrap();
        assert!(r.head.contains("tags: [yard]"));
        // A note that isn't a region isn't read as one.
        std::fs::write(dir.join("Plain.md"), "# Just a note\n").unwrap();
        assert!(read_region(&dir.join("Plain.md")).is_none());
    }

    #[test]
    fn relations_are_list_lines_with_a_link() {
        let body = "# Gate\n\nWhat it is: old iron.\n\n## Relations\n- leans on [[Wall]]\n- behind [[Tree#^a1|the tree]]\nNot [[Here]]\n";
        let r = Region { file: PathBuf::new(), name: "Gate".into(), outline: Vec::new(), body: body.into(), head: String::new(), modified: None };
        assert_eq!(r.relations(), vec![("leans on".into(), "Wall".into()), ("behind".into(), "Tree".into())]);
        let more = add_relation(body, "holds", "Vine");
        let r = Region { body: more, ..r };
        assert_eq!(r.relations().last().unwrap(), &("holds".to_string(), "Vine".to_string()));
        let fresh = add_relation("# Sun\n\nWarm.", "behind", "Hills");
        assert!(fresh.ends_with("## Relations\n- behind [[Hills]]\n"));
    }

    #[test]
    fn names_are_safe_files_and_links() {
        assert_eq!(clean_name("  The gate / west|side "), "The gate  westside");
        assert_eq!(clean_name("..hidden"), "hidden");
        assert_eq!(clean_name("[[x]]"), "x");
    }

    /// The whole round: open an image from outside the vault, outline two
    /// regions, relate them, edit one, trash one. No window needed.
    #[test]
    fn opening_outlining_relating_and_trashing() {
        let root = temp("flow");
        let vault = root.join("vault");
        std::fs::create_dir_all(&vault).unwrap();
        let photo = root.join("yard.png");
        image::RgbaImage::from_pixel(40, 30, image::Rgba([120, 160, 90, 255])).save(&photo).unwrap();

        let ctx = egui::Context::default();
        let mut r = Regions::new();
        r.open_image(&ctx, &photo, &vault);
        let folder = vault.join("Regions").join("yard");
        assert!(folder.join("yard.png").exists(), "the image is copied into the vault: {}", r.status);
        assert!(std::fs::read_to_string(folder.join("yard.md")).unwrap().contains("![[yard.png]]"));
        assert!(photo.exists(), "the original is left alone");

        assert!(r.create(&[[1.0, 1.0], [20.0, 1.0], [20.0, 20.0]], "Gate"));
        assert!(r.create(&[[22.0, 2.0], [38.0, 2.0], [38.0, 28.0], [22.0, 28.0]], "Wall"));
        assert!(!r.create(&[[0.0, 0.0], [5.0, 0.0], [5.0, 5.0]], "Gate"), "a taken name is refused");
        assert_eq!(r.regions.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(), ["Gate", "Wall"]);

        // Select Gate, relate it to Wall and describe it.
        r.select(Some("Gate".into()));
        let e = r.editing.as_mut().unwrap();
        e.body = add_relation(&e.body, "leans on", "Wall").replace("What it is:", "What it is: old iron");
        e.changed = Some(Instant::now());
        r.save();
        r.scan();
        let gate = r.regions.iter().find(|x| x.name == "Gate").unwrap();
        assert_eq!(gate.relations(), vec![("leans on".to_string(), "Wall".to_string())]);
        assert!(gate.body.contains("old iron"));
        assert!(gate.head.contains("kind: region"), "the frontmatter is kept");

        // An edit made elsewhere shows up on the next scan.
        let wall = r.regions.iter().find(|x| x.name == "Wall").unwrap().file.clone();
        let text = std::fs::read_to_string(&wall).unwrap().replace("What it is:", "What it is: dry stone");
        std::fs::write(&wall, text).unwrap();
        r.scan();
        assert!(r.regions.iter().find(|x| x.name == "Wall").unwrap().body.contains("dry stone"));

        r.delete("Wall");
        assert!(vault.join(".trash").join("Wall.md").exists());
        assert_eq!(r.regions.len(), 1);

        // Opening the copy inside the vault reads the same regions back.
        let mut again = Regions::new();
        again.open_image(&ctx, &folder.join("yard.png"), &vault);
        assert_eq!(again.regions.len(), 1);
        assert_eq!(again.regions[0].outline, vec![[1.0, 1.0], [20.0, 1.0], [20.0, 20.0]]);
    }
}
