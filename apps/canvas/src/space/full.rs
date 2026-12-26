//! A note opened to the whole window: its page.
//!
//! The board is only the green ground, the notes and the balls. The blue +
//! makes a note on the press and opens its blank page; a double-click opens
//! a note's page. Either way the page zooms out of its card in a fifth of a
//! second, and back into it when the green back ball is pressed.
//!
//! The page is the note's colour from edge to edge, with a toolbar along
//! the top: Text to type, Pen to draw (a plain round brush whose colour and
//! size the toolbar sets), and Save. Text is the note's Markdown body; ink
//! is its pen layer (see `ink`), drawn over the text. A + page left with
//! nothing typed or drawn is removed again.

use eframe::egui;
use egui::{Color32, Pos2, Rect, vec2};
use glam::DVec2;
use tapestry_vault::index::NoteMeta;
use tapestry_vault::layout::{self, CARD_W};
use tapestry_vault::{RestoreFile, VaultCmd};

use super::board::{self, Glyph, Zoom};
use super::interact::{self, EditCursor, Op, WriteKind, WriteRequest};
use super::{Sent, Space, cards, edit, ink, tools};
use crate::vault_host::VaultView;

/// What the pointer does on the page.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Text,
    Lasso,
    Brush,
    Eraser,
    Hand,
}

impl Tool {
    pub const ALL: [Tool; 5] = [Tool::Text, Tool::Lasso, Tool::Brush, Tool::Eraser, Tool::Hand];

    fn icon(self) -> tools::Icon {
        match self {
            Tool::Text => tools::Icon::Text,
            Tool::Lasso => tools::Icon::Lasso,
            Tool::Brush => tools::Icon::Brush,
            Tool::Eraser => tools::Icon::Eraser,
            Tool::Hand => tools::Icon::Hand,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Tool::Text => "Text (T)",
            Tool::Lasso => "Lasso: select strokes (L)",
            Tool::Brush => "Brush (B)",
            Tool::Eraser => "Eraser (E)",
            Tool::Hand => "Hand: move the page (H)",
        }
    }

    fn key(self) -> egui::Key {
        match self {
            Tool::Text => egui::Key::T,
            Tool::Lasso => egui::Key::L,
            Tool::Brush => egui::Key::B,
            Tool::Eraser => egui::Key::E,
            Tool::Hand => egui::Key::H,
        }
    }
}

/// What the lasso and eraser are in the middle of, on the open page.
#[derive(Clone, Debug, Default)]
pub struct PageTools {
    /// The page these belong to.
    pub rel: String,
    /// The lasso's loop as it is drawn, in the page's units.
    pub lasso: Vec<egui::Vec2>,
    /// The strokes the lasso holds (indices into the layer).
    pub picked: Vec<usize>,
    /// A move of the picked strokes: where the press began (page units).
    pub moving: Option<egui::Vec2>,
    /// The eraser is down, and where it last was (page units).
    pub erasing: Option<egui::Vec2>,
    /// A mask eraser being drawn: its brush, its samples so far, and how
    /// many pieces of it are in the layer (one stroke when it lifts).
    pub mask: Option<(ink::Brush, Vec<ink::Sample>, usize)>,
    /// The tool settings changed and aren't saved yet.
    pub prefs_dirty: bool,
    /// Playing: when it started, from which frame.
    pub playing: Option<(f64, usize)>,
    /// The text's row is the one picked in the layers panel.
    pub text_row: bool,
    /// A layer being renamed, and the name so far.
    pub renaming: Option<(u32, String)>,
    pub layers_closed: bool,
}

/// What the panels need of a document, each frame (no strokes copied).
#[derive(Clone, Debug)]
struct DocView {
    /// Bottom first: id, name, visible, opacity, ink on the frame shown.
    layers: Vec<(u32, String, bool, f32, bool)>,
    text_z: usize,
    text_visible: bool,
    layer: u32,
    frame: usize,
    frames: usize,
    fps: f32,
    onion: bool,
    /// Which frames hold any ink.
    inked: Vec<bool>,
}

impl DocView {
    fn of(d: &ink::Document) -> DocView {
        let mut inked = vec![false; d.frames];
        for c in &d.cels {
            if !c.drawing.strokes.is_empty() && c.frame < d.frames {
                inked[c.frame] = true;
            }
        }
        DocView {
            layers: d.layers.iter().map(|l| (l.id, l.name.clone(), l.visible, l.opacity, d.has_ink(l.id, d.frame))).collect(),
            text_z: d.text_z,
            text_visible: d.text_visible,
            layer: d.layer,
            frame: d.frame,
            frames: d.frames,
            fps: d.fps,
            onion: d.onion,
            inked,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum LayerAction {
    Select(u32),
    SelectText,
    Toggle(u32),
    ToggleText,
    Add,
    Delete,
    Up,
    Down,
    Opacity(f32),
    Rename(u32, String),
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum TimeAction {
    Play,
    Pause,
    Go(usize),
    Add,
    Duplicate,
    Delete,
    Fps(f32),
    Onion(bool),
}

/// Where the layers panel sits: the page's bottom right corner.
fn layers_rect(content: Rect, rows: usize, closed: bool) -> Rect {
    let h = if closed { 40.0 } else { 44.0 + rows as f32 * ROW_H + 76.0 };
    Rect::from_min_max(
        egui::pos2(content.max.x - PANEL_W - 12.0, (content.max.y - h - 12.0).max(content.min.y)),
        egui::pos2(content.max.x - 12.0, content.max.y - 12.0),
    )
}

fn panel_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(crate::SHEET)
        .stroke(egui::Stroke::new(1.0, Color32::from_black_alpha(40)))
        .corner_radius(10.0)
        .inner_margin(8.0)
        .shadow(egui::epaint::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(30) })
}

/// The layers panel: the stack top first, the text among the layers.
fn layers_panel(ui: &mut egui::Ui, rect: Rect, v: &DocView, pt: &mut PageTools) -> Vec<LayerAction> {
    let mut out = Vec::new();
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        panel_frame().show(ui, |ui| {
            ui.set_width(rect.width() - 16.0);
            ui.horizontal(|ui| {
                ui.label(egui::RichText::new("Layers").strong());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let arrow = if pt.layers_closed { "▸" } else { "▾" };
                    if ui.add(egui::Button::new(arrow).frame(false)).clicked() {
                        pt.layers_closed = !pt.layers_closed;
                    }
                });
            });
            if pt.layers_closed {
                return;
            }
            ui.separator();
            // Rows top first: each layer, and the text at its place.
            enum Row {
                Layer(usize),
                Text,
            }
            let mut rows = Vec::new();
            for i in 0..v.layers.len() {
                if i == v.text_z {
                    rows.push(Row::Text);
                }
                rows.push(Row::Layer(i));
            }
            if v.text_z >= v.layers.len() {
                rows.push(Row::Text);
            }
            let w = ui.available_width();
            for row in rows.iter().rev() {
                ui.horizontal(|ui| {
                    ui.set_height(ROW_H - 4.0);
                    match row {
                        Row::Text => {
                            let eye = if v.text_visible { "●" } else { "○" };
                            if ui.add(egui::Button::new(eye).frame(false)).on_hover_text("Show or hide the text").clicked() {
                                out.push(LayerAction::ToggleText);
                            }
                            let label = egui::RichText::new("T   Text").italics();
                            if ui.add_sized([w - 40.0, ROW_H - 6.0], egui::Button::selectable(pt.text_row, label)).clicked() {
                                out.push(LayerAction::SelectText);
                            }
                        }
                        Row::Layer(i) => {
                            let (id, name, visible, _, inked) = &v.layers[*i];
                            let eye = if *visible { "●" } else { "○" };
                            if ui.add(egui::Button::new(eye).frame(false)).on_hover_text("Show or hide").clicked() {
                                out.push(LayerAction::Toggle(*id));
                            }
                            let picked = !pt.text_row && v.layer == *id;
                            match &mut pt.renaming {
                                Some((rid, text)) if rid == id => {
                                    let edit = ui.add_sized([w - 56.0, ROW_H - 6.0], egui::TextEdit::singleline(text));
                                    edit.request_focus();
                                    if edit.lost_focus() {
                                        out.push(LayerAction::Rename(*id, text.clone()));
                                    }
                                }
                                _ => {
                                    let label = egui::Button::selectable(picked, name.as_str());
                                    let resp = ui.add_sized([w - 56.0, ROW_H - 6.0], label).on_hover_text("Double-click to rename");
                                    if resp.double_clicked() {
                                        pt.renaming = Some((*id, name.clone()));
                                    } else if resp.clicked() {
                                        out.push(LayerAction::Select(*id));
                                    }
                                }
                            }
                            if *inked {
                                ui.label(egui::RichText::new("•").color(crate::MUTED)).on_hover_text("Has ink on this frame");
                            }
                        }
                    }
                });
            }
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button("+").on_hover_text("New layer above").clicked() {
                    out.push(LayerAction::Add);
                }
                if ui.button("↑").on_hover_text("Move up").clicked() {
                    out.push(LayerAction::Up);
                }
                if ui.button("↓").on_hover_text("Move down").clicked() {
                    out.push(LayerAction::Down);
                }
                let can_delete = !pt.text_row && v.layers.len() > 1;
                if ui.add_enabled(can_delete, egui::Button::new("Delete")).on_hover_text("Delete the layer (Cmd-Z brings it back)").clicked() {
                    out.push(LayerAction::Delete);
                }
            });
            if !pt.text_row
                && let Some((_, _, _, opacity, _)) = v.layers.iter().find(|l| l.0 == v.layer)
            {
                let mut o = *opacity;
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new("Opacity").color(crate::MUTED));
                    if ui.add(egui::Slider::new(&mut o, 0.0..=1.0).show_value(false)).changed() {
                        out.push(LayerAction::Opacity(o));
                    }
                });
            }
        });
    });
    out
}

/// The timeline: play, the frames, adding and removing them, the speed.
fn timeline(ui: &mut egui::Ui, rect: Rect, v: &DocView, playing: bool) -> Vec<TimeAction> {
    let mut out = Vec::new();
    ui.painter().rect_filled(rect, 0.0, crate::SHEET);
    ui.painter().line_segment([rect.left_top(), rect.right_top()], egui::Stroke::new(1.0, Color32::from_black_alpha(28)));
    let inner = rect.shrink2(vec2(16.0, 8.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(inner).layout(egui::Layout::left_to_right(egui::Align::Center)), |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        // Play or pause, drawn.
        let (r, resp) = ui.allocate_exact_size(vec2(36.0, 36.0), egui::Sense::click());
        ui.painter().circle_filled(r.center(), 17.0, if resp.hovered() { board::SELECT_BLUE } else { board::SELECT_BLUE.gamma_multiply(0.85) });
        let c = r.center();
        if playing {
            for dx in [-4.5, 4.5] {
                ui.painter().rect_filled(Rect::from_center_size(c + vec2(dx, 0.0), vec2(4.0, 13.0)), 1.0, Color32::WHITE);
            }
        } else {
            let tri = vec![c + vec2(-4.0, -7.0), c + vec2(7.0, 0.0), c + vec2(-4.0, 7.0)];
            ui.painter().add(egui::Shape::convex_polygon(tri, Color32::WHITE, egui::Stroke::NONE));
        }
        if resp.on_hover_text(if playing { "Pause" } else { "Play" }).clicked() {
            out.push(if playing { TimeAction::Pause } else { TimeAction::Play });
        }
        ui.label(egui::RichText::new(format!("{} / {}", v.frame + 1, v.frames)).color(crate::MUTED).monospace());
        ui.separator();
        // The frames: room for them all, scrolling when there are many.
        let room = (ui.available_width() - 420.0).max(120.0);
        egui::ScrollArea::horizontal().max_width(room).id_salt("timeline-frames").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 3.0;
                for f in 0..v.frames {
                    let (r, resp) = ui.allocate_exact_size(vec2(26.0, 32.0), egui::Sense::click());
                    let on = f == v.frame;
                    let fill = if on { board::SELECT_BLUE } else if resp.hovered() { Color32::from_black_alpha(26) } else { Color32::from_black_alpha(12) };
                    ui.painter().rect_filled(r, 4.0, fill);
                    let text = if on { Color32::WHITE } else { crate::MUTED };
                    ui.painter().text(r.center() - vec2(0.0, 4.0), egui::Align2::CENTER_CENTER, format!("{}", f + 1), egui::FontId::monospace(10.0), text);
                    if v.inked.get(f).copied().unwrap_or(false) {
                        ui.painter().circle_filled(r.center() + vec2(0.0, 9.0), 2.5, text);
                    }
                    if on {
                        resp.scroll_to_me(None);
                    }
                    if resp.clicked() {
                        out.push(TimeAction::Go(f));
                    }
                }
            });
        });
        if ui.button("+ Frame").on_hover_text("A new empty frame after this one").clicked() {
            out.push(TimeAction::Add);
        }
        if ui.button("Duplicate").on_hover_text("A copy of this frame after it").clicked() {
            out.push(TimeAction::Duplicate);
        }
        if ui.button("Delete").on_hover_text("Delete this frame (Cmd-Z brings it back)").clicked() {
            out.push(TimeAction::Delete);
        }
        ui.separator();
        let mut fps = v.fps;
        if ui.add(egui::DragValue::new(&mut fps).range(1.0..=60.0).speed(0.2).max_decimals(0).suffix(" fps")).changed() {
            out.push(TimeAction::Fps(fps));
        }
        let mut onion = v.onion;
        if ui.checkbox(&mut onion, "Onion skin").on_hover_text("The frame before, faintly, under this one").changed() {
            out.push(TimeAction::Onion(onion));
        }
    });
    out
}

/// A page's own camera: its ink and text are an infinite plane, panned in
/// screen points, zoomed and turned about a point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageView {
    pub offset: egui::Vec2,
    pub zoom: f32,
    /// Radians, clockwise on screen.
    pub angle: f32,
}

impl Default for PageView {
    fn default() -> Self {
        PageView { offset: egui::Vec2::ZERO, zoom: 1.0, angle: 0.0 }
    }
}

/// A turn this close to upright settles upright.
pub const UPRIGHT_SNAP: f32 = 2.0 * std::f32::consts::PI / 180.0;

pub const PAGE_MIN_ZOOM: f32 = 0.05;
pub const PAGE_MAX_ZOOM: f32 = 40.0;
/// Zoom per point of mouse wheel (the board's rate).
const WHEEL_RATE: f32 = super::camera::WHEEL_ZOOM_RATE as f32;
/// Points per mouse-wheel line.
const LINE_POINTS: f32 = 50.0;

impl PageView {
    /// How the page's ink maps to the screen through this view.
    pub fn place(&self, content: Rect, card_w: f64) -> ink::Place {
        let base = page_place(content, card_w);
        ink::Place {
            origin: base.origin + self.offset,
            px_per_local: base.px_per_local * self.zoom,
            rot: egui::emath::Rot2::from_angle(self.angle),
        }
    }

    /// Turns the page by `radians` keeping the page point under `at` where
    /// it is.
    pub fn rotate_at(&mut self, radians: f32, at: Pos2, content: Rect) {
        if !radians.is_finite() {
            return;
        }
        let origin = content.min + self.offset;
        let origin = at + egui::emath::Rot2::from_angle(radians) * (origin - at);
        self.offset = origin - content.min;
        self.angle = (self.angle + radians).rem_euclid(std::f32::consts::TAU);
        if self.angle > std::f32::consts::PI {
            self.angle -= std::f32::consts::TAU;
        }
    }

    /// Turns the page upright about `at` (for typing, or a near miss).
    pub fn upright(&mut self, at: Pos2, content: Rect) {
        let a = self.angle;
        self.rotate_at(-a, at, content);
        self.angle = 0.0;
    }

    pub fn pan(&mut self, delta: egui::Vec2) {
        if delta.is_finite() {
            self.offset += delta;
        }
    }

    /// Zooms by `factor` keeping the page point under `at` where it is.
    pub fn zoom_at(&mut self, factor: f32, at: Pos2, content: Rect) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let zoom = (self.zoom * factor).clamp(PAGE_MIN_ZOOM, PAGE_MAX_ZOOM);
        let k = zoom / self.zoom;
        let origin = content.min + self.offset;
        let origin = at + (origin - at) * k;
        self.offset = origin - content.min;
        self.zoom = zoom;
    }
}

#[derive(Clone, Debug)]
pub struct Full {
    pub rel: String,
    pub tool: Tool,
    /// The page's camera.
    pub view: PageView,
    /// A drag panning the page, and where the pointer last was.
    pub drag: Option<Pos2>,
    /// Made by the + ball this time: removed again if left untouched.
    pub fresh: bool,
}

/// The toolbar's height, and the page's text margin.
pub const TOOLBAR_H: f32 = 108.0;
/// The timeline's height along the bottom.
pub const TIMELINE_H: f32 = 56.0;
/// The layers panel's width, and a row's height in it.
const PANEL_W: f32 = 250.0;
const ROW_H: f32 = 28.0;
const TEXT_MARGIN: f32 = 56.0;
/// A new note's card width; its height follows the window's shape.
const NEW_CARD_W: f64 = 320.0;
/// Where a new note's card goes: a little below and right of the middle.
const NEW_OFFSET: DVec2 = DVec2::new(60.0, 40.0);
#[cfg(test)]
const TYPE_SCALE: f32 = 1.3;
/// A page's text is set in the page's own units: on a page this many
/// points wide the body is TYPE_SCALE × BODY_PT, with TEXT_MARGIN margins.
/// So its lines break the same at any zoom and in any window.
const REF_PAGE_PX: f32 = 1200.0;
/// The size the page's line breaks are worked out at (once, whatever the
/// zoom: egui snaps glyphs to pixels, so laying out again at another size
/// could break a line elsewhere).
const REF_PX: f32 = 32.0;
/// The largest size glyphs are drawn at; bigger text is that, scaled.
const RASTER_MAX_PX: f32 = 96.0;
/// Text smaller than this on screen isn't drawn.
const TEXT_MIN_PX: f32 = 1.5;

/// A page's text column and type, in the page's units.
#[derive(Clone, Copy, Debug, PartialEq)]
struct PageText {
    margin: f32,
    top: f32,
    column: f32,
    font: f32,
}

impl PageText {
    /// A page `card_w` wide with its body `size` points on a page
    /// REF_PAGE_PX wide.
    fn of(card_w: f64, size: f32) -> PageText {
        let w = card_w.max(1.0) as f32;
        let k = w / REF_PAGE_PX;
        PageText {
            margin: TEXT_MARGIN * k,
            top: 32.0 * k,
            column: (w - 2.0 * TEXT_MARGIN * k).max(1.0),
            font: size.max(1.0) * k,
        }
    }

    /// The wrap argument of `cards::layout_job` for the reference layout:
    /// the column at REF_PX type.
    fn ref_wrap(&self) -> f32 {
        self.column / self.font * cards::BODY_PT
    }
}

/// A size on 12 steps an octave, so zooming reuses a few glyph sizes.
fn raster_px(px: f32) -> f32 {
    2f32.powf((12.0 * px.log2()).round() / 12.0).min(RASTER_MAX_PX)
}

/// The toolbar's colour swatches.
const SWATCHES: [[u8; 3]; 6] = [
    [0x1c, 0x1c, 0x1c],
    [0x1f, 0x6f, 0xd6],
    [0xd6, 0x3a, 0x2a],
    [0x2f, 0x9a, 0x5a],
    [0xe0, 0xa0, 0x1f],
    [0x8a, 0x4f, 0xc8],
];

/// What the lasso's bar asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LassoAction {
    Delete,
    Recolor,
    Deselect,
}

/// What a formatting button asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Format {
    Wrap(&'static str),
    Lines(tools::LineKind),
}

fn bar_label(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).color(crate::MUTED));
}

/// A colour's dot, ringed when it is the one in use.
fn swatch(ui: &mut egui::Ui, c: [u8; 3], current: [u8; 3]) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(24.0, 24.0), egui::Sense::click());
    ui.painter().circle_filled(r.center(), 9.0, Color32::from_rgb(c[0], c[1], c[2]));
    if current == c {
        ui.painter().circle_stroke(r.center(), 11.5, egui::Stroke::new(2.0, crate::INK));
    }
    resp
}

/// Text: the face, the size, and the formatting buttons (they act on the
/// editor's selection).
fn text_bar(ui: &mut egui::Ui, text: &mut ink::TextSettings) -> Option<Format> {
    egui::ComboBox::from_id_salt("page-face")
        .selected_text(text.font.clone())
        .width(120.0)
        .show_ui(ui, |ui| {
            for (name, _) in tools::FACES {
                ui.selectable_value(&mut text.font, name.to_owned(), name);
            }
        });
    bar_label(ui, "Size");
    ui.add(egui::Slider::new(&mut text.size, 10.0..=48.0).max_decimals(0));
    ui.separator();
    let mut out = None;
    let buttons: [(&str, &str, Format); 5] = [
        ("B", "Bold", Format::Wrap("**")),
        ("I", "Italic", Format::Wrap("*")),
        ("S", "Strikethrough", Format::Wrap("~~")),
        ("H", "Heading (again for smaller, then plain)", Format::Lines(tools::LineKind::Heading)),
        ("•", "Bulleted list", Format::Lines(tools::LineKind::Bullet)),
    ];
    for (label, tip, f) in buttons {
        let mut t = egui::RichText::new(label).size(16.0);
        t = match label {
            "B" => t.strong(),
            "I" => t.italics(),
            "S" => t.strikethrough(),
            _ => t,
        };
        // Not focusable, so a click leaves the text's selection alone.
        let b = egui::Button::new(t).min_size(vec2(32.0, 28.0));
        if ui.add(b).on_hover_text(tip).clicked() {
            out = Some(f);
        }
    }
    out
}

/// Brush: its kind, size and pressure, and colours.
fn brush_bar(ui: &mut egui::Ui, prefs: &mut ink::ToolPrefs) {
    let pen = &mut prefs.pen;
    for k in ink::BrushKind::ALL {
        let name = k.name();
        let label = format!("{}{}", name[..1].to_uppercase(), &name[1..]);
        if ui.selectable_label(pen.kind == k, label).clicked() {
            pen.kind = k;
        }
    }
    ui.separator();
    bar_label(ui, "Size");
    ui.add(egui::Slider::new(&mut pen.size_px, 0.5..=60.0).logarithmic(true).max_decimals(1).suffix(" px"));
    let (r, _) = ui.allocate_exact_size(vec2(30.0, 30.0), egui::Sense::hover());
    let c = pen.color;
    ui.painter().circle_filled(r.center(), (pen.size_px / 2.0).clamp(0.5, 14.0), Color32::from_rgb(c[0], c[1], c[2]));
    ui.separator();
    ui.checkbox(&mut pen.pressure, "Pressure")
        .on_hover_text("Off: the full width whatever the pressure");
    if pen.pressure {
        ui.add(egui::Slider::new(&mut pen.response, 0.3..=3.0).logarithmic(true).max_decimals(2).text("response"))
            .on_hover_text("Below 1 a light touch draws wider; above 1 it takes a firmer press");
    }
    ui.separator();
    for c in SWATCHES {
        if swatch(ui, c, pen.color).clicked() {
            pen.color = c;
        }
    }
    let mut remove = None;
    for (i, c) in prefs.favorites.iter().enumerate() {
        let resp = swatch(ui, *c, prefs.pen.color).on_hover_text("Right-click to remove");
        if resp.clicked() {
            prefs.pen.color = *c;
        }
        if resp.secondary_clicked() {
            remove = Some(i);
        }
    }
    if let Some(i) = remove {
        prefs.favorites.remove(i);
    }
    ui.color_edit_button_srgb(&mut prefs.pen.color);
    let c = prefs.pen.color;
    if ui.button("+").on_hover_text("Keep this colour").clicked() && !prefs.favorites.contains(&c) && !SWATCHES.contains(&c) {
        prefs.favorites.push(c);
        if prefs.favorites.len() > 12 {
            prefs.favorites.remove(0);
        }
    }
}

/// Eraser: size, pressure, and whole strokes or only what it passes over.
fn eraser_bar(ui: &mut egui::Ui, eraser: &mut ink::EraserSettings) {
    let modes = [
        (ink::EraseMode::Mask, "Mask", "Takes away exactly what it covers, any part of a stroke's width; the strokes stay underneath"),
        (ink::EraseMode::Partial, "Cut", "Cuts the strokes it passes over into pieces"),
        (ink::EraseMode::Whole, "Whole strokes", "Takes away every stroke it touches"),
    ];
    for (mode, label, tip) in modes {
        if ui.selectable_label(eraser.mode == mode, label).on_hover_text(tip).clicked() {
            eraser.mode = mode;
        }
    }
    ui.separator();
    bar_label(ui, "Size");
    ui.add(egui::Slider::new(&mut eraser.size_px, 4.0..=160.0).logarithmic(true).max_decimals(0).suffix(" px"));
    ui.checkbox(&mut eraser.pressure, "Pressure").on_hover_text("A lighter touch erases a narrower path");
}

/// Lasso: what it holds, and what to do with it.
fn lasso_bar(ui: &mut egui::Ui, picked: usize, brush: [u8; 3]) -> Option<LassoAction> {
    if picked == 0 {
        bar_label(ui, "Draw a loop around strokes to select them");
        return None;
    }
    let mut out = None;
    bar_label(ui, &format!("{picked} stroke{} selected · drag to move", if picked == 1 { "" } else { "s" }));
    if ui.button("Delete").clicked() {
        out = Some(LassoAction::Delete);
    }
    let c = Color32::from_rgb(brush[0], brush[1], brush[2]);
    if ui.button(egui::RichText::new("● Recolour").color(c)).on_hover_text("To the brush's colour").clicked() {
        out = Some(LassoAction::Recolor);
    }
    if ui.button("Deselect").clicked() {
        out = Some(LassoAction::Deselect);
    }
    out
}

/// The request that moves a note into the vault trash (undoable).
pub fn delete_request(note: &NoteMeta) -> WriteRequest {
    WriteRequest {
        kind: WriteKind::Edit(Op::DeleteNote),
        cmds: vec![VaultCmd::Restore {
            files: vec![RestoreFile { rel: note.rel.clone(), expect: Some(note.hash), text: None }],
        }],
    }
}

/// Whether a note's body holds anything but whitespace.
pub fn has_text(note: &NoteMeta) -> bool {
    note.text.get(note.body_start..).is_some_and(|b| !b.trim().is_empty())
}

/// Paints a note's cels (by id, with their opacity), bottom first, through
/// the tiles.
#[allow(clippy::too_many_arguments)]
pub(super) fn paint_cels(
    tiles: &mut super::tiles::Tiles,
    ink: &ink::Ink,
    ctx: &egui::Context,
    painter: &egui::Painter,
    rel: &str,
    cels: &[(u32, f32)],
    place: ink::Place,
    clip: Rect,
    now: f64,
) {
    for &(id, opacity) in cels {
        let Some(d) = ink.cel(rel, id) else { continue };
        let generation = ink.cel_generation(rel, id);
        let key = format!("{rel}#{id}");
        let look = ink::Look { opacity, fade: None };
        tiles.paint(ctx, painter, &key, d, generation, ink.root(), place, clip, look, now);
    }
}

/// How a page's ink maps onto its content (under the toolbar): the note's
/// card width spans the content's width.
pub fn page_place(content: Rect, card_w: f64) -> ink::Place {
    ink::Place::of(content, content.width() / card_w.max(1.0) as f32)
}

impl Space {
    pub(super) fn card_w(&self, rel: &str) -> f64 {
        self.index
            .as_ref()
            .and_then(|i| i.notes.get(rel))
            .and_then(|n| n.rect)
            .map_or(CARD_W, |r| r.w)
    }

    /// The page under the toolbar.
    pub(super) fn page_content(canvas: Rect) -> Rect {
        Rect::from_min_max(canvas.min + vec2(0.0, TOOLBAR_H), canvas.max - vec2(0.0, TIMELINE_H))
    }

    /// Opens `rel`'s page, zooming out of its card.
    pub(super) fn open_full(&mut self, rel: &str, now: f64) {
        let Some(index) = self.index.clone() else {
            return;
        };
        if !index.notes.contains_key(rel) || super::frames::is_folder_note(rel) {
            return;
        }
        let Some(card) = self.card_screen_rect(rel) else {
            return;
        };
        self.interaction = Default::default();
        self.selection = Some(super::Selection::Card(rel.to_owned()));
        self.explorer_sync = Some(rel.to_owned());
        self.zoom = Some(Zoom { rel: rel.to_owned(), from: card, to: self.canvas, start: now, opening: true });
        self.full_next = Some(Full {
            rel: rel.to_owned(),
            tool: Tool::Text,
            view: PageView::default(),
            drag: None,
            fresh: false,
        });
    }

    /// The zoom has landed: the page is open.
    fn land_open(&mut self) {
        let Some(full) = self.full_next.take() else {
            return;
        };
        let note = self.index.as_ref().and_then(|i| i.notes.get(&full.rel)).cloned();
        if let Some(note) = &note {
            self.open_editor(note, EditCursor::End);
        }
        self.full = Some(full);
    }

    /// The + ball: a note made now, a little off the middle of the board
    /// where there is room, and its blank page opened out of the ball.
    pub(super) fn create_and_open(&mut self, view: &VaultView, now: f64) {
        let Some(index) = self.sync(view) else {
            return;
        };
        let folder = self.frames.nearest(&self.camera.focus).to_owned();
        let f = self.frames.frame(&self.camera.focus);
        let mut center = if self.canvas.is_finite() {
            self.camera.from_screen(f, self.frames.frame(&folder), self.canvas.center(), self.canvas)
        } else {
            self.camera.center
        };
        if !center.is_finite() {
            center = DVec2::ZERO;
        }
        let page = Self::page_content(self.canvas);
        let aspect = if page.width() > 0.0 { (page.height() / page.width()) as f64 } else { 0.65 };
        let size = (NEW_CARD_W, (NEW_CARD_W * aspect).clamp(120.0, 600.0));
        let occupied: Vec<layout::Rect> = index
            .notes
            .values()
            .filter(|n| n.folder == folder)
            .map(|n| n.rect.unwrap_or(n.placed))
            .collect();
        let anchor = center + NEW_OFFSET;
        let spot = layout::place_free(&occupied, size, (anchor.x - size.0 / 2.0, anchor.y - size.1 / 2.0), layout::GAP);
        let request = interact::create_page_request(&index, &folder, DVec2::new(spot.x, spot.y), size);
        let Some(VaultCmd::CreateNote { rel, .. }) = request.cmds.first().cloned() else {
            return;
        };
        self.outbox.push(Sent::new(request));
        self.exit_edit();
        self.interaction = Default::default();
        self.selection = Some(super::Selection::Card(rel.clone()));
        let ball = Rect::from_center_size(board::ball_center(self.canvas), egui::Vec2::splat(2.0 * board::BALL_RADIUS));
        self.zoom = Some(Zoom { rel: rel.clone(), from: ball, to: self.canvas, start: now, opening: true });
        self.full_next =
            Some(Full { rel, tool: Tool::Text, view: PageView::default(), drag: None, fresh: true });
    }

    /// Back to the board: the page zooms into its card. A + page left
    /// untouched is removed again.
    pub(super) fn leave_full(&mut self, now: f64) {
        let Some(full) = self.full.take() else {
            return;
        };
        self.ink.finish();
        self.ink.pen = false;
        let typed = self.editor.as_ref().is_some_and(|e| e.rel == full.rel && !e.text.trim().is_empty());
        self.exit_edit();
        let inked = self.ink.get(&full.rel).is_some_and(|l| !l.strokes.is_empty());
        if full.fresh && !typed && !inked {
            self.drop_if_empty.push(full.rel.clone());
            return;
        }
        let to = self.card_screen_rect(&full.rel).unwrap_or_else(|| {
            Rect::from_center_size(self.canvas.center() + vec2(60.0, 40.0), vec2(160.0, 110.0))
        });
        self.zoom = Some(Zoom { rel: full.rel, from: self.canvas, to, start: now, opening: false });
    }

    /// Removes the untouched + notes once a snapshot holds them.
    pub(super) fn drop_empty_notes(&mut self) {
        let Some(index) = self.index.clone() else {
            return;
        };
        let mut waiting = Vec::new();
        for rel in std::mem::take(&mut self.drop_if_empty) {
            match index.notes.get(&rel) {
                Some(note) => {
                    let inked = self.ink.layer(&rel).is_some_and(|l| !l.strokes.is_empty());
                    if !has_text(note) && !inked {
                        self.outbox.push(Sent::new(delete_request(note)));
                    }
                }
                None => waiting.push(rel),
            }
        }
        self.drop_if_empty = waiting;
    }

    /// Moves notes into the vault trash as one write (one Cmd-Z brings
    /// them all back).
    pub(super) fn delete_notes(&mut self, rels: &[String]) {
        let Some(index) = self.index.clone() else {
            return;
        };
        let notes: Vec<&NoteMeta> = rels.iter().filter_map(|r| index.notes.get(r)).collect();
        if notes.is_empty() {
            return;
        }
        if self.editor.as_ref().is_some_and(|e| rels.contains(&e.rel)) {
            self.exit_edit();
        }
        self.picked.retain(|r| !rels.contains(r));
        self.selection = self.picked.last().map(|r| super::Selection::Card(r.clone()));
        let files = notes
            .iter()
            .map(|n| RestoreFile { rel: n.rel.clone(), expect: Some(n.hash), text: None })
            .collect();
        self.outbox.push(Sent::new(WriteRequest {
            kind: WriteKind::Edit(Op::DeleteNote),
            cmds: vec![VaultCmd::Restore { files }],
        }));
    }

    /// Paints a page at `rect` (the zoom in flight): its colour and ink.
    fn paint_page_at(&mut self, painter: &egui::Painter, rel: &str, rect: Rect) {
        let k = (rect.width() / self.canvas.width().max(1.0)).clamp(0.0, 1.0);
        let corner = 14.0 * (1.0 - k);
        painter.add(board::card_shadow(1.0).as_shape(rect, corner));
        painter.rect_filled(rect, corner, crate::SHEET);
        let content = Rect::from_min_max(rect.min + vec2(0.0, TOOLBAR_H * k), rect.max);
        let place = page_place(content, self.card_w(rel));
        let ctx = painter.ctx().clone();
        let cels = self.ink.doc(rel).map(|d| d.stack(d.frame).0).unwrap_or_default();
        paint_cels(&mut self.tiles, &self.ink, &ctx, painter, rel, &cels, place, content, self.now);
    }

    /// The zoom between card and page, over the board. When an opening
    /// zoom lands, the page opens.
    pub(super) fn show_zoom(&mut self, ui: &egui::Ui, canvas: Rect, now: f64) {
        let Some(zoom) = self.zoom.clone() else {
            return;
        };
        if zoom.done(now) {
            self.zoom = None;
            if zoom.opening {
                self.land_open();
            }
            ui.ctx().request_repaint();
            return;
        }
        let painter = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("page-zoom")));
        let painter = painter.with_clip_rect(canvas);
        self.paint_page_at(&painter, &zoom.rel, zoom.rect(now));
        ui.ctx().request_repaint();
    }

    /// The whole window for the open page.
    pub(super) fn show_full(
        &mut self,
        ui: &mut egui::Ui,
        canvas: Rect,
        now: f64,
        mut pen: crate::tablet::Frame,
        pinch_pan: egui::Vec2,
        wacom: crate::wacom::TwoFingers,
    ) {
        let Some(full) = self.full.clone() else {
            return;
        };
        let painter = ui.painter_at(canvas);
        painter.rect_filled(canvas, 0.0, crate::SHEET);
        let content = Self::page_content(canvas);
        let card_w = self.card_w(&full.rel);
        let ball_at = board::ball_center(canvas);
        let toolbar = Rect::from_min_max(canvas.min, egui::pos2(canvas.max.x, content.min.y));
        let mut view = full.view;
        let mut drag = full.drag;
        let hover_at = ui.input(|i| i.pointer.hover_pos()).filter(|p| content.contains(*p));
        // A pinch's fingers sliding together pan as it zooms.
        view.pan(pinch_pan);
        // A Wacom tablet's two fingers pan, zoom and turn the page at once,
        // about the point between them (the tablet maps onto the window).
        let mut rotated = false;
        if wacom.active {
            let size = canvas.size();
            let at = canvas.min + vec2(wacom.center[0] * size.x, wacom.center[1] * size.y);
            view.pan(vec2(wacom.pan[0] * size.x, wacom.pan[1] * size.y));
            view.zoom_at(wacom.zoom, at, content);
            view.rotate_at(wacom.turn, at, content);
            rotated = true;
        }
        // Whether a point is on the text column, in the page's own units
        // (right however the page is turned): a press off it, with the Text
        // tool, pans the page.
        let page_text = PageText::of(card_w, self.ink.prefs.text.size);
        let on_text = |view: &PageView, pos: Pos2| {
            let l = view.place(content, card_w).to_local(pos);
            l.x >= page_text.margin && l.x <= page_text.margin + page_text.column && l.y >= page_text.top
        };
        // Space held pans with any tool but Text (where it types a space).
        let space_held = ui.input(|i| i.key_down(egui::Key::Space));
        // A touch screen's two-finger drag and pinch (egui measures the
        // fingers); trackpad and tablet gestures come as events below.
        if let Some(touch) = ui.input(|i| i.multi_touch()) {
            view.pan(touch.translation_delta);
            view.zoom_at(touch.zoom_delta, touch.center_pos, content);
        }
        // The lasso's and eraser's state, fresh for each page.
        let mut pt = std::mem::take(&mut self.page_tools);
        if pt.rel != full.rel {
            pt = PageTools { rel: full.rel.clone(), prefs_dirty: pt.prefs_dirty, ..PageTools::default() };
        }
        let eraser = self.ink.prefs.eraser;
        let mut tool = full.tool;
        // A letter picks a tool while nothing is being typed.
        if !ui.ctx().egui_wants_keyboard_input() && self.ink.live.is_none() {
            for t in Tool::ALL {
                if ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, t.key())) {
                    tool = t;
                }
            }
        }

        // Playing: the frame shown follows the clock.
        let (frames, fps) = self.ink.doc(&full.rel).map_or((1, 12.0), |d| (d.frames, d.fps));
        if let Some((start, from)) = pt.playing {
            if frames > 1 {
                let f = (from + ((now - start) * fps as f64).floor().max(0.0) as usize) % frames;
                self.ink.show_frame(&full.rel, f);
                ui.ctx().request_repaint();
            } else {
                pt.playing = None;
            }
        }
        // , and . step a frame back and on while nothing is being typed.
        if !ui.ctx().egui_wants_keyboard_input() {
            let step = ui.input_mut(|i| {
                i.consume_key(egui::Modifiers::NONE, egui::Key::Period) as i32
                    - i.consume_key(egui::Modifiers::NONE, egui::Key::Comma) as i32
            });
            if step != 0 {
                pt.playing = None;
                pt.picked.clear();
                self.ink.doc_set(&full.rel, |d| d.frame = (d.frame as i32 + step).rem_euclid(d.frames as i32) as usize);
            }
        }
        // The layers panel, over the page's corner: presses there are its.
        let rows = self.ink.doc(&full.rel).map_or(1, |d| d.layers.len()) + 1;
        let panel = layers_rect(content, rows, pt.layers_closed);

        // Pointer and gesture events in the order they came: fingers move
        // the view while the pen keeps drawing, each sample placed with the
        // view as it was at that moment.
        let layer = ui.layer_id();
        let ours = |pos: Pos2| {
            canvas.contains(pos)
                && ui.ctx().layer_id_at(pos).is_none_or(|l| l == layer || l.order == egui::Order::Background)
        };
        let mut back = false;
        let events = ui.input(|i| i.events.clone());
        // Each pointer event takes what the pen said at that spot (pressure,
        // tilt, rotation, time); without a pen monitor, egui's touch force.
        let frame_time = ui.input(|i| i.time);
        let last_time = self.ink.live.as_ref().and_then(|l| l.samples.last()).map(|s| s.time);
        let mut sample_at = |pos: Pos2, force: Option<f32>, place: ink::Place| match pen.at(pos) {
            Some(st) => ink::Sample {
                pos: place.to_local(pos),
                pressure: st.pressure,
                tilt: st.tilt,
                rotation: st.rotation,
                tangential: st.tangential,
                time: st.time,
            },
            // No pen event matched: keep the stroke on one clock (the
            // pen's, when the stroke has one) rather than mixing in egui's.
            None => ink::Sample {
                time: last_time.unwrap_or(frame_time),
                ..ink::Sample::at(place.to_local(pos), force.unwrap_or(ink::MOUSE_PRESSURE))
            },
        };
        // Erases along the way from the last spot to `to` (page units), so
        // a fast stroke of the eraser leaves no gaps.
        let erase_to = |ink: &mut ink::Ink, from: Option<egui::Vec2>, to: egui::Vec2, r: f32| {
            let from = from.unwrap_or(to);
            let n = (((to - from).length() / (r * 0.5).max(1e-3)).ceil() as usize).clamp(1, 200);
            ink.edit(&full.rel, |d| {
                for k in 1..=n {
                    d.erase(from + (to - from) * (k as f32 / n as f32), r, eraser.mode == ink::EraseMode::Whole);
                }
            });
        };
        let mut pointer = hover_at.unwrap_or(content.center());
        for event in &events {
            if let egui::Event::Touch { force: Some(f), .. } = event {
                self.ink.force = Some(*f);
            }
            let force = self.ink.force;
            let place = view.place(content, card_w);
            match event {
                egui::Event::PointerMoved(pos) if drag.is_some() => {
                    pointer = *pos;
                    if let Some(last) = drag {
                        view.pan(*pos - last);
                    }
                    drag = Some(*pos);
                }
                egui::Event::PointerMoved(pos) => {
                    pointer = *pos;
                    if self.ink.live.is_some() {
                        let at = sample_at(*pos, force, place);
                        self.ink.extend(at);
                    } else if let Some((brush, samples, pieces)) = &mut pt.mask {
                        // The mask eraser: each move a piece on top.
                        let s = sample_at(*pos, force, place);
                        if let Some(&last) = samples.last() {
                            self.ink.mask_piece(&full.rel, brush, last, s);
                            *pieces += 1;
                        }
                        samples.push(s);
                        pt.erasing = Some(s.pos);
                    } else if pt.erasing.is_some() {
                        let s = sample_at(*pos, force, place);
                        let r = eraser.radius_px(s.pressure) / place.px_per_local;
                        erase_to(&mut self.ink, pt.erasing, s.pos, r);
                        pt.erasing = Some(s.pos);
                    } else if let Some(start) = pt.moving {
                        let to = place.to_local(*pos);
                        if let Some(base) = self.ink.base(&full.rel) {
                            let picked = pt.picked.clone();
                            self.ink.edit(&full.rel, |d| {
                                *d = base;
                                d.shift(&picked, to - start);
                            });
                        }
                    } else if !pt.lasso.is_empty() {
                        pt.lasso.push(place.to_local(*pos));
                    }
                }
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, .. }
                    if ours(*pos) && !panel.contains(*pos) =>
                {
                    let on_page = content.contains(*pos);
                    let pans = on_page
                        && match tool {
                            Tool::Hand => true,
                            Tool::Text => !on_text(&view, *pos),
                            _ => space_held,
                        };
                    if self.ball.contains(ball_at, *pos) {
                        self.ball.press();
                        back = true;
                    } else if tool == Tool::Text && view.angle != 0.0 && on_page && !pans {
                        // Typing needs the page upright: a tap on a turned
                        // page's text turns it back about the tap.
                        view.upright(*pos, content);
                    } else if pans {
                        drag = Some(*pos);
                    } else if on_page {
                        if tool != Tool::Text && tool != Tool::Hand {
                            // Drawing stops the playback, on the frame it's on.
                            pt.playing = None;
                        }
                        match tool {
                            Tool::Brush => {
                                self.ink.pen = true;
                                let at = sample_at(*pos, force, place);
                                self.ink.begin(&full.rel, at, place.px_per_local);
                            }
                            Tool::Eraser => {
                                self.ink.checkpoint(&full.rel);
                                let s = sample_at(*pos, force, place);
                                if eraser.mode == ink::EraseMode::Mask {
                                    let brush = eraser.brush(place.px_per_local);
                                    self.ink.mask_piece(&full.rel, &brush, s, s);
                                    pt.mask = Some((brush, vec![s], 1));
                                } else {
                                    let r = eraser.radius_px(s.pressure) / place.px_per_local;
                                    erase_to(&mut self.ink, None, s.pos, r);
                                }
                                pt.erasing = Some(s.pos);
                            }
                            Tool::Lasso => {
                                let at = place.to_local(*pos);
                                let grab = 6.0 / place.px_per_local;
                                let on_picked = !pt.picked.is_empty()
                                    && self
                                        .ink
                                        .get(&full.rel)
                                        .and_then(|d| d.bounds(&pt.picked))
                                        .is_some_and(|b| b.expand(grab).contains(at.to_pos2()));
                                if on_picked {
                                    // A press on the picked strokes moves them.
                                    self.ink.checkpoint(&full.rel);
                                    pt.moving = Some(at);
                                } else {
                                    pt.picked.clear();
                                    pt.lasso = vec![at];
                                }
                            }
                            Tool::Text | Tool::Hand => {}
                        }
                    }
                }
                egui::Event::PointerButton { pressed: false, .. } => {
                    self.ball.release();
                    self.ink.finish();
                    drag = None;
                    if let Some((brush, samples, pieces)) = pt.mask.take() {
                        // One eraser stroke in place of its pieces.
                        self.ink.mask_finish(&full.rel, &brush, pieces, &samples);
                        pt.erasing = None;
                    } else if pt.erasing.take().is_some() {
                        self.ink.commit(&full.rel);
                    }
                    if pt.moving.take().is_some() {
                        self.ink.commit(&full.rel);
                    }
                    if pt.lasso.len() >= 3 {
                        pt.picked = self.ink.get(&full.rel).map(|d| d.pick(&pt.lasso)).unwrap_or_default();
                    }
                    pt.lasso.clear();
                }
                // Two-finger scroll pans; Cmd+scroll and a mouse wheel zoom.
                // (While a Wacom tablet's fingers lead, its driver's copies
                // of the gesture are ignored.)
                egui::Event::MouseWheel { unit, delta, modifiers, .. } if content.contains(pointer) && !wacom.active => {
                    let points = match unit {
                        egui::MouseWheelUnit::Point => *delta,
                        egui::MouseWheelUnit::Line => *delta * LINE_POINTS,
                        egui::MouseWheelUnit::Page => *delta * LINE_POINTS * 10.0,
                    };
                    if modifiers.command || modifiers.ctrl || *unit != egui::MouseWheelUnit::Point {
                        view.zoom_at((points.y * WHEEL_RATE).exp(), pointer, content);
                    } else {
                        view.pan(points);
                    }
                }
                // A pinch: the change in distance between the fingers.
                egui::Event::Zoom(factor) if content.contains(pointer) && !wacom.active => {
                    view.zoom_at(*factor, pointer, content);
                }
                // Two fingers turning: the page turns about the pointer.
                egui::Event::Rotate(radians) if content.contains(pointer) && !wacom.active => {
                    view.rotate_at(*radians, pointer, content);
                    rotated = true;
                }
                _ => {}
            }
        }
        // A turn that ends near upright settles upright.
        if !rotated && view.angle != 0.0 && view.angle.abs() < UPRIGHT_SNAP {
            view.upright(content.center(), content);
        }
        let place = view.place(content, card_w);
        // Delete or Backspace takes out the lasso's strokes.
        if tool == Tool::Lasso
            && !pt.picked.is_empty()
            && !ui.ctx().egui_wants_keyboard_input()
            && [egui::Key::Delete, egui::Key::Backspace]
                .into_iter()
                .any(|k| ui.input_mut(|i| i.consume_key(egui::Modifiers::NONE, k)))
        {
            self.delete_picked(&full.rel, &mut pt);
        }

        // The text column: the page's width less its margins, at the page's
        // own place, so it pans, zooms and turns with the ink.
        let note = self.index.as_ref().and_then(|i| i.notes.get(&full.rel)).cloned();
        if tool == Tool::Text
            && self.editor.as_ref().is_none_or(|e| e.rel != full.rel)
            && let Some(note) = &note
        {
            self.open_editor(note, EditCursor::End);
        }
        // The layers in order: those under the text, the text, those over
        // it; the frame before (onion skin) faintly beneath them all.
        let (cels, text_at, onion, text_visible) = match self.ink.doc(&full.rel) {
            Some(d) => {
                let (cels, text_at) = d.stack(d.frame);
                let onion = (d.onion && d.frame > 0).then(|| d.cel(d.layer, d.frame - 1).map(|c| c.id)).flatten();
                (cels, text_at, onion, d.text_visible)
            }
            None => (Vec::new(), 0, None, true),
        };
        let ctx = ui.ctx().clone();
        if let Some(id) = onion {
            paint_cels(&mut self.tiles, &self.ink, &ctx, &painter, &full.rel, &[(id, 0.22)], place, content, now);
        }
        paint_cels(&mut self.tiles, &self.ink, &ctx, &painter, &full.rel, &cels[..text_at], place, content, now);
        // The page's text, laid out once in the page's units: its lines
        // break in the same places at any zoom and in any window.
        let page = page_text;
        let face = self.ink.prefs.text.font.clone();
        let text_min = place.to_screen(vec2(page.margin, page.top));
        let text_px = page.font * place.px_per_local;
        // The editor can't be drawn turned: a turned page shows its text
        // painted, until a tap on it turns the page upright to type.
        if tool == Tool::Text && view.angle == 0.0 {
            let width = page.column * place.px_per_local;
            ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                ui.set_clip_rect(content);
                self.show_full_editor(ui, text_min, width, page, &face, text_px, now);
            });
        } else if let (Some(note), Some(index)) = (&note, self.index.clone())
            && text_px >= TEXT_MIN_PX
            && text_visible
        {
            let links = cards::buffer_spans(&note.text, &note.rel, &index);
            let body = note.body_start..note.text.len();
            let reference = painter.layout_job(tools::page_job(
                &note.text,
                body.clone(),
                &links,
                REF_PX,
                page.ref_wrap(),
                crate::INK,
                &face,
                &[],
            ));
            // Drawn at (near) its real size for sharp glyphs, with the
            // reference's line breaks made explicit.
            let breaks = tools::soft_breaks(&reference, &note.text, body.start);
            let raster = raster_px(text_px);
            let job = tools::page_job(&note.text, body, &links, raster, f32::INFINITY, crate::INK, &face, &breaks);
            let mut shape = egui::epaint::TextShape::new(text_min, painter.layout_job(job), crate::INK);
            let k = text_px / raster;
            shape.transform(egui::emath::TSTransform::new(text_min.to_vec2() * (1.0 - k), k));
            painter.with_clip_rect(content).add(shape.with_angle(view.angle));
        }

        // Ink over the text (the lasso's strokes lit beneath), then the
        // stroke being drawn, the lasso and the eraser.
        let clip = painter.with_clip_rect(content);
        paint_cels(&mut self.tiles, &self.ink, &ctx, &painter, &full.rel, &cels[text_at..], place, content, now);
        if !pt.picked.is_empty()
            && let Some(layer) = self.ink.get(&full.rel)
        {
            ink::paint_picked(&clip, layer, &pt.picked, place, board::SELECT_BLUE);
            if let Some(b) = layer.bounds(&pt.picked) {
                let b = b.expand(6.0 / place.px_per_local);
                let corners = [b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom(), b.left_top()];
                let pts: Vec<Pos2> = corners.iter().map(|c| place.to_screen(c.to_vec2())).collect();
                tools::dashed(&clip, &pts, egui::Stroke::new(1.2, board::SELECT_BLUE), 6.0);
            }
        }
        if let Some(live) = self.ink.live.as_ref().filter(|l| l.rel == full.rel) {
            let mesh = ink::stroke_mesh(&live.samples, &live.brush, place, ink::Look::FULL);
            clip.add(egui::Shape::mesh(mesh));
        }
        if pt.lasso.len() >= 2 {
            let mut pts: Vec<Pos2> = pt.lasso.iter().map(|l| place.to_screen(*l)).collect();
            pts.push(pts[0]);
            tools::dashed(&clip, &pts, egui::Stroke::new(1.5, crate::INK), 5.0);
        }
        let hover_page = ui.input(|i| i.pointer.hover_pos()).filter(|p| content.contains(*p) && !panel.contains(*p));
        if let Some(pos) = hover_page
            && drag.is_none()
        {
            match tool {
                Tool::Brush | Tool::Lasso if !space_held => ui.ctx().set_cursor_icon(egui::CursorIcon::Crosshair),
                Tool::Eraser if !space_held => {
                    let pressure = crate::tablet::latest().map_or(1.0, |s| s.pressure);
                    let r = eraser.radius_px(if pt.erasing.is_some() { pressure } else { 1.0 });
                    clip.circle_stroke(pos, r, egui::Stroke::new(1.0, Color32::from_black_alpha(140)));
                    clip.circle_stroke(pos, r + 1.0, egui::Stroke::new(1.0, Color32::from_white_alpha(160)));
                    ui.ctx().set_cursor_icon(egui::CursorIcon::None);
                }
                _ => {}
            }
        }

        // The toolbar: the tools' icons, and beneath them the tool's own
        // settings.
        painter.line_segment(
            [egui::pos2(toolbar.min.x, toolbar.max.y), egui::pos2(toolbar.max.x, toolbar.max.y)],
            egui::Stroke::new(1.0, Color32::from_black_alpha(28)),
        );
        let left = ball_at.x + board::BALL_RADIUS * 1.3 + 16.0;
        let icons = Rect::from_min_max(egui::pos2(left, toolbar.min.y + 8.0), egui::pos2(toolbar.max.x - 16.0, toolbar.min.y + 58.0));
        let options = Rect::from_min_max(egui::pos2(left, toolbar.min.y + 62.0), egui::pos2(toolbar.max.x - 16.0, toolbar.max.y - 6.0));
        let prefs_before = self.ink.prefs.clone();
        let mut prefs = self.ink.prefs.clone();
        let mut lasso_action = None;
        let mut format = None;
        let row = egui::Layout::left_to_right(egui::Align::Center);
        ui.scope_builder(egui::UiBuilder::new().max_rect(icons).layout(row), |ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for t in Tool::ALL {
                let (r, resp) = ui.allocate_exact_size(vec2(46.0, 46.0), egui::Sense::click());
                let on = tool == t;
                if on {
                    ui.painter().rect_filled(r, 12.0, board::SELECT_BLUE.gamma_multiply(0.18));
                } else if resp.hovered() {
                    ui.painter().rect_filled(r, 12.0, Color32::from_black_alpha(14));
                }
                let c = if on { board::SELECT_BLUE } else { crate::INK.gamma_multiply(0.8) };
                tools::paint_icon(ui.painter(), r.shrink(9.0), t.icon(), c);
                if resp.on_hover_text(t.name()).clicked() {
                    tool = t;
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let turn = if view.angle == 0.0 { String::new() } else { format!("  {:.0}°", view.angle.to_degrees()) };
                let zoom = egui::RichText::new(format!("{:.0}%{turn}", view.zoom * 100.0)).color(crate::MUTED);
                if ui.add(egui::Label::new(zoom).sense(egui::Sense::click())).on_hover_text("Fit the page").clicked() {
                    view = PageView::default();
                }
                if let Some(e) = &self.ink.error {
                    ui.label(egui::RichText::new(e).color(Color32::from_rgb(0xc0, 0x30, 0x20)));
                }
            });
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(options).layout(row), |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.spacing_mut().button_padding = vec2(10.0, 5.0);
            match tool {
                Tool::Text => format = text_bar(ui, &mut prefs.text),
                Tool::Brush => brush_bar(ui, &mut prefs),
                Tool::Eraser => eraser_bar(ui, &mut prefs.eraser),
                Tool::Lasso => lasso_action = lasso_bar(ui, pt.picked.len(), prefs.pen.color),
                Tool::Hand => {
                    ui.label(egui::RichText::new("Drag to move the page").color(crate::MUTED));
                    if ui.button("Fit page").clicked() {
                        view = PageView::default();
                    }
                }
            }
        });
        self.ink.prefs = prefs;
        if self.ink.prefs != prefs_before {
            pt.prefs_dirty = true;
        }
        if pt.prefs_dirty && !ui.input(|i| i.pointer.any_down()) {
            self.ink.save_prefs();
            pt.prefs_dirty = false;
        }
        // The layers panel and the timeline.
        let view_doc = self.ink.doc(&full.rel).map(DocView::of).unwrap_or_else(|| DocView::of(&ink::Document::default()));
        let layer_actions = layers_panel(ui, panel, &view_doc, &mut pt);
        let bar = Rect::from_min_max(egui::pos2(canvas.min.x, content.max.y), canvas.max);
        let time_actions = timeline(ui, bar, &view_doc, pt.playing.is_some());
        let rel = full.rel.clone();
        for a in layer_actions {
            match a {
                LayerAction::Select(id) => {
                    pt.text_row = false;
                    pt.picked.clear();
                    self.ink.doc_set(&rel, |d| d.layer = id);
                }
                LayerAction::SelectText => pt.text_row = true,
                LayerAction::Toggle(id) => self.ink.doc_set(&rel, |d| {
                    if let Some(l) = d.layers.iter_mut().find(|l| l.id == id) {
                        l.visible = !l.visible;
                    }
                }),
                LayerAction::ToggleText => self.ink.doc_set(&rel, |d| d.text_visible = !d.text_visible),
                LayerAction::Add => {
                    pt.text_row = false;
                    pt.picked.clear();
                    self.ink.doc_edit(&rel, |d| {
                        d.add_layer();
                    });
                }
                LayerAction::Delete => {
                    pt.picked.clear();
                    self.ink.doc_edit(&rel, |d| d.delete_layer(d.layer));
                }
                LayerAction::Up | LayerAction::Down => {
                    let up = a == LayerAction::Up;
                    let text = pt.text_row;
                    self.ink.doc_edit(&rel, |d| if text { d.move_text(up) } else { d.move_layer(d.layer, up) });
                }
                LayerAction::Opacity(o) => self.ink.doc_set(&rel, |d| {
                    if let Some(l) = d.layers.iter_mut().find(|l| l.id == d.layer) {
                        l.opacity = o;
                    }
                }),
                LayerAction::Rename(id, name) => {
                    pt.renaming = None;
                    let name = name.trim().to_owned();
                    if !name.is_empty() {
                        self.ink.doc_edit(&rel, |d| {
                            if let Some(l) = d.layers.iter_mut().find(|l| l.id == id) {
                                l.name = name;
                            }
                        });
                    }
                }
            }
        }
        for a in time_actions {
            match a {
                TimeAction::Play => pt.playing = Some((now, view_doc.frame)),
                TimeAction::Pause => {
                    pt.playing = None;
                    // Keep the frame it stopped on.
                    self.ink.mark(&rel);
                }
                TimeAction::Go(f) => {
                    pt.playing = None;
                    pt.picked.clear();
                    self.ink.doc_set(&rel, |d| d.frame = f);
                }
                TimeAction::Add | TimeAction::Duplicate => {
                    pt.picked.clear();
                    let dup = a == TimeAction::Duplicate;
                    self.ink.doc_edit(&rel, |d| d.add_frame(dup));
                }
                TimeAction::Delete => {
                    pt.picked.clear();
                    self.ink.doc_edit(&rel, |d| d.delete_frame());
                }
                TimeAction::Fps(f) => self.ink.doc_set(&rel, |d| d.fps = f),
                TimeAction::Onion(on) => self.ink.doc_set(&rel, |d| d.onion = on),
            }
        }
        if !ui.input(|i| i.pointer.any_down()) {
            self.ink.flush();
        }
        match lasso_action {
            Some(LassoAction::Delete) => self.delete_picked(&full.rel, &mut pt),
            Some(LassoAction::Recolor) => {
                let (picked, c) = (pt.picked.clone(), self.ink.prefs.pen.color);
                self.ink.checkpoint(&full.rel);
                self.ink.edit(&full.rel, |d| d.recolor(&picked, c));
                self.ink.commit(&full.rel);
            }
            Some(LassoAction::Deselect) => pt.picked.clear(),
            None => {}
        }
        if let Some(f) = format {
            self.format_text(ui, f, now);
        }
        if tool != Tool::Lasso {
            pt.picked.clear();
            pt.lasso.clear();
        }
        if tool != full.tool && full.tool == Tool::Text {
            // Leaving Text saves what was typed.
            self.exit_edit();
        }
        if drag.is_some() || (hover_at.is_some() && (tool == Tool::Hand || (space_held && tool != Tool::Text))) {
            ui.ctx().set_cursor_icon(if drag.is_some() { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
        }
        self.page_tools = pt;
        if let Some(f) = &mut self.full {
            f.tool = tool;
            f.view = view;
            f.drag = drag;
        }

        let hover = ui.input(|i| i.pointer.hover_pos());
        let over = hover.is_some_and(|p| self.ball.contains(ball_at, p));
        self.ball.hover(over, hover.map_or(0.0, |p| (p - ball_at).angle()));
        self.ball.step(now);
        self.ball.paint(&painter, ball_at, Glyph::Back, board::BACK_BALL);
        if over {
            ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
        }
        ui.ctx().request_repaint();
        if back {
            self.leave_full(now);
        }
    }

    /// The note's text across its page from `min`, `width` wide, its type
    /// `text_px` on screen. The editor shows the page's one reference
    /// layout scaled, so typing breaks lines as the drawn page does, and
    /// its frame is the text's whole height: it moves with the page and
    /// never scrolls inside a box of its own.
    #[allow(clippy::too_many_arguments)]
    fn show_full_editor(
        &mut self,
        ui: &mut egui::Ui,
        min: Pos2,
        width: f32,
        page: PageText,
        face: &str,
        text_px: f32,
        now: f64,
    ) {
        let (Some(editor), Some(index)) = (self.editor.as_mut(), self.index.clone()) else {
            return;
        };
        let Some(note) = index.notes.get(&editor.rel) else {
            return;
        };
        if width <= 0.0 || text_px < TEXT_MIN_PX {
            return;
        }
        let k = text_px / REF_PX;
        let scale = text_px / cards::BODY_PT;
        let rough = Rect::from_min_size(min, vec2(width, text_px * 2.0));
        let (strip, write) = edit::show_conflict_strip(ui, editor, rough, scale, now);
        if let Some(write) = write {
            self.outbox.push(Sent::new(write));
        }
        let rel = note.rel.clone();
        let wrap = page.ref_wrap();
        let mut layouter = |ui: &egui::Ui, buffer: &dyn egui::TextBuffer, _wrap: f32| {
            let text = buffer.as_str();
            let links = cards::buffer_spans(text, &rel, &index);
            let job = tools::page_job(text, 0..text.len(), &links, REF_PX, wrap, crate::INK, face, &[]);
            let galley = ui.fonts_mut(|f| f.layout_job(job));
            let mut shape = egui::epaint::TextShape::new(Pos2::ZERO, galley, crate::INK);
            shape.transform(egui::emath::TSTransform::from_scaling(k));
            shape.galley
        };
        // The whole text's height (and a line to type into below it).
        let height = layouter(ui, &editor.text.as_str(), f32::INFINITY).rect.height() + 1.5 * text_px;
        let area = Rect::from_min_size(egui::pos2(min.x, min.y + strip), vec2(width, height));
        edit::show_editor(ui, editor, area, text_px, &mut layouter, now);
    }

    /// A formatting button: applied to the editor's selection (or the
    /// caret), which stays selected and focused after.
    fn format_text(&mut self, ui: &egui::Ui, f: Format, now: f64) {
        let Some(editor) = self.editor.as_mut() else {
            return;
        };
        let id = edit::editor_id(&editor.rel);
        let state = egui::TextEdit::load_state(ui.ctx(), id);
        let caret = editor.text[..editor.caret.min(editor.text.len())].chars().count();
        let (a, b) = state
            .as_ref()
            .and_then(|s| s.cursor.char_range())
            .map_or((caret, caret), |r| {
                let (p, q) = (r.primary.index.0, r.secondary.index.0);
                (p.min(q), p.max(q))
            });
        let (text, a, b) = match f {
            Format::Wrap(m) => tools::toggle_wrap(&editor.text, a, b, m),
            Format::Lines(kind) => tools::toggle_lines(&editor.text, a, b, kind),
        };
        editor.text = text;
        editor.edited(now);
        let mut state = state.unwrap_or_default();
        state.cursor.set_char_range(Some(egui::text::CCursorRange::two(
            egui::text::CCursor::new(a),
            egui::text::CCursor::new(b),
        )));
        state.store(ui.ctx(), id);
        ui.memory_mut(|m| m.request_focus(id));
    }

    /// Takes the lasso's strokes out (one undo step).
    fn delete_picked(&mut self, rel: &str, pt: &mut PageTools) {
        let picked = std::mem::take(&mut pt.picked);
        self.ink.checkpoint(rel);
        self.ink.edit(rel, |d| d.remove(&picked));
        self.ink.commit(rel);
    }

    /// The delete ball's confirmation: Yes moves the note to the trash.
    pub(super) fn show_confirm_delete(&mut self, ui: &egui::Ui) {
        let Some(rels) = self.confirm_delete.clone() else {
            return;
        };
        let title = match &rels[..] {
            [one] => self.index.as_ref().and_then(|i| i.notes.get(one)).map_or_else(|| one.clone(), |n| n.title.clone()),
            many => format!("{} notes", many.len()),
        };
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::new("confirm-delete")).show(ui.ctx(), |ui| {
            ui.set_width(300.0);
            ui.vertical_centered(|ui| {
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Delete?").size(26.0).strong());
                ui.label(egui::RichText::new(title).size(15.0).color(crate::MUTED));
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    let w = 130.0;
                    let yes = egui::Button::new(egui::RichText::new("Yes").size(18.0).color(Color32::WHITE))
                        .fill(board::DELETE_BALL)
                        .min_size(vec2(w, 40.0));
                    if ui.add(yes).clicked() {
                        answer = Some(true);
                    }
                    let no = egui::Button::new(egui::RichText::new("No").size(18.0)).min_size(vec2(w, 40.0));
                    if ui.add(no).clicked() {
                        answer = Some(false);
                    }
                });
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(false);
        }
        match answer {
            Some(true) => {
                self.confirm_delete = None;
                self.delete_notes(&rels);
            }
            Some(false) => self.confirm_delete = None,
            None => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row_texts(g: &egui::Galley) -> Vec<String> {
        g.rows.iter().map(|r| r.glyphs.iter().map(|gl| gl.chr).collect::<String>().trim_end().to_owned()).collect()
    }

    #[test]
    fn a_pages_lines_break_the_same_at_every_zoom_in_every_face() {
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        let fill = "The quick brown fox jumps over the lazy dog while a wobbly thread of ink curls past the margin. ";
        let text = format!(
            "---\nkind: note\n---\n# A heading\n{}somewhere a [[Sketch]] waits, **{}bold to the end**.\n\n*Second* paragraph: {}the end.",
            fill.repeat(3),
            fill.repeat(2),
            fill.repeat(4)
        );
        let text = text.as_str();
        let start = text.find("# A").unwrap();
        let link = text.find("[[").unwrap()..text.find("]]").unwrap() + 2;
        let links = vec![(link, cards::LinkTint::Resolved)];
        let page = PageText::of(320.0, 18.2);
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter();
            for (face, _) in tools::FACES {
                let reference = painter.layout_job(tools::page_job(
                    text,
                    start..text.len(),
                    &links,
                    REF_PX,
                    page.ref_wrap(),
                    crate::INK,
                    face,
                    &[],
                ));
                let want = row_texts(&reference);
                assert!(want.len() >= 8, "{face}: {want:?}");
                let breaks = tools::soft_breaks(&reference, text, start);
                assert!(!breaks.is_empty());
                for ppl in [0.2, 0.77, 1.0, 1.9, 4.2, 13.0, 60.0] {
                    let raster = raster_px(page.font * ppl);
                    let g = painter.layout_job(tools::page_job(
                        text,
                        start..text.len(),
                        &links,
                        raster,
                        f32::INFINITY,
                        crate::INK,
                        face,
                        &breaks,
                    ));
                    assert_eq!(row_texts(&g), want, "{face} at {ppl} px per unit ({raster} px type)");
                }
            }
        });
        output.textures_delta.clear();
    }

    #[test]
    fn a_pages_type_is_a_share_of_its_width() {
        let a = PageText::of(320.0, 18.2);
        let b = PageText::of(640.0, 18.2);
        assert!((b.font / a.font - 2.0).abs() < 1e-5);
        assert!((b.column / a.column - 2.0).abs() < 1e-5);
        assert!((a.ref_wrap() - b.ref_wrap()).abs() < 1e-3, "same breaks at any page size");
        assert!((PageText::of(320.0, 36.4).font / a.font - 2.0).abs() < 1e-5, "the size setting scales the type");
        assert!((a.font - TYPE_SCALE * cards::BODY_PT * 320.0 / REF_PAGE_PX).abs() < 1e-4);
        assert_eq!(raster_px(1000.0), RASTER_MAX_PX);
    }
    use tapestry_vault::layout::fnv1a64;

    #[test]
    fn a_delete_moves_the_note_to_the_trash_guarded_by_its_hash() {
        let text = "---\nx: 1\n---\nhello\n";
        let note = NoteMeta {
            rel: "A.md".into(),
            folder: String::new(),
            title: "A".into(),
            frontmatter: tapestry_vault::index::FmStatus::Parsed,
            layout: Default::default(),
            rect: None,
            placed: tapestry_vault::layout::Rect { x: 0.0, y: 0.0, w: 1.0, h: 1.0 },
            computed: false,
            created: None,
            mtime_ms: None,
            birth_ms: None,
            hash: fnv1a64(text.as_bytes()),
            blocks: Vec::new(),
            text: text.into(),
            body_start: 12,
        };
        assert!(has_text(&note));
        let request = delete_request(&note);
        assert_eq!(request.kind, WriteKind::Edit(Op::DeleteNote));
        let [VaultCmd::Restore { files }] = &request.cmds[..] else { panic!() };
        assert_eq!(files[0].expect, Some(fnv1a64(text.as_bytes())));
        assert_eq!(files[0].text, None);
    }

    #[test]
    fn a_page_zooms_about_the_pinch_and_pans_without_limit() {
        let content = Rect::from_min_size(egui::pos2(0.0, 64.0), vec2(1280.0, 736.0));
        let mut v = PageView::default();
        let at = egui::pos2(500.0, 300.0);
        let before = v.place(content, 320.0).to_local(at);
        // Pinching in steps keeps going from wherever it got to.
        for _ in 0..5 {
            v.zoom_at(1.3, at, content);
        }
        assert!((v.zoom - 1.3f32.powi(5)).abs() < 1e-3);
        let after = v.place(content, 320.0).to_local(at);
        assert!((after - before).length() < 1e-3, "the point under the fingers stays put");
        // Pan far off the page: the plane goes on.
        v.pan(vec2(-1.0e6, 2.0e5));
        let far = v.place(content, 320.0).to_local(egui::pos2(0.0, 64.0));
        assert!(far.x > 1000.0 && far.y < -100.0, "{far:?}");
        v.zoom_at(1e-9, at, content);
        assert_eq!(v.zoom, PAGE_MIN_ZOOM);
    }

    #[test]
    fn a_page_turns_about_the_fingers_and_ink_lands_where_drawn() {
        let content = Rect::from_min_size(egui::pos2(0.0, 64.0), vec2(1280.0, 736.0));
        let mut v = PageView::default();
        let at = egui::pos2(640.0, 400.0);
        let under = v.place(content, 320.0).to_local(at);
        v.rotate_at(0.5, at, content);
        v.zoom_at(1.7, at, content);
        assert!((v.place(content, 320.0).to_local(at) - under).length() < 1e-3, "the point between the fingers stays put");
        // A point drawn on screen now maps back to the same screen point.
        let p = egui::pos2(300.0, 250.0);
        let place = v.place(content, 320.0);
        assert!((place.to_screen(place.to_local(p)) - p).length() < 1e-3);
        // Upright again, about the same point, and Fit clears it.
        v.upright(at, content);
        assert_eq!(v.angle, 0.0);
        assert!((v.place(content, 320.0).to_local(at) - under).length() < 1e-3);
    }

    #[test]
    fn a_page_maps_its_card_width_across_the_window() {
        let content = Rect::from_min_size(egui::pos2(0.0, 64.0), vec2(1280.0, 736.0));
        let place = page_place(content, 320.0);
        assert_eq!(place.px_per_local, 4.0);
        assert_eq!(place.to_screen(vec2(10.0, 10.0)), egui::pos2(40.0, 104.0));
    }
}
