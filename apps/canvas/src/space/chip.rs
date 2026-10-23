//! The research status chip and its popover (UI-SPEC Status chip and
//! Research popover; RSRCH-05).
//!
//! The chip sits at the canvas's top-right in its own foreground layer, like
//! the breadcrumb, so canvas gestures never see its clicks. It shows the last
//! status and counters the research worker sent, in arrival order. It never
//! animates and asks for no repaint of its own: it changes only when a
//! `Status` or `Counters` message arrives (the worker's wake repaints).
//! Offline, provider-limit and cap states show here and in the popover only,
//! never as a notice or a modal.

use eframe::egui;
use egui::{Align2, Color32, FontId, Rect, RichText, Sense, Stroke, StrokeKind, pos2, vec2};
use tapestry_research::ResearchStatus;

use super::sources::provider_name;

/// What the chip and the popover show: the worker's last status (`None`
/// until its first, so the chip stays hidden) and counters, and whether
/// Tavily is among the providers (the disclosure).
#[derive(Clone, Debug, PartialEq)]
pub struct ResearchUi {
    pub status: Option<ResearchStatus>,
    pub today: u32,
    pub cap: u32,
    pub tavily: bool,
}

impl Default for ResearchUi {
    fn default() -> Self {
        ResearchUi {
            status: None,
            today: 0,
            cap: tapestry_research::state::DEFAULT_CAP,
            tavily: false,
        }
    }
}

/// What the user asked of research from the chip's popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResearchIntent {
    Pause(bool),
    SetCap(u32),
    /// Fly to the newest suggested source card (handled inside the Space).
    ShowLatest,
}

/// The chip's dot: a hollow ring, a filled dot, or two pause bars.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Dot {
    Ring,
    Filled(Color32),
    Bars,
}

/// The Found label shows this long after a batch that created cards.
pub const FOUND_SECONDS: f64 = 8.0;

/// Screen-space chip geometry (UI-SPEC Spacing).
pub const CHIP_H: f32 = 28.0;
pub const CHIP_PAD: f32 = 8.0;
pub const CHIP_RADIUS: f32 = 14.0;
pub const CHIP_INSET: f32 = 16.0;
pub const DOT_R: f32 = 4.0;
pub const CHIP_GAP: f32 = 8.0;
pub const LABEL_PT: f32 = 14.0;
pub const COUNTER_PT: f32 = 12.0;
/// The pause bars: each 2 × 8, 2 apart.
const BAR_W: f32 = 2.0;
const BAR_H: f32 = 8.0;
const BAR_GAP: f32 = 2.0;
/// The breadcrumb keeps at least this far left of the chip.
pub const CRUMB_CLEARANCE: f32 = 16.0;

/// The popover: 280 wide, 16 inner margin, 8 below the chip, rows 8 apart.
pub const POPOVER_W: f32 = 280.0;
pub const POPOVER_MARGIN: f32 = 16.0;
pub const POPOVER_GAP: f32 = 8.0;
pub const ROW_GAP: f32 = 8.0;
pub const CAP_FIELD_W: f32 = 56.0;
pub const CAP_MIN: u32 = 1;
pub const CAP_MAX: u32 = 100;

pub const COPY_CHIP_TOOLTIP: &str = "Research settings";
pub const COPY_PAUSE: &str = "Pause research";
pub const COPY_CAP_LABEL: &str = "Searches per day";
pub const COPY_SHOW: &str = "Show";

/// The chip label of a status (UI-SPEC state table).
pub fn status_label(status: &ResearchStatus) -> String {
    match status {
        ResearchStatus::Idle => "Research idle".into(),
        ResearchStatus::Searching => "Searching…".into(),
        ResearchStatus::Paused => "Paused".into(),
        ResearchStatus::Offline => "Offline".into(),
        ResearchStatus::ProviderExhausted(p) => format!("{} limit reached", provider_name(p)),
        ResearchStatus::OutOfSearches => "Out of searches".into(),
    }
}

/// The chip's dot, label and label colour for `status`, with the Found
/// label over Idle while `now − found_at < FOUND_SECONDS` after a batch
/// that created at least one card (`found`).
pub fn chip_face(status: &ResearchStatus, found: Option<(usize, f64)>, now: f64) -> (Dot, String, Color32) {
    if *status == ResearchStatus::Idle
        && let Some((n, at)) = found
        && n > 0
        && now - at < FOUND_SECONDS
    {
        let label = if n == 1 {
            "Found 1 source".to_owned()
        } else {
            format!("Found {n} sources")
        };
        return (Dot::Ring, label, crate::MUTED);
    }
    let (dot, color) = match status {
        ResearchStatus::Idle => (Dot::Ring, crate::MUTED),
        ResearchStatus::Searching => (Dot::Filled(crate::INK), crate::MUTED),
        ResearchStatus::Paused => (Dot::Bars, crate::MUTED),
        // The three attention states: an INK label, a filled MUTED dot.
        ResearchStatus::Offline | ResearchStatus::ProviderExhausted(_) | ResearchStatus::OutOfSearches => {
            (Dot::Filled(crate::MUTED), crate::INK)
        }
    };
    (dot, status_label(status), color)
}

/// The chip counter: `{today}/{cap}`.
pub fn counter(today: u32, cap: u32) -> String {
    format!("{today}/{cap}")
}

/// The chip's width for `label` and `counter`: padding, dot, gaps, texts.
pub fn chip_width(painter: &egui::Painter, label: &str, counter: &str) -> f32 {
    let width = |text: &str, pt: f32| {
        painter
            .layout_no_wrap(text.to_owned(), FontId::proportional(pt), crate::INK)
            .size()
            .x
    };
    // Whole points, so the pill's right edge sits exactly 16 in.
    (CHIP_PAD + 2.0 * DOT_R + CHIP_GAP + width(label, LABEL_PT) + CHIP_GAP + width(counter, COUNTER_PT) + CHIP_PAD).ceil()
}

/// The chip's rect for `width`: 28 tall, 16 in from the canvas's top and right.
pub fn chip_rect(canvas: Rect, width: f32) -> Rect {
    Rect::from_min_size(
        pos2(canvas.right() - CHIP_INSET - width, canvas.top() + CHIP_INSET),
        vec2(width, CHIP_H),
    )
}

/// Paints `dot` centred at `center`.
fn paint_dot(painter: &egui::Painter, center: egui::Pos2, dot: Dot) {
    match dot {
        Dot::Ring => {
            painter.circle_stroke(center, DOT_R - 0.6, Stroke::new(1.2, crate::MUTED));
        }
        Dot::Filled(color) => {
            painter.circle_filled(center, DOT_R, color);
        }
        Dot::Bars => {
            let left = center.x - (2.0 * BAR_W + BAR_GAP) / 2.0;
            for i in 0..2 {
                let x = left + i as f32 * (BAR_W + BAR_GAP);
                let bar = Rect::from_min_size(pos2(x, center.y - BAR_H / 2.0), vec2(BAR_W, BAR_H));
                painter.rect_filled(bar, 0.0, crate::MUTED);
            }
        }
    }
}

/// The chip over `canvas`: SHEET pill, the dot, the label (14) and the
/// counter (12 FAINT); outline 1.0 RULE_LINE, 1.2 MUTED on hover, 1.6 INK
/// while the popover is `open`; tooltip Research settings. Its rect, and
/// whether it was clicked this frame.
pub fn show_chip(
    ui: &egui::Ui,
    canvas: Rect,
    face: &(Dot, String, Color32),
    counter: &str,
    open: bool,
) -> (Rect, bool) {
    let (dot, label, color) = face;
    let width = chip_width(ui.painter(), label, counter);
    let rect = chip_rect(canvas, width);
    let inner = egui::Area::new(egui::Id::new("space-research-chip"))
        .order(egui::Order::Foreground)
        .movable(false)
        // No fade: the chip and popover never animate.
        .fade_in(false)
        .fixed_pos(rect.min)
        .constrain(false)
        .show(ui.ctx(), |ui| {
            let (r, response) = ui.allocate_exact_size(rect.size(), Sense::click());
            let stroke = if open {
                Stroke::new(1.6, crate::INK)
            } else if response.hovered() {
                Stroke::new(1.2, crate::MUTED)
            } else {
                Stroke::new(1.0, crate::RULE_LINE)
            };
            let painter = ui.painter();
            painter.rect(r, CHIP_RADIUS, crate::SHEET, stroke, StrokeKind::Inside);
            let dot_center = pos2(r.left() + CHIP_PAD + DOT_R, r.center().y);
            paint_dot(painter, dot_center, *dot);
            let label_at = pos2(dot_center.x + DOT_R + CHIP_GAP, r.center().y);
            let label_rect = painter.text(
                label_at,
                Align2::LEFT_CENTER,
                label,
                FontId::proportional(LABEL_PT),
                *color,
            );
            painter.text(
                pos2(label_rect.right() + CHIP_GAP, r.center().y),
                Align2::LEFT_CENTER,
                counter,
                FontId::proportional(COUNTER_PT),
                crate::FAINT,
            );
            response.on_hover_text(COPY_CHIP_TOOLTIP).clicked()
        });
    (rect, inner.inner)
}

/// The popover's status sentence (UI-SPEC Copywriting).
pub fn status_sentence(status: &ResearchStatus) -> String {
    match status {
        ResearchStatus::Idle => {
            "Research is on. When the topic of the note you’re writing changes, new sources appear next to it."
                .into()
        }
        ResearchStatus::Searching => "Searching free sources…".into(),
        ResearchStatus::Paused => "Research is paused. Nothing is searched until you resume.".into(),
        ResearchStatus::Offline => {
            "Can’t reach any source right now. Research tries again after your next pause in writing.".into()
        }
        ResearchStatus::ProviderExhausted(p) => format!(
            "{} has reached its free limit, so research is using the remaining sources. It switches back when the limit resets.",
            provider_name(p)
        ),
        ResearchStatus::OutOfSearches => {
            "You’ve used today’s searches. Raise the limit below, or research resumes at midnight.".into()
        }
    }
}

pub fn usage_line(today: u32, cap: u32) -> String {
    format!("{today} of {cap} searches used today. Resets at midnight.")
}

/// The waiting-suggestions line; none when no suggested card exists.
pub fn waiting_line(n: usize) -> Option<String> {
    match n {
        0 => None,
        1 => Some("1 suggested source waiting".into()),
        n => Some(format!("{n} suggested sources waiting")),
    }
}

/// What leaves the machine: every service that can receive keywords, Tavily
/// whenever its key is set (the same flag the provider list follows).
pub fn disclosure(tavily: bool) -> String {
    let services = if tavily {
        "OpenAlex, arXiv, Wikipedia, Tavily and DuckDuckGo"
    } else {
        "OpenAlex, arXiv, Wikipedia and DuckDuckGo"
    };
    format!("Keywords from what you write are sent to free services: {services}. Nothing is ever paid for.")
}

/// What the popover shows this frame.
#[derive(Clone, Debug, PartialEq)]
pub struct PopoverModel<'a> {
    pub status: &'a ResearchStatus,
    pub today: u32,
    /// The cap shown: a cap just sent, until the worker confirms it.
    pub cap: u32,
    /// The pause shown: a pause just sent, until the worker confirms it.
    pub paused: bool,
    /// Suggested source cards in the vault.
    pub waiting: usize,
    pub tavily: bool,
}

/// What one popover frame gave.
#[derive(Clone, Debug, PartialEq)]
pub struct PopoverOut {
    pub rect: Rect,
    pub intents: Vec<ResearchIntent>,
    /// The daily-cap field: a press there takes the keyboard.
    pub field: Rect,
}

/// The research popover below `chip`, right-aligned with it. `draft` holds
/// the cap being dragged or typed; SetCap goes once, when the drag stops or
/// the field loses focus (Enter) with a value other than the shown cap.
/// Nothing here requests focus.
pub fn show_popover(ctx: &egui::Context, chip: Rect, model: &PopoverModel, draft: &mut Option<u32>) -> PopoverOut {
    let mut intents = Vec::new();
    let mut field = Rect::NOTHING;
    let frame = egui::Frame::popup(&ctx.global_style())
        .fill(crate::SHEET)
        .inner_margin(POPOVER_MARGIN);
    let margin = frame.total_margin();
    let inner_w = POPOVER_W - margin.left - margin.right;
    let at = pos2(chip.right() - POPOVER_W, chip.bottom() + POPOVER_GAP);
    let area = egui::Area::new(egui::Id::new("space-research-popover"))
        .order(egui::Order::Foreground)
        .movable(false)
        // No fade: the chip and popover never animate.
        .fade_in(false)
        .fixed_pos(at)
        .constrain(false)
        .show(ctx, |ui| {
            frame.show(ui, |ui| {
                ui.set_width(inner_w);
                ui.spacing_mut().item_spacing.y = ROW_GAP;
                let text = |s: String, pt: f32, color: Color32| {
                    egui::Label::new(RichText::new(s).size(pt).color(color)).wrap()
                };
                ui.add(text(status_sentence(model.status), LABEL_PT, crate::INK));
                ui.add(text(usage_line(model.today, model.cap), COUNTER_PT, crate::FAINT));
                let mut paused = model.paused;
                let pause = ui.checkbox(&mut paused, RichText::new(COPY_PAUSE).size(LABEL_PT).color(crate::INK));
                if pause.changed() && paused != model.paused {
                    intents.push(ResearchIntent::Pause(paused));
                }
                ui.horizontal(|ui| {
                    ui.label(RichText::new(COPY_CAP_LABEL).size(LABEL_PT).color(crate::MUTED));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let mut value = draft.unwrap_or(model.cap);
                        let height = ui.spacing().interact_size.y;
                        let response = ui.add_sized(
                            [CAP_FIELD_W, height],
                            egui::DragValue::new(&mut value).range(1..=100).speed(0.25),
                        );
                        field = response.rect;
                        if response.changed() {
                            *draft = Some(value.clamp(CAP_MIN, CAP_MAX));
                        }
                        if response.drag_stopped() || response.lost_focus() {
                            let escaped = ui.input(|i| i.key_pressed(egui::Key::Escape));
                            if let Some(cap) = draft.take()
                                && !escaped
                                && cap != model.cap
                            {
                                intents.push(ResearchIntent::SetCap(cap.clamp(CAP_MIN, CAP_MAX)));
                            }
                        }
                    });
                });
                if let Some(line) = waiting_line(model.waiting) {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = CHIP_GAP;
                        ui.label(RichText::new(line).size(COUNTER_PT).color(crate::FAINT));
                        let show = egui::Button::new(RichText::new(COPY_SHOW).size(COUNTER_PT).color(crate::INK))
                            .frame(false);
                        if ui.add(show).clicked() {
                            intents.push(ResearchIntent::ShowLatest);
                        }
                    });
                }
                let (rule, _) = ui.allocate_exact_size(vec2(inner_w, 1.0), Sense::hover());
                ui.painter()
                    .hline(rule.x_range(), rule.center().y, Stroke::new(1.0, crate::RULE_LINE));
                ui.add(text(disclosure(model.tavily), COUNTER_PT, crate::FAINT));
            });
        });
    PopoverOut {
        rect: area.response.rect,
        intents,
        field,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_maps_to_dot_and_label() {
        use ResearchStatus::*;
        let face = |s: &ResearchStatus| chip_face(s, None, 0.0);
        assert_eq!(face(&Idle), (Dot::Ring, "Research idle".into(), crate::MUTED));
        assert_eq!(face(&Searching), (Dot::Filled(crate::INK), "Searching…".into(), crate::MUTED));
        assert_eq!(face(&Paused), (Dot::Bars, "Paused".into(), crate::MUTED));
        assert_eq!(face(&Offline), (Dot::Filled(crate::MUTED), "Offline".into(), crate::INK));
        assert_eq!(
            face(&ProviderExhausted("wikipedia")),
            (Dot::Filled(crate::MUTED), "Wikipedia limit reached".into(), crate::INK)
        );
        assert_eq!(
            face(&ProviderExhausted("openalex")).1,
            "OpenAlex limit reached",
            "the provider's shown name"
        );
        assert_eq!(face(&OutOfSearches), (Dot::Filled(crate::MUTED), "Out of searches".into(), crate::INK));

        // Found: over Idle only, for exactly FOUND_SECONDS.
        let t = 100.0;
        let found = Some((3, t));
        assert_eq!(chip_face(&Idle, found, t), (Dot::Ring, "Found 3 sources".into(), crate::MUTED));
        assert_eq!(chip_face(&Idle, found, t + 7.99).1, "Found 3 sources");
        assert_eq!(chip_face(&Idle, found, t + FOUND_SECONDS).1, "Research idle");
        assert_eq!(chip_face(&Idle, found, t + 30.0).1, "Research idle");
        assert_eq!(chip_face(&Searching, found, t + 1.0).1, "Searching…", "a non-Idle status at once");
        assert_eq!(chip_face(&OutOfSearches, found, t + 1.0).1, "Out of searches");
        assert_eq!(chip_face(&Idle, Some((1, t)), t + 1.0).1, "Found 1 source");
        assert_eq!(chip_face(&Idle, Some((0, t)), t + 1.0).1, "Research idle", "nothing created, nothing changes");
        assert_eq!(counter(0, 30), "0/30");
        assert_eq!(counter(12, 30), "12/30");
        assert_eq!(FOUND_SECONDS, 8.0);
    }

    #[test]
    fn longest_label_fits_in_about_230_px() {
        let ctx = egui::Context::default();
        crate::install_fonts(&ctx);
        let mut width = 0.0;
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            let face = chip_face(&ResearchStatus::ProviderExhausted("wikipedia"), None, 0.0);
            width = chip_width(ui.painter(), &face.1, &counter(100, 100));
        });
        output.textures_delta.clear();
        assert!(width > 100.0 && width <= 235.0, "{width}");
        let canvas = Rect::from_min_size(pos2(0.0, 40.0), vec2(800.0, 600.0));
        let r = chip_rect(canvas, width);
        assert_eq!(r.right(), 784.0);
        assert_eq!(r.top(), 56.0);
        assert_eq!(r.height(), 28.0);
    }

    #[test]
    fn popover_copy_follows_the_state() {
        use ResearchStatus::*;
        assert_eq!(
            status_sentence(&Idle),
            "Research is on. When the topic of the note you’re writing changes, new sources appear next to it."
        );
        assert_eq!(status_sentence(&Searching), "Searching free sources…");
        assert_eq!(status_sentence(&Paused), "Research is paused. Nothing is searched until you resume.");
        assert_eq!(
            status_sentence(&Offline),
            "Can’t reach any source right now. Research tries again after your next pause in writing."
        );
        assert_eq!(
            status_sentence(&ProviderExhausted("wikipedia")),
            "Wikipedia has reached its free limit, so research is using the remaining sources. It switches back when the limit resets."
        );
        assert_eq!(
            status_sentence(&OutOfSearches),
            "You’ve used today’s searches. Raise the limit below, or research resumes at midnight."
        );
        assert_eq!(usage_line(0, 30), "0 of 30 searches used today. Resets at midnight.");
        assert_eq!(usage_line(12, 50), "12 of 50 searches used today. Resets at midnight.");
        assert_eq!(waiting_line(0), None);
        assert_eq!(waiting_line(1).as_deref(), Some("1 suggested source waiting"));
        assert_eq!(waiting_line(3).as_deref(), Some("3 suggested sources waiting"));
        assert_eq!(
            disclosure(false),
            "Keywords from what you write are sent to free services: OpenAlex, arXiv, Wikipedia and DuckDuckGo. Nothing is ever paid for."
        );
        assert_eq!(
            disclosure(true),
            "Keywords from what you write are sent to free services: OpenAlex, arXiv, Wikipedia, Tavily and DuckDuckGo. Nothing is ever paid for."
        );
        // Every service the providers can ask is named (T-04-26).
        let names = |get: &dyn Fn(&str) -> Option<String>| -> Vec<&'static str> {
            crate::research_host::providers_from_env(get).iter().map(|p| p.name()).collect()
        };
        for (tavily, get) in [
            (false, (&|_: &str| None) as &dyn Fn(&str) -> Option<String>),
            (true, &|k: &str| (k == "TAVILY_API_KEY").then(|| "tv".to_owned())),
        ] {
            let text = disclosure(tavily);
            for name in names(get) {
                assert!(text.contains(provider_name(name)), "{name} missing from {text:?}");
            }
        }
    }
}
