//! A note's text in a Loro document: the characters in the `body` text,
//! styles as marks over them. Markdown goes in and comes out through
//! [`markup`], so the page editor keeps working while the world stores
//! real marks.

use loro::{ExpandType, LoroDoc, LoroText, LoroValue, StyleConfig, StyleConfigMap, TextDelta, UpdateOptions};

use crate::markup::{self, BOLD, HEADING, ITALIC, MARKDOWN_KEYS, STRIKE, Style};

pub const BODY: &str = "body";
/// A font family over a run of text. No Markdown form: kept as it is when
/// Markdown comes in.
pub const FONT: &str = "font";
/// A text size in points over a run.
pub const SIZE: &str = "size";

/// A new document, set up for marks.
pub fn new_doc() -> LoroDoc {
    let doc = LoroDoc::new();
    configure(&doc);
    doc
}

/// How each mark grows when text is typed at its edge: inline styles carry
/// on to text typed right after them; a heading only covers its line.
pub fn configure(doc: &LoroDoc) {
    let mut styles = StyleConfigMap::new();
    for key in [BOLD, ITALIC, STRIKE, FONT, SIZE] {
        styles.insert(key.into(), StyleConfig { expand: ExpandType::After });
    }
    styles.insert(HEADING.into(), StyleConfig { expand: ExpandType::None });
    doc.config_text_style(styles);
    doc.config_default_text_style(Some(StyleConfig { expand: ExpandType::None }));
}

pub fn body(doc: &LoroDoc) -> LoroText {
    doc.get_text(BODY)
}

/// The text and each character's Markdown style.
pub fn styled(doc: &LoroDoc) -> (String, Vec<Style>) {
    let mut text = String::new();
    let mut styles = Vec::new();
    for delta in body(doc).to_delta() {
        let TextDelta::Insert { insert, attributes } = delta else {
            continue;
        };
        let on = |key: &str| attributes.as_ref().and_then(|a| a.get(key)).is_some_and(truthy);
        let heading = attributes
            .as_ref()
            .and_then(|a| a.get(HEADING))
            .and_then(|v| match v {
                LoroValue::I64(n) => Some((*n).clamp(0, 3) as u8),
                _ => None,
            })
            .unwrap_or(0);
        let style = Style { bold: on(BOLD), italic: on(ITALIC), strike: on(STRIKE), heading };
        styles.extend(insert.chars().map(|_| style));
        text.push_str(&insert);
    }
    (text, styles)
}

fn truthy(v: &LoroValue) -> bool {
    !matches!(v, LoroValue::Null | LoroValue::Bool(false))
}

/// The body as Markdown.
pub fn markdown(doc: &LoroDoc) -> String {
    let (text, styles) = styled(doc);
    markup::render(&text, &styles)
}

/// Makes the body say `md`: the smallest text change, then each Markdown
/// style set or cleared where it differs. Marks under other keys stay.
pub fn set_markdown(doc: &LoroDoc, md: &str) {
    let want = markup::parse(md);
    let text = body(doc);
    if text.to_string() != want.text {
        let _ = text.update(&want.text, UpdateOptions::default());
    }
    let (_, have) = styled(doc);
    debug_assert_eq!(have.len(), want.styles.len());
    let n = have.len().min(want.styles.len());
    for key in MARKDOWN_KEYS {
        let value = |s: &Style| match key {
            BOLD => s.bold as i64,
            ITALIC => s.italic as i64,
            STRIKE => s.strike as i64,
            _ => s.heading as i64,
        };
        let mut i = 0;
        while i < n {
            let target = value(&want.styles[i]);
            if value(&have[i]) == target {
                i += 1;
                continue;
            }
            let start = i;
            while i < n && value(&want.styles[i]) == target && value(&have[i]) != target {
                i += 1;
            }
            let _ = if target == 0 {
                text.unmark(start..i, key)
            } else if key == HEADING {
                text.mark(start..i, key, target)
            } else {
                text.mark(start..i, key, true)
            };
        }
    }
    doc.commit();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_goes_in_as_marks_and_comes_out_the_same() {
        let doc = new_doc();
        let md = "# Morning\nsome **bold** and *it*\n~~old~~ plan";
        set_markdown(&doc, md);
        assert_eq!(body(&doc).to_string(), "Morning\nsome bold and it\nold plan");
        assert_eq!(markdown(&doc), md);
        set_markdown(&doc, "# Morning\nsome bold and *it*\n~~old~~ plan!");
        assert_eq!(markdown(&doc), "# Morning\nsome bold and *it*\n~~old~~ plan!");
    }

    #[test]
    fn a_font_mark_survives_markdown_edits() {
        let doc = new_doc();
        set_markdown(&doc, "hello world");
        body(&doc).mark(0..5, FONT, "Georgia").unwrap();
        set_markdown(&doc, "hello **world** again");
        let delta = body(&doc).to_delta();
        let TextDelta::Insert { insert, attributes } = &delta[0] else { panic!() };
        assert_eq!(insert, "hello");
        assert_eq!(attributes.as_ref().unwrap().get(FONT), Some(&LoroValue::from("Georgia")));
        assert_eq!(markdown(&doc), "hello **world** again");
    }

    #[test]
    fn two_devices_typing_at_once_both_keep_their_words() {
        let a = new_doc();
        set_markdown(&a, "The plan\nis simple");
        let b = new_doc();
        configure(&b);
        b.import(&a.export(loro::ExportMode::Snapshot).unwrap()).unwrap();
        set_markdown(&a, "The **big** plan\nis simple");
        set_markdown(&b, "The plan\nis simple *enough*");
        a.import(&b.export(loro::ExportMode::Snapshot).unwrap()).unwrap();
        b.import(&a.export(loro::ExportMode::Snapshot).unwrap()).unwrap();
        assert_eq!(markdown(&a), "The **big** plan\nis simple *enough*");
        assert_eq!(markdown(&b), markdown(&a));
    }
}
