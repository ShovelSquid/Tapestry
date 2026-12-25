//! The board's look: a quiet green-blue ground with the light of a window
//! pane falling across it, soft shadows under the cards, the delete dot, and
//! the ball in the top left (+ on the board, back in a note) whose surface
//! ripples like a liquid.

use eframe::egui;
use egui::epaint::Shadow;
use egui::{Color32, Mesh, Pos2, Rect, Stroke, Vec2, pos2, vec2};

/// The ground: a low-energy green with a little blue in it.
pub const GROUND: Color32 = Color32::from_rgb(0xb4, 0xc8, 0xbe);
/// The + ball: bright blue.
pub const NEW_BALL: Color32 = Color32::from_rgb(0x1f, 0x8b, 0xff);
/// The back ball: a darker step of the ground's green.
pub const BACK_BALL: Color32 = Color32::from_rgb(0x4f, 0x7d, 0x66);
/// A selected note's outer line (the spec's selection blue).
pub const SELECT_BLUE: Color32 = Color32::from_rgb(0x48, 0x9a, 0xfe);
/// The delete ball: big and red.
pub const DELETE_BALL: Color32 = Color32::from_rgb(0xe8, 0x3a, 0x2a);
pub const BALL_GLYPH: Color32 = Color32::from_rgb(0xf8, 0xfa, 0xf8);
/// How long a note takes to zoom between its card and the whole window.
pub const ZOOM_SECONDS: f64 = 0.2;
/// The black line around the whole window.
pub const FRAME: Stroke = Stroke { width: 3.0, color: Color32::from_rgb(0x10, 0x12, 0x12) };

/// The ball's resting radius and its centre's offset from the canvas corner.
pub const BALL_RADIUS: f32 = 34.0;
pub const BALL_INSET: f32 = 62.0;

pub fn ball_center(canvas: Rect) -> Pos2 {
    canvas.min + vec2(BALL_INSET, BALL_INSET)
}

/// The delete ball, mirrored into the top right.
pub fn right_ball_center(canvas: Rect) -> Pos2 {
    pos2(canvas.max.x - BALL_INSET, canvas.min.y + BALL_INSET)
}

/// A quick cubic ease that overshoots a little and settles (ease-out-back).
pub fn ease_bounce(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    let c1 = 1.3;
    let c3 = c1 + 1.0;
    let u = t - 1.0;
    1.0 + c3 * u * u * u + c1 * u * u
}

/// A note zooming between its card and the whole window.
#[derive(Clone, Debug)]
pub struct Zoom {
    pub rel: String,
    pub from: Rect,
    pub to: Rect,
    pub start: f64,
    /// Opening (to the window) or closing (back to the card).
    pub opening: bool,
}

impl Zoom {
    pub fn progress(&self, now: f64) -> f32 {
        ((now - self.start) / ZOOM_SECONDS).clamp(0.0, 1.0) as f32
    }

    pub fn done(&self, now: f64) -> bool {
        now - self.start >= ZOOM_SECONDS
    }

    /// The page's rect at `now`.
    pub fn rect(&self, now: f64) -> Rect {
        let k = ease_bounce(self.progress(now));
        Rect::from_min_max(self.from.min.lerp(self.to.min, k), self.from.max.lerp(self.to.max, k))
    }
}

/// A card's shadow, cast down and right from the pane's light.
pub fn card_shadow(alpha: f32) -> Shadow {
    Shadow {
        offset: [6, 9],
        blur: 22,
        spread: 0,
        color: Color32::from_black_alpha((70.0 * alpha.clamp(0.0, 1.0)) as u8),
    }
}

/// The ground, and the window's light lying across it: four panes of light
/// split by the shadow of the frame's cross, skewed as if the sun came in
/// from the top left. Everything scales with the canvas.
pub fn paint_ground(painter: &egui::Painter, canvas: Rect) {
    painter.rect_filled(canvas, 0.0, GROUND);
    let (w, h) = (canvas.width(), canvas.height());
    let o = canvas.min;
    // The window's light: a skewed rectangle, then its cross.
    let skew = 0.32 * h;
    let at = |x: f32, y: f32| pos2(o.x + x * w + y * skew, o.y + y * h);
    let (x0, x1) = (0.14, 0.72);
    let (y0, y1) = (0.04, 0.96);
    let (mx, my) = (0.43, 0.47);
    let gap = 0.018;
    let feather = 0.05 * w.min(h);
    let light = Color32::from_white_alpha(30);
    let panes = [
        (x0, mx - gap, y0, my - gap),
        (mx + gap, x1, y0, my - gap),
        (x0, mx - gap, my + gap, y1),
        (mx + gap, x1, my + gap, y1),
    ];
    for (ax, bx, ay, by) in panes {
        let quad = [at(ax, ay), at(bx, ay), at(bx, by), at(ax, by)];
        painter.add(soft_quad(quad, light, feather));
    }
    // Shade toward the edges, so the light reads as falling in the middle.
    vignette(painter, canvas);
}

/// Darkens the canvas toward its edges.
fn vignette(painter: &egui::Painter, canvas: Rect) {
    let band = 0.18 * canvas.width().min(canvas.height());
    let inner = canvas.shrink(band);
    if inner.width() <= 0.0 || inner.height() <= 0.0 {
        return;
    }
    let dark = Color32::from_black_alpha(34);
    let clear = Color32::TRANSPARENT;
    let mut mesh = Mesh::default();
    let outer = [canvas.left_top(), canvas.right_top(), canvas.right_bottom(), canvas.left_bottom()];
    let inn = [inner.left_top(), inner.right_top(), inner.right_bottom(), inner.left_bottom()];
    for i in 0..4 {
        mesh.colored_vertex(outer[i], dark);
        mesh.colored_vertex(inn[i], clear);
    }
    for i in 0..4u32 {
        let j = (i + 1) % 4;
        mesh.add_triangle(2 * i, 2 * j, 2 * i + 1);
        mesh.add_triangle(2 * i + 1, 2 * j, 2 * j + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

/// A quad filled with `color` whose edges fade out over `feather` px.
pub fn soft_quad(q: [Pos2; 4], color: Color32, feather: f32) -> egui::Shape {
    let c = pos2((q[0].x + q[1].x + q[2].x + q[3].x) / 4.0, (q[0].y + q[1].y + q[2].y + q[3].y) / 4.0);
    let mut mesh = Mesh::default();
    for p in q {
        let toward = c - p;
        let len = toward.length().max(1e-3);
        let inner = p + toward / len * feather.min(len * 0.9);
        mesh.colored_vertex(inner, color);
        mesh.colored_vertex(p, Color32::TRANSPARENT);
    }
    // Inner quad.
    mesh.add_triangle(0, 2, 4);
    mesh.add_triangle(0, 4, 6);
    for i in 0..4u32 {
        let j = (i + 1) % 4;
        mesh.add_triangle(2 * i, 2 * i + 1, 2 * j);
        mesh.add_triangle(2 * j, 2 * i + 1, 2 * j + 1);
    }
    egui::Shape::mesh(mesh)
}

/// The black line around the whole window, on top of everything.
pub fn paint_frame(ctx: &egui::Context) {
    let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new("app-frame")));
    let r = ctx.content_rect().shrink(FRAME.width / 2.0);
    painter.rect_stroke(r, 0.0, FRAME, egui::StrokeKind::Middle);
}

/// One frame of finger gestures, read apart from the pointer so the pen
/// can keep drawing while fingers move the view.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gestures {
    /// Two-finger scroll (trackpad, Sidecar, a touch tablet) and a touch
    /// screen's two-finger drag: pan by this many points.
    pub pan: Vec2,
    /// Pinch (the change in distance between the fingers), Cmd+wheel, or a
    /// touch screen's pinch: zoom by this factor.
    pub pinch: f32,
    /// A mouse wheel's notches, in points: zoom by `exp(wheel × rate)`.
    pub wheel: f32,
}

/// Points per mouse-wheel line.
const LINE_POINTS: f32 = 50.0;

impl Gestures {
    pub const NONE: Gestures = Gestures { pan: Vec2::ZERO, pinch: 1.0, wheel: 0.0 };

    pub fn read(ctx: &egui::Context) -> Gestures {
        ctx.input(|i| {
            let mut g = Gestures { pinch: i.zoom_delta(), ..Gestures::NONE };
            for e in &i.events {
                if let egui::Event::MouseWheel { unit, delta, modifiers, .. } = e {
                    // Cmd+wheel is already in `zoom_delta`.
                    if modifiers.command || modifiers.ctrl {
                        continue;
                    }
                    match unit {
                        egui::MouseWheelUnit::Point => g.pan += *delta,
                        egui::MouseWheelUnit::Line => g.wheel += delta.y * LINE_POINTS,
                        egui::MouseWheelUnit::Page => g.wheel += delta.y * LINE_POINTS * 10.0,
                    }
                }
            }
            if let Some(touch) = i.multi_touch() {
                g.pan += touch.translation_delta;
            }
            g
        })
    }
}

/// What the ball shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Glyph {
    Plus,
    Back,
    Cross,
    /// Done selecting.
    Check,
}

/// Nodes around the ball's surface.
const RING: usize = 72;

/// The ball: a spring for its size, and a ring of coupled springs for its
/// surface, so it wobbles like a drop of liquid. Hovered it grows and
/// brightens by 20%; pressed it shrinks and dims by 40%; let go it springs
/// back with a 5% overshoot.
#[derive(Clone, Debug)]
pub struct Ball {
    pub scale: f32,
    vel: f32,
    h: Vec<f32>,
    v: Vec<f32>,
    pub pressed: bool,
    /// Released while over the ball: no hover growth until it leaves.
    settle: bool,
    hovered: bool,
    last: Option<f64>,
    seed: u32,
}

impl Default for Ball {
    fn default() -> Self {
        Ball {
            scale: 1.0,
            vel: 0.0,
            h: vec![0.0; RING],
            v: vec![0.0; RING],
            pressed: false,
            settle: false,
            hovered: false,
            last: None,
            seed: 0x9e37_79b9,
        }
    }
}

/// Spring for the size: about 5% overshoot from a press back to rest.
const STIFF: f32 = 320.0;
const DAMP: f32 = 2.0 * 0.55 * 17.9;

impl Ball {
    fn rand(&mut self) -> f32 {
        // xorshift: the same wobble on every machine.
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    pub fn contains(&self, center: Pos2, pos: Pos2) -> bool {
        (pos - center).length() <= BALL_RADIUS * self.scale.max(1.0) * 1.08
    }

    pub fn press(&mut self) {
        self.pressed = true;
        for i in 0..RING {
            self.v[i] -= 0.55 + 0.25 * self.rand();
        }
    }

    pub fn release(&mut self) {
        if self.pressed {
            self.pressed = false;
            self.settle = true;
            for i in 0..RING {
                self.v[i] += 0.35 * self.rand();
            }
        }
    }

    /// Sets the hover and kicks the surface where the pointer came in.
    pub fn hover(&mut self, hovered: bool, angle: f32) {
        if hovered && !self.hovered {
            let at = ((angle / std::f32::consts::TAU).rem_euclid(1.0) * RING as f32) as usize % RING;
            for k in 0..7 {
                let i = (at + RING - 3 + k) % RING;
                self.v[i] += 0.9 * (1.0 - (k as f32 - 3.0).abs() / 4.0);
            }
        }
        if !hovered {
            self.settle = false;
        }
        self.hovered = hovered;
    }

    fn target(&self) -> f32 {
        if self.pressed {
            0.6
        } else if self.hovered && !self.settle {
            1.2
        } else {
            1.0
        }
    }

    /// Advances to `now`. Returns whether it is still moving.
    pub fn step(&mut self, now: f64) -> bool {
        let dt = self.last.map_or(1.0 / 60.0, |t| (now - t) as f32).clamp(0.0, 1.0 / 20.0);
        self.last = Some(now);
        let steps = 4;
        let dt = dt / steps as f32;
        for _ in 0..steps {
            let a = STIFF * (self.target() - self.scale) - DAMP * self.vel;
            self.vel += a * dt;
            self.scale += self.vel * dt;
            // The surface: neighbours pull together (a wave runs round),
            // each node is pulled home, and it all loses a little energy.
            let mut acc = vec![0.0; RING];
            for i in 0..RING {
                let l = self.h[(i + RING - 1) % RING];
                let r = self.h[(i + 1) % RING];
                acc[i] = 260.0 * (l + r - 2.0 * self.h[i]) - 90.0 * self.h[i] - 3.2 * self.v[i];
            }
            for i in 0..RING {
                self.v[i] += acc[i] * dt;
                self.h[i] += self.v[i] * dt;
            }
        }
        // A slow living shimmer.
        let i = ((self.rand() * 0.5 + 0.5) * RING as f32) as usize % RING;
        let kick = 0.06 * self.rand();
        self.v[i] += kick;
        true
    }

    /// The surface's height at node `i`, as a share of the radius.
    pub fn surface(&self, i: usize) -> f32 {
        self.h[i % RING].clamp(-0.12, 0.12) * 0.35
    }

    pub fn paint(&self, painter: &egui::Painter, center: Pos2, glyph: Glyph, color: Color32) {
        let s = self.scale;
        let r = BALL_RADIUS * s;
        // Brightness follows size: +20% hovered, -40% pressed.
        let bright = |c: Color32, k: f32| {
            let f = |v: u8| ((v as f32 * k).clamp(0.0, 255.0)) as u8;
            Color32::from_rgb(f(c.r()), f(c.g()), f(c.b()))
        };
        let fill = bright(color, s);
        painter.add(
            Shadow { offset: [5, 8], blur: 18, spread: 0, color: Color32::from_black_alpha(70) }
                .as_shape(Rect::from_center_size(center, Vec2::splat(r * 1.7)), r * 0.85),
        );
        let mut mesh = Mesh::default();
        mesh.colored_vertex(center, fill);
        for i in 0..RING {
            let t = std::f32::consts::TAU * i as f32 / RING as f32;
            let d = vec2(t.cos(), t.sin());
            let rr = r * (1.0 + self.surface(i));
            mesh.colored_vertex(center + d * rr, fill);
            mesh.colored_vertex(center + d * (rr + 1.2), Color32::TRANSPARENT);
        }
        for i in 0..RING as u32 {
            let j = (i + 1) % RING as u32;
            let (ai, ao, bi, bo) = (1 + 2 * i, 2 + 2 * i, 1 + 2 * j, 2 + 2 * j);
            mesh.add_triangle(0, ai, bi);
            mesh.add_triangle(ai, ao, bi);
            mesh.add_triangle(bi, ao, bo);
        }
        painter.add(egui::Shape::mesh(mesh));
        // A soft highlight up and left, where the light comes from.
        painter.circle_filled(center + vec2(-0.32, -0.36) * r, r * 0.34, Color32::from_white_alpha(28));
        let g = bright(BALL_GLYPH, s.min(1.0).max(0.75));
        let w = (r * 0.11).max(2.0);
        let a = r * 0.42;
        let stroke = Stroke::new(w, g);
        match glyph {
            Glyph::Plus => {
                painter.line_segment([center - vec2(a, 0.0), center + vec2(a, 0.0)], stroke);
                painter.line_segment([center - vec2(0.0, a), center + vec2(0.0, a)], stroke);
            }
            Glyph::Back => {
                painter.line_segment([center + vec2(a, 0.0), center - vec2(a, 0.0)], stroke);
                painter.line_segment([center - vec2(a, 0.0), center + vec2(-a * 0.25, -a * 0.7)], stroke);
                painter.line_segment([center - vec2(a, 0.0), center + vec2(-a * 0.25, a * 0.7)], stroke);
                for end in [center - vec2(a, 0.0), center + vec2(a, 0.0)] {
                    painter.circle_filled(end, w / 2.0, g);
                }
            }
            Glyph::Check => {
                let pts = [center + vec2(-a, 0.05 * a), center + vec2(-0.3 * a, 0.7 * a), center + vec2(a, -0.6 * a)];
                painter.line_segment([pts[0], pts[1]], stroke);
                painter.line_segment([pts[1], pts[2]], stroke);
                for p in pts {
                    painter.circle_filled(p, w / 2.0, g);
                }
            }
            Glyph::Cross => {
                // The + turned a quarter: the same size and weight.
                let d = a / std::f32::consts::SQRT_2;
                let ends = [vec2(-d, -d), vec2(d, d), vec2(-d, d), vec2(d, -d)];
                painter.line_segment([center + ends[0], center + ends[1]], stroke);
                painter.line_segment([center + ends[2], center + ends[3]], stroke);
                for e in ends {
                    painter.circle_filled(center + e, w / 2.0, g);
                }
            }
        }
        if glyph == Glyph::Plus {
            for end in [center - vec2(a, 0.0), center + vec2(a, 0.0), center - vec2(0.0, a), center + vec2(0.0, a)] {
                painter.circle_filled(end, w / 2.0, g);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(ball: &mut Ball, from: f64, secs: f64) -> (f32, f32, f64) {
        let (mut lo, mut hi, mut t) = (f32::MAX, f32::MIN, from);
        while t < from + secs {
            t += 1.0 / 60.0;
            ball.step(t);
            lo = lo.min(ball.scale);
            hi = hi.max(ball.scale);
        }
        (lo, hi, t)
    }

    #[test]
    fn hovering_grows_the_ball_about_twenty_percent() {
        let mut b = Ball::default();
        b.hover(true, 0.0);
        let (_, _, _) = run(&mut b, 0.0, 2.0);
        assert!((b.scale - 1.2).abs() < 0.01, "{}", b.scale);
    }

    #[test]
    fn a_press_shrinks_it_and_the_release_bounces_about_five_percent() {
        let mut b = Ball::default();
        b.hover(true, 0.0);
        let (_, _, t) = run(&mut b, 0.0, 1.0);
        b.press();
        let (lo, _, t) = run(&mut b, t, 1.0);
        assert!((lo - 0.6).abs() < 0.08, "pressed {lo}");
        b.release();
        let (_, hi, _) = run(&mut b, t, 2.0);
        assert!(hi > 1.02 && hi < 1.09, "overshoot {hi}");
        assert!((b.scale - 1.0).abs() < 0.01, "rest {}", b.scale);
        // Hover growth comes back only after the pointer leaves.
        b.hover(false, 0.0);
        b.hover(true, 0.0);
        let (_, _, _) = run(&mut b, 10.0, 2.0);
        assert!((b.scale - 1.2).abs() < 0.01);
    }

    #[test]
    fn the_surface_stays_a_ripple() {
        let mut b = Ball::default();
        for k in 0..20 {
            b.press();
            run(&mut b, k as f64, 0.3);
            b.release();
            run(&mut b, k as f64 + 0.3, 0.7);
        }
        let worst = (0..RING).map(|i| b.surface(i).abs()).fold(0.0, f32::max);
        assert!(worst < 0.05, "{worst}");
        assert!(b.h.iter().all(|h| h.is_finite()));
    }

    #[test]
    fn the_zoom_takes_a_fifth_of_a_second_and_overshoots_a_little() {
        assert_eq!(ease_bounce(0.0), 0.0);
        assert!((ease_bounce(1.0) - 1.0).abs() < 1e-6);
        let peak = (0..=100).map(|i| ease_bounce(i as f32 / 100.0)).fold(0.0, f32::max);
        assert!(peak > 1.01 && peak < 1.12, "{peak}");
        let z = Zoom {
            rel: "A.md".into(),
            from: Rect::from_min_size(pos2(100.0, 100.0), vec2(20.0, 10.0)),
            to: Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0)),
            start: 1.0,
            opening: true,
        };
        assert_eq!(z.rect(1.0), z.from);
        assert!(!z.done(1.1) && z.done(1.201));
        assert_eq!(z.rect(1.201), z.to);
    }

    #[test]
    fn a_soft_quad_fades_to_nothing_at_its_corners() {
        let q = [pos2(0.0, 0.0), pos2(100.0, 0.0), pos2(100.0, 100.0), pos2(0.0, 100.0)];
        let egui::Shape::Mesh(mesh) = soft_quad(q, Color32::WHITE, 10.0) else { panic!() };
        assert_eq!(mesh.vertices.len(), 8);
        assert!(mesh.vertices.iter().any(|v| v.color.a() == 0));
    }
}
