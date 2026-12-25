//! A page's tools: the faces its text can be set in, its text drawn with
//! light Markdown (`**bold**`, `*italic*`, `~~struck~~`, `#` headings, the
//! markers left in faintly), the formatting buttons' edits, and the
//! toolbar's drawn icons.

use std::collections::HashSet;
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use eframe::egui;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, FontFamily, FontId, Pos2, Rect, Stroke, Vec2, pos2, vec2};

use super::cards::{BODY_PT, LinkTint};

/// The faces a page can be set in: a name, and the macOS files for its
/// regular, bold, italic and bold italic.
pub const FACES: [(&str, [&str; 4]); 5] = [
    ("Georgia", ["Georgia", "Georgia Bold", "Georgia Italic", "Georgia Bold Italic"]),
    ("Verdana", ["Verdana", "Verdana Bold", "Verdana Italic", "Verdana Bold Italic"]),
    ("Trebuchet", ["Trebuchet MS", "Trebuchet MS Bold", "Trebuchet MS Italic", "Trebuchet MS Bold Italic"]),
    ("Times", ["Times New Roman", "Times New Roman Bold", "Times New Roman Italic", "Times New Roman Bold Italic"]),
    ("Courier", ["Courier New", "Courier New Bold", "Courier New Italic", "Courier New Bold Italic"]),
];

const FONT_DIR: &str = "/System/Library/Fonts/Supplemental";

/// The font families installed, by name.
static INSTALLED: OnceLock<HashSet<String>> = OnceLock::new();

fn family_name(face: &str, bold: bool, italic: bool) -> String {
    format!("face:{face}:{}{}", if bold { "b" } else { "" }, if italic { "i" } else { "" })
}

/// Adds each face found on this machine as four families (regular, bold,
/// italic, bold italic), each falling back to the default fonts for
/// anything it lacks.
pub fn install_faces(fonts: &mut egui::FontDefinitions) {
    let fallback = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let mut installed = HashSet::new();
    for (face, files) in FACES {
        for (k, file) in files.iter().enumerate() {
            let Ok(bytes) = std::fs::read(format!("{FONT_DIR}/{file}.ttf")) else {
                continue;
            };
            let key = format!("file:{file}");
            fonts.font_data.insert(key.clone(), Arc::new(egui::FontData::from_owned(bytes)));
            let name = family_name(face, k & 1 == 1, k >= 2);
            let mut chain = vec![key];
            chain.extend(fallback.iter().cloned());
            fonts.families.insert(FontFamily::Name(name.clone().into()), chain);
            installed.insert(name);
        }
    }
    let _ = INSTALLED.set(installed);
}

/// The family for `face` in a style, and whether italics must be slanted
/// by hand (no italic file).
fn family(face: &str, bold: bool, italic: bool) -> (FontFamily, bool) {
    let has = |b, i| INSTALLED.get().is_some_and(|s| s.contains(&family_name(face, b, i)));
    if has(bold, italic) {
        (FontFamily::Name(family_name(face, bold, italic).into()), false)
    } else if has(bold, false) {
        (FontFamily::Name(family_name(face, bold, false).into()), italic)
    } else {
        (FontFamily::Proportional, italic)
    }
}

/// A heading's size against the body.
fn heading_scale(level: u8) -> f32 {
    match level {
        1 => 1.6,
        2 => 1.3,
        3 => 1.12,
        _ => 1.0,
    }
}

#[derive(Clone, Copy, PartialEq, Default)]
struct Style {
    bold: bool,
    italic: bool,
    strike: bool,
    heading: u8,
    marker: bool,
    link: Option<LinkTint>,
}

/// Byte ranges of paired inline markers in one line: (inside, kind) and
/// the markers' own ranges.
fn inline_marks(line: &str, base: usize) -> (Vec<(Range<usize>, u8)>, Vec<Range<usize>>) {
    // kind: 0 bold, 1 italic, 2 strike
    let mut tokens: [Vec<Range<usize>>; 3] = Default::default();
    let b = line.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if line[i..].starts_with("**") {
            tokens[0].push(base + i..base + i + 2);
            i += 2;
        } else if line[i..].starts_with("~~") {
            tokens[2].push(base + i..base + i + 2);
            i += 2;
        } else if b[i] == b'*' {
            tokens[1].push(base + i..base + i + 1);
            i += 1;
        } else {
            i += line[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    let mut spans = Vec::new();
    let mut markers = Vec::new();
    for (kind, toks) in tokens.iter().enumerate() {
        for pair in toks.chunks_exact(2) {
            spans.push((pair[0].end..pair[1].start, kind as u8));
            markers.push(pair[0].clone());
            markers.push(pair[1].clone());
        }
    }
    (spans, markers)
}

/// `text[range]` set in `face` at body size `q` with light Markdown, its
/// links tinted, wrapping at `wrap_local × q / BODY_PT`; a newline goes in
/// before each byte in `breaks` (the reference layout's wraps), so a
/// style carries across a wrapped line.
#[allow(clippy::too_many_arguments)]
pub fn page_job(
    text: &str,
    range: Range<usize>,
    links: &[(Range<usize>, LinkTint)],
    q: f32,
    wrap_local: f32,
    color: Color32,
    face: &str,
    breaks: &[usize],
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let body = &text[range.clone()];
    let mut styles: Vec<(usize, Style)> = Vec::new();
    let mut at = range.start;
    for line in body.split_inclusive('\n') {
        let trimmed = line.trim_end_matches('\n');
        let hashes = trimmed.bytes().take_while(|c| *c == b'#').count();
        let heading = if (1..=3).contains(&hashes) && trimmed[hashes..].starts_with(' ') { hashes as u8 } else { 0 };
        let (spans, markers) = inline_marks(trimmed, at);
        for (i, c) in line.char_indices() {
            let p = at + i;
            let inside = |k: u8| spans.iter().any(|(r, kind)| *kind == k && r.contains(&p));
            let mut s = Style {
                bold: inside(0) || heading > 0,
                italic: inside(1),
                strike: inside(2),
                heading,
                marker: markers.iter().any(|r| r.contains(&p)) || (heading > 0 && i <= hashes),
                link: links.iter().find(|(r, _)| r.contains(&p)).map(|(_, t)| *t),
            };
            if c == '\n' {
                s = Style { heading, ..Style::default() };
            }
            styles.push((p, s));
        }
        at += line.len();
    }
    let format = |s: Style| {
        let size = q * heading_scale(s.heading);
        let (family, slant) = family(face, s.bold, s.italic);
        let tint = match (s.marker, s.link) {
            (true, _) => crate::FAINT,
            (_, Some(LinkTint::Resolved)) => super::LINK,
            (_, Some(LinkTint::Faint)) => crate::FAINT,
            _ => color,
        };
        TextFormat {
            font_id: FontId::new(size, family),
            line_height: Some(1.5 * size),
            color: tint,
            italics: slant,
            strikethrough: if s.strike { Stroke::new((size * 0.07).max(0.5), tint) } else { Stroke::NONE },
            ..Default::default()
        }
    };
    let mut breaks = breaks.iter().copied().peekable();
    let mut run_start = range.start;
    let mut run_style = styles.first().map(|s| s.1).unwrap_or_default();
    let flush = |job: &mut LayoutJob, from: usize, to: usize, style: Style| {
        if from < to {
            job.append(&text[from..to], 0.0, format(style));
        }
    };
    for &(p, s) in &styles {
        let brk = breaks.peek().is_some_and(|b| *b == p);
        if s != run_style || brk {
            flush(&mut job, run_start, p, run_style);
            run_start = p;
            run_style = s;
        }
        if brk {
            breaks.next();
            job.append("\n", 0.0, format(Style { heading: s.heading, ..Style::default() }));
        }
    }
    flush(&mut job, run_start, range.end, run_style);
    job.wrap.max_width = wrap_local * q / BODY_PT;
    job.keep_trailing_whitespace = true;
    job
}

/// Where a reference layout of `text[start..]` wraps lines: the byte
/// before which each wrapped row starts.
pub fn soft_breaks(galley: &egui::Galley, text: &str, start: usize) -> Vec<usize> {
    let mut chars = Vec::new();
    let mut at = 0;
    let last = galley.rows.len().saturating_sub(1);
    for (i, row) in galley.rows.iter().enumerate() {
        at += row.char_count_excluding_newline().0;
        if row.ends_with_newline {
            at += 1;
        } else if i < last {
            chars.push(at);
        }
    }
    let mut out = Vec::with_capacity(chars.len());
    let mut wanted = chars.into_iter().peekable();
    for (n, (i, _)) in text[start..].char_indices().enumerate() {
        while wanted.peek().is_some_and(|c| *c == n) {
            wanted.next();
            out.push(start + i);
        }
    }
    out
}

fn byte_at(text: &str, ch: usize) -> usize {
    text.char_indices().nth(ch).map_or(text.len(), |(i, _)| i)
}

fn chars_in(s: &str) -> usize {
    s.chars().count()
}

/// Puts `marker` around the selection `a..b` (chars), or takes it off when
/// it is already there. The text and the selection after.
pub fn toggle_wrap(text: &str, a: usize, b: usize, marker: &str) -> (String, usize, usize) {
    let (a, b) = (a.min(b), a.max(b));
    let (ba, bb) = (byte_at(text, a), byte_at(text, b));
    let m = marker.len();
    let mc = chars_in(marker);
    // Markers just outside the selection.
    if ba >= m && text[..ba].ends_with(marker) && text[bb..].starts_with(marker) {
        let out = format!("{}{}{}", &text[..ba - m], &text[ba..bb], &text[bb + m..]);
        return (out, a - mc, b - mc);
    }
    // Markers just inside it.
    let sel = &text[ba..bb];
    if sel.len() >= 2 * m && sel.starts_with(marker) && sel.ends_with(marker) {
        let out = format!("{}{}{}", &text[..ba], &sel[m..sel.len() - m], &text[bb..]);
        return (out, a, b - 2 * mc);
    }
    let out = format!("{}{marker}{sel}{marker}{}", &text[..ba], &text[bb..]);
    (out, a + mc, b + mc)
}

/// The kinds of line the formatting buttons set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineKind {
    /// Cycles none → `# ` → `## ` → `### ` → none.
    Heading,
    /// Toggles `- `.
    Bullet,
}

/// Changes the start of every line the selection `a..b` (chars) touches.
/// The text and the selection after.
pub fn toggle_lines(text: &str, a: usize, b: usize, kind: LineKind) -> (String, usize, usize) {
    let (a, b) = (a.min(b), a.max(b));
    let (ba, bb) = (byte_at(text, a), byte_at(text, b));
    let first = text[..ba].rfind('\n').map_or(0, |i| i + 1);
    let last_end = text[bb..].find('\n').map_or(text.len(), |i| bb + i);
    let block = &text[first..last_end];
    let lines: Vec<&str> = block.split('\n').collect();
    let level = |l: &str| {
        let h = l.bytes().take_while(|c| *c == b'#').count();
        if (1..=3).contains(&h) && l[h..].starts_with(' ') { h } else { 0 }
    };
    let new: Vec<String> = match kind {
        LineKind::Heading => {
            let next = (level(lines[0]) + 1) % 4;
            lines
                .iter()
                .map(|l| {
                    let h = level(l);
                    let rest = if h > 0 { &l[h + 1..] } else { l };
                    if next == 0 { rest.to_owned() } else { format!("{} {rest}", "#".repeat(next)) }
                })
                .collect()
        }
        LineKind::Bullet => {
            let all = lines.iter().all(|l| l.starts_with("- "));
            lines
                .iter()
                .map(|l| if all { l[2..].to_owned() } else { format!("- {l}") })
                .collect()
        }
    };
    let first_delta = chars_in(&new[0]) as isize - chars_in(lines[0]) as isize;
    let total_delta: isize = new.iter().map(|l| chars_in(l) as isize).sum::<isize>()
        - lines.iter().map(|l| chars_in(l) as isize).sum::<isize>();
    let out = format!("{}{}{}", &text[..first], new.join("\n"), &text[last_end..]);
    let line_start = chars_in(&text[..first]);
    let na = (a as isize + first_delta).max(line_start as isize) as usize;
    let nb = (b as isize + total_delta).max(na as isize) as usize;
    (out, na, nb)
}

/// The toolbar's icons.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    Text,
    Lasso,
    Brush,
    Eraser,
    Hand,
}

/// Draws `icon` in `r` in `c`.
pub fn paint_icon(painter: &egui::Painter, r: Rect, icon: Icon, c: Color32) {
    let at = |x: f32, y: f32| pos2(r.min.x + x * r.width(), r.min.y + y * r.height());
    let w = r.width();
    let line = Stroke::new((w * 0.06).max(1.5), c);
    match icon {
        Icon::Text => {
            let (family, _) = family("Georgia", true, false);
            painter.text(r.center(), egui::Align2::CENTER_CENTER, "T", FontId::new(w * 0.62, family), c);
        }
        Icon::Lasso => {
            // A dashed loop with a tail.
            let (cx, cy, rx, ry) = (0.52, 0.4, 0.32, 0.22);
            let n = 28;
            let p = |k: usize| {
                let t = k as f32 / n as f32 * std::f32::consts::TAU;
                at(cx + rx * t.cos(), cy + ry * t.sin())
            };
            for k in (0..n).step_by(2) {
                painter.line_segment([p(k), p(k + 1)], line);
            }
            let tail = [at(0.36, 0.58), at(0.34, 0.72), at(0.42, 0.8), at(0.36, 0.9)];
            painter.add(egui::Shape::line(tail.to_vec(), line));
        }
        Icon::Brush => {
            // A pencil, tip down-left.
            let d = vec2(-0.7071, 0.7071);
            let n = vec2(0.7071, 0.7071);
            let top = vec2(0.78, 0.22);
            let half = 0.09;
            let len = 0.5;
            let q = |v: Vec2| at(v.x, v.y);
            let body = vec![
                q(top + n * half),
                q(top - n * half),
                q(top + d * len - n * half),
                q(top + d * len + n * half),
            ];
            painter.add(egui::Shape::convex_polygon(body, c, Stroke::NONE));
            let tip = vec![q(top + d * len + n * half), q(top + d * len - n * half), q(top + d * (len + 0.17))];
            painter.add(egui::Shape::convex_polygon(tip, c.gamma_multiply(0.55), Stroke::NONE));
        }
        Icon::Eraser => {
            let rot = egui::emath::Rot2::from_angle(-std::f32::consts::FRAC_PI_4);
            let center = at(0.5, 0.47).to_vec2();
            let (hw, hh) = (0.3 * w, 0.14 * w);
            let corner = |x: f32, y: f32| (center + rot * vec2(x, y)).to_pos2();
            let outline = vec![corner(-hw, -hh), corner(hw, -hh), corner(hw, hh), corner(-hw, hh)];
            let felt = vec![corner(-hw, -hh), corner(-hw * 0.2, -hh), corner(-hw * 0.2, hh), corner(-hw, hh)];
            painter.add(egui::Shape::convex_polygon(felt, c, Stroke::NONE));
            painter.add(egui::Shape::closed_line(outline, line));
            painter.line_segment([at(0.2, 0.86), at(0.8, 0.86)], line);
        }
        Icon::Hand => {
            let round = (w * 0.05).max(1.0);
            let palm = Rect::from_min_max(at(0.3, 0.46), at(0.74, 0.86));
            painter.rect_filled(palm, w * 0.12, c);
            for (x, top) in [(0.31, 0.24), (0.42, 0.16), (0.53, 0.18), (0.64, 0.28)] {
                let f = Rect::from_min_max(at(x, top), at(x + 0.095, 0.6));
                painter.rect_filled(f, round, c);
            }
            let rot = egui::emath::Rot2::from_angle(0.75);
            let base = at(0.33, 0.66).to_vec2();
            let corner = |x: f32, y: f32| (base + rot * vec2(x * w, y * w)).to_pos2();
            let thumb = vec![corner(-0.05, -0.2), corner(0.05, -0.2), corner(0.05, 0.0), corner(-0.05, 0.0)];
            painter.add(egui::Shape::convex_polygon(thumb, c, Stroke::NONE));
        }
    }
}

/// A dashed line through `pts` (the lasso's loop).
pub fn dashed(painter: &egui::Painter, pts: &[Pos2], stroke: Stroke, dash: f32) {
    let mut on = true;
    let mut left = dash;
    for w in pts.windows(2) {
        let (mut a, b) = (w[0], w[1]);
        let mut seg = (b - a).length();
        while seg > 0.0 {
            let step = seg.min(left);
            let p = a + (b - a).normalized() * step;
            if on {
                painter.line_segment([a, p], stroke);
            }
            seg -= step;
            left -= step;
            a = p;
            if left <= 0.0 {
                on = !on;
                left = dash;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bold_wraps_and_unwraps_a_selection() {
        let (t, a, b) = toggle_wrap("say hi now", 4, 6, "**");
        assert_eq!(t, "say **hi** now");
        assert_eq!((a, b), (6, 8));
        let (t, a, b) = toggle_wrap(&t, a, b, "**");
        assert_eq!(t, "say hi now");
        assert_eq!((a, b), (4, 6));
        // Selected with its markers: they come off too.
        let (t, a, b) = toggle_wrap("say *hi* now", 4, 8, "*");
        assert_eq!((t.as_str(), a, b), ("say hi now", 4, 6));
        // Nothing selected: an empty pair with the caret inside.
        let (t, a, b) = toggle_wrap("ab", 1, 1, "~~");
        assert_eq!((t.as_str(), a, b), ("a~~~~b", 3, 3));
    }

    #[test]
    fn headings_cycle_and_bullets_toggle_on_every_line_touched() {
        let text = "one\ntwo\nthree";
        let (t, ..) = toggle_lines(text, 0, 0, LineKind::Heading);
        assert_eq!(t, "# one\ntwo\nthree");
        let (t, ..) = toggle_lines(&t, 0, 0, LineKind::Heading);
        assert_eq!(t, "## one\ntwo\nthree");
        let (t, ..) = toggle_lines(&t, 0, 0, LineKind::Heading);
        let (t, ..) = toggle_lines(&t, 0, 0, LineKind::Heading);
        assert_eq!(t, "one\ntwo\nthree", "past ### back to plain");
        // Lines two and three (chars 5..10).
        let (t, a, b) = toggle_lines(text, 5, 10, LineKind::Bullet);
        assert_eq!(t, "one\n- two\n- three");
        assert_eq!((a, b), (7, 14));
        let (t, ..) = toggle_lines(&t, 7, 14, LineKind::Bullet);
        assert_eq!(t, "one\ntwo\nthree");
    }

    #[test]
    fn markdown_marks_pair_up_on_a_line_and_lone_stars_stay_plain() {
        let (spans, markers) = inline_marks("a **b** *c* ~~d~~ 5 * 3", 0);
        assert!(spans.contains(&(4..5, 0)));
        assert!(spans.contains(&(9..10, 1)));
        assert!(spans.contains(&(14..15, 2)));
        assert_eq!(markers.len(), 6, "the lone * in 5 * 3 pairs with nothing");
    }
}
