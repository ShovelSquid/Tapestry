//! Light Markdown to plain text with marks, and back.
//!
//! The app's pages still show and edit Markdown (`**bold**`, `*italic*`,
//! `~~strike~~`, `#` to `###` headings), read by the same rules as the
//! page renderer: inside one line, each kind's markers pair up in order. A
//! world keeps the text without the markers, with the styles as marks over
//! it, so styles merge like text does and can grow past what Markdown says
//! (fonts, and later rules such as fire).
//!
//! Conversion never changes what the user typed: [`parse`] keeps a line as
//! literal text, markers and all, unless [`render`] gives the very same line
//! back from its marks.

use std::ops::Range;

/// What a character carries, for the kinds Markdown can say.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct Style {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    /// 1 to 3 for a heading line, 0 otherwise.
    pub heading: u8,
}

/// One style over a range of characters (char indices into the text).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mark {
    pub range: Range<usize>,
    pub key: &'static str,
    /// 1 for an on/off style; the level for a heading.
    pub value: i64,
}

pub const BOLD: &str = "bold";
pub const ITALIC: &str = "italic";
pub const STRIKE: &str = "strike";
pub const HEADING: &str = "heading";
/// The keys Markdown can say; marks under any other key (a font, an effect)
/// are left alone when Markdown comes in.
pub const MARKDOWN_KEYS: [&str; 4] = [BOLD, ITALIC, STRIKE, HEADING];

/// The text without markers, and each character's style.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Parsed {
    pub text: String,
    pub styles: Vec<Style>,
}

impl Parsed {
    /// The styles as marks, one per run.
    pub fn marks(&self) -> Vec<Mark> {
        let mut out = Vec::new();
        for key in MARKDOWN_KEYS {
            let value = |s: &Style| match key {
                BOLD => s.bold as i64,
                ITALIC => s.italic as i64,
                STRIKE => s.strike as i64,
                _ => s.heading as i64,
            };
            let mut i = 0;
            while i < self.styles.len() {
                let v = value(&self.styles[i]);
                let start = i;
                while i < self.styles.len() && value(&self.styles[i]) == v {
                    i += 1;
                }
                if v != 0 {
                    out.push(Mark { range: start..i, key, value: v });
                }
            }
        }
        out
    }
}

/// Markdown to text and styles, line by line.
pub fn parse(markdown: &str) -> Parsed {
    let mut out = Parsed::default();
    for (n, line) in markdown.split('\n').enumerate() {
        if n > 0 {
            out.text.push('\n');
            out.styles.push(Style::default());
        }
        let (text, styles) = parse_line(line);
        if render_line(&text, &styles) == line {
            out.text.push_str(&text);
            out.styles.extend(styles);
        } else {
            out.text.push_str(line);
            out.styles.extend(line.chars().map(|_| Style::default()));
        }
    }
    out
}

/// Text and styles back to Markdown.
pub fn render(text: &str, styles: &[Style]) -> String {
    let mut out = String::with_capacity(text.len() + 16);
    let mut at = 0;
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
            at += 1;
        }
        let count = line.chars().count();
        let end = (at + count).min(styles.len());
        out.push_str(&render_line(line, &styles[at.min(end)..end]));
        at += count;
    }
    out
}

fn parse_line(line: &str) -> (String, Vec<Style>) {
    let hashes = line.bytes().take_while(|c| *c == b'#').count();
    let heading = if (1..=3).contains(&hashes) && line[hashes..].starts_with(' ') { hashes as u8 } else { 0 };
    let body = if heading > 0 { &line[hashes + 1..] } else { line };
    // Each kind's markers, by byte range, paired in order.
    let mut tokens: [Vec<Range<usize>>; 3] = Default::default();
    let b = body.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if body[i..].starts_with("**") {
            tokens[0].push(i..i + 2);
            i += 2;
        } else if body[i..].starts_with("~~") {
            tokens[2].push(i..i + 2);
            i += 2;
        } else if b[i] == b'*' {
            tokens[1].push(i..i + 1);
            i += 1;
        } else {
            i += body[i..].chars().next().map_or(1, char::len_utf8);
        }
    }
    let mut marker = vec![false; body.len()];
    let mut spans: Vec<(Range<usize>, usize)> = Vec::new();
    for (kind, toks) in tokens.iter().enumerate() {
        for pair in toks.chunks_exact(2) {
            spans.push((pair[0].end..pair[1].start, kind));
            for r in [&pair[0], &pair[1]] {
                marker[r.clone()].iter_mut().for_each(|m| *m = true);
            }
        }
    }
    let mut text = String::with_capacity(body.len());
    let mut styles = Vec::new();
    for (p, c) in body.char_indices() {
        if marker[p] {
            continue;
        }
        let inside = |k: usize| spans.iter().any(|(r, kind)| *kind == k && r.contains(&p));
        text.push(c);
        styles.push(Style { bold: inside(0), italic: inside(1), strike: inside(2), heading });
    }
    (text, styles)
}

fn render_line(line: &str, styles: &[Style]) -> String {
    let mut out = String::with_capacity(line.len() + 8);
    let heading = styles.first().map_or(0, |s| s.heading);
    if heading > 0 {
        out.push_str(&"#".repeat(heading as usize));
        out.push(' ');
    }
    let mut on = Style::default();
    let flags = |s: &Style| [s.bold, s.italic, s.strike];
    const MARKERS: [&str; 3] = ["**", "*", "~~"];
    for (i, c) in line.chars().enumerate() {
        let want = styles.get(i).copied().unwrap_or_default();
        let (now, next) = (flags(&on), flags(&want));
        for k in 0..3 {
            if now[k] && !next[k] {
                out.push_str(MARKERS[k]);
            }
        }
        for k in 0..3 {
            if !now[k] && next[k] {
                out.push_str(MARKERS[k]);
            }
        }
        on = want;
        out.push(c);
    }
    for (k, f) in flags(&on).into_iter().enumerate() {
        if f {
            out.push_str(MARKERS[k]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(s: &str) -> String {
        let p = parse(s);
        render(&p.text, &p.styles)
    }

    #[test]
    fn markers_become_marks_and_come_back_the_same() {
        let md = "# Title\nsome **bold** and *it* and ~~gone~~\n**bold *both* bold**\n***x***\n## Two";
        let p = parse(md);
        assert_eq!(p.text, "Title\nsome bold and it and gone\nbold both bold\nx\nTwo");
        assert_eq!(round(md), md);
        let bold: Vec<_> = p.marks().into_iter().filter(|m| m.key == BOLD).collect();
        assert_eq!(bold[0].range, 11..15, "{bold:?}");
        let heads: Vec<_> = p.marks().into_iter().filter(|m| m.key == HEADING).collect();
        assert_eq!((heads[0].range.clone(), heads[0].value), (0..5, 1));
        assert_eq!(heads[1].value, 2);
    }

    #[test]
    fn anything_that_would_not_come_back_stays_literal() {
        for s in [
            "**a****b**", "****", "* lone", "a * b", "#nospace", "# ", "**", "~~x", "*a**b*", "x**y**z*", "",
            "\n\n", "**é** ünï *ç*", "### ###", "#### four",
        ] {
            assert_eq!(round(s), s, "{s:?}");
        }
        assert_eq!(parse("**a****b**").text, "**a****b**");
    }

    #[test]
    fn every_short_string_of_marker_characters_round_trips() {
        let alphabet = ['*', '~', '#', ' ', 'a', '\n'];
        let mut n = 0u64;
        for len in 0..=6u32 {
            for code in 0..(alphabet.len() as u64).pow(len) {
                let mut c = code;
                let s: String = (0..len)
                    .map(|_| {
                        let ch = alphabet[(c % alphabet.len() as u64) as usize];
                        c /= alphabet.len() as u64;
                        ch
                    })
                    .collect();
                assert_eq!(round(&s), s, "{s:?}");
                n += 1;
            }
        }
        assert!(n > 50_000);
    }
}
