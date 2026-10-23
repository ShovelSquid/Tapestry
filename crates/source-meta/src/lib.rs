//! Source cards: notes that research brought in, each an ordinary `.md`
//! note whose frontmatter says where it came from.
//!
//! Research writes them, proposals reads their citations, and the knowledge
//! tree filters by them, so the format lives here once. Reading never fails
//! loudly: a note that is not a source card, or one whose frontmatter does
//! not parse, is simply `None`. Keys this crate does not know are ignored on
//! read and never written.

use tapestry_vault::frontmatter::{self, Frontmatter};
use tapestry_vault::layout::Rect;
use yaml_serde::Value;

/// Everything a source card records about where it came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceMeta {
    /// The provider: `openalex`, `arxiv`, `wikipedia`, `tavily` or `duckduckgo` (key `source`).
    pub provider: String,
    pub url: String,
    pub doi: Option<String>,
    pub openalex: Option<String>,
    pub arxiv: Option<String>,
    /// OpenAlex ids this work cites (key `referenced-works`).
    pub referenced_works: Vec<String>,
    /// The query that found it.
    pub query: String,
    /// ISO 8601 UTC time it was found.
    pub found: String,
    /// Vault-relative path of the note that prompted the search (key `prompted-by`).
    pub prompted_by: String,
    /// `true` until the user keeps the card.
    pub suggested: bool,
}

/// The card's source record, or `None` when the note is not a source card
/// (`frontmatter::is_source_map`: a known provider in `source`, plus the
/// `found` and `suggested` keys research writes).
pub fn read(note_text: &str) -> Option<SourceMeta> {
    let Frontmatter::Parsed { map, .. } = frontmatter::split(note_text) else {
        return None;
    };
    if !frontmatter::is_source_map(&map) {
        return None;
    }
    let get = |key: &str| map.get(Value::String(key.to_owned()));
    let text = |key: &str| get(key).and_then(scalar_text).filter(|s| !s.is_empty());
    let provider = text("source")?;
    let referenced_works = match get("referenced-works") {
        Some(Value::Sequence(items)) => items.iter().filter_map(scalar_text).collect(),
        Some(v) => scalar_text(v).into_iter().collect(),
        None => Vec::new(),
    };
    Some(SourceMeta {
        provider,
        url: text("url").unwrap_or_default(),
        doi: text("doi"),
        openalex: text("openalex"),
        arxiv: text("arxiv"),
        referenced_works,
        query: text("query").unwrap_or_default(),
        found: text("found").unwrap_or_default(),
        prompted_by: text("prompted-by").unwrap_or_default(),
        suggested: matches!(get("suggested"), Some(Value::Bool(true))),
    })
}

fn scalar_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.trim().to_owned()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// The whole note for `VaultCmd::CreateNote`: frontmatter (with `x`, `y`,
/// `w`, `h` when `rect` is given; the Store adds `created`) and a body of
/// the title, the abstract and the URL. Keys always come in the same order.
pub fn render(meta: &SourceMeta, title: &str, abstract_text: &str, rect: Option<Rect>) -> String {
    let mut out = String::from("---\n");
    let mut put = |key: &str, value: String| {
        out.push_str(key);
        out.push_str(": ");
        out.push_str(&value);
        out.push('\n');
    };
    put("source", quote(&meta.provider));
    put("url", quote(&meta.url));
    for (key, value) in [("doi", &meta.doi), ("openalex", &meta.openalex), ("arxiv", &meta.arxiv)] {
        if let Some(v) = value {
            put(key, quote(v));
        }
    }
    if !meta.referenced_works.is_empty() {
        let items: Vec<String> = meta.referenced_works.iter().map(|w| quote(w)).collect();
        put("referenced-works", format!("[{}]", items.join(", ")));
    }
    put("query", quote(&meta.query));
    put("found", quote(&meta.found));
    put("prompted-by", quote(&meta.prompted_by));
    put("suggested", meta.suggested.to_string());
    if let Some(r) = rect {
        put("x", frontmatter::format_num(r.x));
        put("y", frontmatter::format_num(r.y));
        put("w", frontmatter::format_num(r.w));
        put("h", frontmatter::format_num(r.h));
    }
    out.push_str("---\n");
    let title: String = title.chars().map(|c| if c == '\n' || c == '\r' { ' ' } else { c }).collect();
    let title = title.trim();
    out.push_str("# ");
    out.push_str(&if title.is_empty() { "Untitled source".to_owned() } else { neutralize(title) });
    out.push_str("\n\n");
    let abstract_text = abstract_text.trim();
    if !abstract_text.is_empty() {
        let cut = match abstract_text.char_indices().nth(ABSTRACT_CAP) {
            Some((at, _)) => format!("{}…", &abstract_text[..at]),
            None => abstract_text.to_owned(),
        };
        out.push_str(&neutralize(&cut));
        out.push_str("\n\n");
    }
    out.push_str("Source: ");
    out.push_str(&neutralize(&meta.url));
    out.push('\n');
    out
}

/// Longest abstract written into a card, in characters; a longer one is cut
/// on a character boundary and ends in `…`.
pub const ABSTRACT_CAP: usize = 2000;

/// Zero-width space: invisible when the card is read, but it breaks the
/// byte patterns the vault parses.
const ZWSP: char = '\u{200B}';

/// Provider text made inert for the note body (never used on frontmatter
/// values): a zero-width space goes between every two consecutive `[`, so
/// no `[[link]]` or `![[embed]]` survives, and right after the caret of a
/// line's final whitespace-separated `^id` token when the vault would read
/// it as a block id. The words still read the same; the vault sees no
/// links and no ids.
fn neutralize(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for (n, line) in text.split('\n').enumerate() {
        if n > 0 {
            out.push('\n');
        }
        let trimmed = line.trim_end();
        let caret = trimmed
            .rfind(|c: char| c.is_whitespace())
            .map_or(0, |i| i + trimmed[i..].chars().next().map_or(1, char::len_utf8));
        let is_id = trimmed[caret..]
            .strip_prefix('^')
            .is_some_and(tapestry_vault::blocks::is_valid_id);
        let mut chars = line.char_indices().peekable();
        while let Some((i, c)) = chars.next() {
            out.push(c);
            if c == '[' && chars.peek().is_some_and(|&(_, next)| next == '[') {
                out.push(ZWSP);
            }
            if is_id && i == caret {
                out.push(ZWSP);
            }
        }
    }
    out
}

/// A `prompted-by` value split at its first `#^` into the note path and
/// the block id, if any: `A/X.md#^g1` is `("A/X.md", Some("g1"))`, and
/// `A/X.md` or `A/X.md#^` has no block. Phase 5 reads the same field.
pub fn prompted_target(prompted_by: &str) -> (&str, Option<&str>) {
    match prompted_by.split_once("#^") {
        Some((path, id)) => (path, Some(id).filter(|id| !id.is_empty())),
        None => (prompted_by, None),
    }
}

/// A double-quoted YAML scalar (JSON string syntax is valid YAML).
fn quote(s: &str) -> String {
    serde_json::to_string(s).expect("a string always serializes")
}

/// The card's identity across providers: `doi:..`, else `openalex:..`, else
/// `arxiv:..`, else `url:..` with the URL normalized.
pub fn source_key(meta: &SourceMeta) -> String {
    if let Some(doi) = meta.doi.as_deref().map(normalize_doi).filter(|d| !d.is_empty()) {
        return format!("doi:{doi}");
    }
    if let Some(id) = meta.openalex.as_deref().map(normalize_openalex).filter(|d| !d.is_empty()) {
        return format!("openalex:{id}");
    }
    if let Some(id) = meta.arxiv.as_deref().map(normalize_arxiv).filter(|d| !d.is_empty()) {
        return format!("arxiv:{id}");
    }
    format!("url:{}", normalize_url(&meta.url))
}

/// Lowercase, without a `https://doi.org/` or `doi:` prefix.
pub fn normalize_doi(doi: &str) -> String {
    let d = doi.trim().to_lowercase();
    let d = ["https://doi.org/", "http://doi.org/", "https://dx.doi.org/", "doi:"]
        .iter()
        .find_map(|p| d.strip_prefix(p))
        .unwrap_or(&d);
    d.to_owned()
}

/// `W123`, without the `https://openalex.org/` prefix.
pub fn normalize_openalex(id: &str) -> String {
    let id = id.trim();
    let id = id.rsplit('/').next().unwrap_or(id);
    id.to_uppercase()
}

/// The arXiv id without its version (`2310.01234v2` → `2310.01234`) or an
/// `arXiv:` / abs URL prefix.
pub fn normalize_arxiv(id: &str) -> String {
    let id = id.trim();
    let id = id.rsplit("/abs/").next().unwrap_or(id);
    let id = id.strip_prefix("arXiv:").or_else(|| id.strip_prefix("arxiv:")).unwrap_or(id);
    match id.rfind('v') {
        Some(i) if i > 0 && id[i + 1..].chars().all(|c| c.is_ascii_digit()) && i + 1 < id.len() => {
            id[..i].to_owned()
        }
        _ => id.to_owned(),
    }
}

/// Lowercase scheme and host, no fragment, no `utm_*`/`fbclid`/`gclid`
/// tracking parameters, and no trailing slash on the path.
pub fn normalize_url(url: &str) -> String {
    let url = url.trim();
    let url = url.split('#').next().unwrap_or(url);
    let (scheme, rest) = match url.split_once("://") {
        Some((s, r)) => (s.to_lowercase(), r),
        None => (String::new(), url),
    };
    let (hostpath, query) = match rest.split_once('?') {
        Some((h, q)) => (h, Some(q)),
        None => (rest, None),
    };
    let (host, path) = match hostpath.find('/') {
        Some(i) => (&hostpath[..i], &hostpath[i..]),
        None => (hostpath, ""),
    };
    let path = path.trim_end_matches('/');
    let mut out = String::new();
    if !scheme.is_empty() {
        out.push_str(&scheme);
        out.push_str("://");
    }
    out.push_str(&host.to_lowercase());
    out.push_str(path);
    if let Some(q) = query {
        let kept: Vec<&str> = q
            .split('&')
            .filter(|p| !p.is_empty())
            .filter(|p| {
                let name = p.split('=').next().unwrap_or(p).to_lowercase();
                !(name.starts_with("utm_") || name == "fbclid" || name == "gclid")
            })
            .collect();
        if !kept.is_empty() {
            out.push('?');
            out.push_str(&kept.join("&"));
        }
    }
    out
}

/// Longest slug kept from a title, in characters.
const SLUG_CHARS: usize = 80;

/// A vault-relative path for a new card titled `title` in `folder`:
/// `<slug>.md`, or `<slug> 2.md`, `<slug> 3.md`, … while `taken(rel)` is
/// true. The slug keeps the title's words and case but drops characters
/// that break file names or wikilinks.
pub fn file_name(title: &str, folder: &str, taken: &dyn Fn(&str) -> bool) -> String {
    let cleaned: String = title
        .chars()
        .map(|c| match c {
            '#' | '|' | '^' | ':' | '%' | '[' | ']' | '/' | '\\' | '?' | '*' | '"' | '<' | '>' => ' ',
            c if c.is_control() => ' ',
            c => c,
        })
        .collect();
    let words: Vec<&str> = cleaned.split_whitespace().collect();
    let mut slug: String = words.join(" ").chars().take(SLUG_CHARS).collect();
    slug = slug.trim().trim_start_matches('.').trim().to_owned();
    if slug.is_empty() {
        slug = "Source".to_owned();
    }
    let prefix = if folder.is_empty() { String::new() } else { format!("{}/", folder.trim_end_matches('/')) };
    let first = format!("{prefix}{slug}.md");
    if !taken(&first) {
        return first;
    }
    (2..)
        .map(|n| format!("{prefix}{slug} {n}.md"))
        .find(|rel| !taken(rel))
        .expect("an unbounded range always finds a free name")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> SourceMeta {
        SourceMeta {
            provider: "openalex".into(),
            url: "https://doi.org/10.1038/nature14539".into(),
            doi: Some("10.1038/nature14539".into()),
            openalex: Some("W2919115771".into()),
            arxiv: None,
            referenced_works: vec!["W1".into(), "W2".into()],
            query: "deep learning \"review\": overview".into(),
            found: "2026-10-22T23:40:00Z".into(),
            prompted_by: "Topic/Notes.md".into(),
            suggested: true,
        }
    }

    #[test]
    fn render_then_read_round_trips_every_field() {
        let meta = sample();
        let rect = Rect { x: 400.0, y: -40.0, w: 230.0, h: 150.0 };
        let text = render(&meta, "Deep learning", "A review.\nTwo lines.", Some(rect));
        assert_eq!(read(&text), Some(meta.clone()));
        assert!(text.contains("\nx: 400\n") && text.contains("\ny: -40\n"), "{text}");
        assert!(text.ends_with("# Deep learning\n\nA review.\nTwo lines.\n\nSource: https://doi.org/10.1038/nature14539\n"));
        // The vault reads the same position back.
        let layout = frontmatter::read_layout(&frontmatter::split(&text));
        assert_eq!((layout.x, layout.y), (Some(400.0), Some(-40.0)));

        let mut bare = meta;
        bare.doi = None;
        bare.openalex = None;
        bare.referenced_works.clear();
        bare.suggested = false;
        let text = render(&bare, "", "", None);
        assert_eq!(read(&text), Some(bare));
        assert!(text.contains("# Untitled source\n\nSource: "));
    }

    #[test]
    fn render_is_stable() {
        let a = render(&sample(), "T", "A", None);
        assert_eq!(a, render(&sample(), "T", "A", None));
        let keys: Vec<&str> = a.lines().skip(1).take_while(|l| *l != "---").map(|l| l.split(':').next().unwrap()).collect();
        assert_eq!(keys, ["source", "url", "doi", "openalex", "referenced-works", "query", "found", "prompted-by", "suggested"]);
    }

    /// The body after the closing `---` of the frontmatter.
    fn body_of(text: &str) -> &str {
        let end = text[4..].find("---\n").expect("closed frontmatter") + 4 + 4;
        &text[end..]
    }

    #[test]
    fn render_neutralizes_links() {
        let mut meta = sample();
        meta.url = "https://x.org/[[Evil]]".into();
        let text = render(&meta, "See [[Alpha]] ^abc123", "Uses [[Beta|x]] and ![[Gamma]] [[[Triple]]].\nLast line ^zz9\n^solo", None);
        let body = body_of(&text);
        assert!(!body.contains("[["), "{body}");
        assert!(tapestry_vault::links::parse(&text).is_empty(), "{text}");
        for line in body.lines() {
            if let Some(token) = line.split_whitespace().last() {
                if let Some(id) = token.strip_prefix('^') {
                    assert!(!tapestry_vault::blocks::is_valid_id(id), "line still ends in an id: {line:?}");
                }
            }
        }
        assert!(tapestry_vault::blocks::segment(&text).iter().all(|b| b.id.is_none()), "{text}");
        // The words are all still there, and the frontmatter keeps the exact URL.
        assert!(body.contains("Alpha") && body.contains("abc123") && body.contains("zz9") && body.contains("solo"));
        assert_eq!(read(&text).unwrap().url, "https://x.org/[[Evil]]");
        assert!(text.contains("\nurl: \"https://x.org/[[Evil]]\"\n"), "{text}");
    }

    #[test]
    fn render_caps_the_abstract_by_characters() {
        let long: String = "é图".repeat(1500);
        assert_eq!(long.chars().count(), 3000);
        let text = render(&sample(), "Two\nlines\r\ntitle", &long, None);
        let body = body_of(&text);
        let mut lines = body.lines();
        assert_eq!(lines.next(), Some("# Two lines  title"));
        assert_eq!(lines.next(), Some(""));
        let written = lines.next().unwrap();
        assert_eq!(written.chars().count(), ABSTRACT_CAP + 1);
        assert!(written.ends_with('…'));
        assert!(long.starts_with(written.trim_end_matches('…')));
        // An abstract at the cap is written whole.
        let exact: String = "é".repeat(ABSTRACT_CAP);
        let text = render(&sample(), "T", &exact, None);
        assert!(text.contains(&format!("\n{exact}\n\n")) && !text.contains('…'));
    }

    #[test]
    fn prompted_target_splits_on_block_ref() {
        assert_eq!(prompted_target("A/X.md#^g1"), ("A/X.md", Some("g1")));
        assert_eq!(prompted_target("A/X.md"), ("A/X.md", None));
        assert_eq!(prompted_target("A/X.md#^"), ("A/X.md", None));
        assert_eq!(prompted_target(""), ("", None));
    }

    #[test]
    fn read_ignores_unknown_keys_and_non_source_notes() {
        let text = "---\ntags: [ml]\nsource: arxiv\nurl: https://arxiv.org/abs/2310.01234v2\narxiv: 2310.01234v2\nreferenced-works: W9\nfound: \"2026-10-22T00:00:00Z\"\nsuggested: false\nx: 10\nmy-own: keep me\n---\nBody\n";
        let meta = read(text).unwrap();
        assert_eq!(meta.provider, "arxiv");
        assert_eq!(meta.referenced_works, ["W9"]);
        assert!(!meta.suggested);
        assert_eq!(source_key(&meta), "arxiv:2310.01234");
        assert_eq!(read("---\ntitle: plain\n---\nBody\n"), None);
        assert_eq!(read("No frontmatter at all\n"), None);
        assert_eq!(read("---\nsource: [unclosed\n---\n"), None);
        assert_eq!(read("---\nsource: \"\"\n---\n"), None);
    }

    #[test]
    fn a_users_own_source_key_is_not_a_source_card() {
        // Obsidian literature notes often carry `source:`; only research's
        // own markers (a known provider, `found`, a boolean `suggested`) count.
        for text in [
            "---\nsource: \"Some Book\"\nfound: \"x\"\nsuggested: true\n---\nBody\n",
            "---\nsource: https://example.org/paper\nsuggested: true\n---\nBody\n",
            "---\nsource: openalex\nurl: https://openalex.org/W1\n---\nBody\n",
            "---\nsource: openalex\nfound: \"x\"\nsuggested: \"yes\"\n---\nBody\n",
        ] {
            assert_eq!(read(text), None, "{text:?}");
            assert!(!frontmatter::is_source_card(text), "{text:?}");
        }
        let card = "---\nsource: openalex\nfound: \"x\"\nsuggested: true\n---\nBody\n";
        assert!(read(card).is_some() && frontmatter::is_source_card(card));
    }

    #[test]
    fn source_key_prefers_doi_then_openalex_then_arxiv_then_url() {
        let mut m = sample();
        m.doi = Some("https://doi.org/10.1038/NATURE14539".into());
        assert_eq!(source_key(&m), "doi:10.1038/nature14539");
        m.doi = None;
        m.openalex = Some("https://openalex.org/w2919115771".into());
        assert_eq!(source_key(&m), "openalex:W2919115771");
        m.openalex = None;
        m.arxiv = Some("arXiv:2310.01234v3".into());
        assert_eq!(source_key(&m), "arxiv:2310.01234");
        m.arxiv = None;
        m.url = "HTTPS://Example.ORG/Path/?utm_source=x&id=7#frag".into();
        assert_eq!(source_key(&m), "url:https://example.org/Path?id=7");
    }

    #[test]
    fn normalize_url_cases() {
        assert_eq!(normalize_url("https://en.wikipedia.org/wiki/Mycorrhiza/"), "https://en.wikipedia.org/wiki/Mycorrhiza");
        assert_eq!(normalize_url("http://A.com"), "http://a.com");
        assert_eq!(normalize_url("https://a.com/x?fbclid=1&gclid=2"), "https://a.com/x");
        assert_eq!(normalize_url("https://a.com/x?b=2&utm_medium=m&a=1"), "https://a.com/x?b=2&a=1");
        assert_eq!(normalize_url("  https://a.com/x#top "), "https://a.com/x");
        assert_eq!(normalize_arxiv("https://arxiv.org/abs/2310.01234v2"), "2310.01234");
        assert_eq!(normalize_arxiv("hep-th/9901001"), "hep-th/9901001");
        assert_eq!(normalize_arxiv("2310.01234"), "2310.01234");
    }

    #[test]
    fn file_names_are_safe_and_unique() {
        let none = |_: &str| false;
        assert_eq!(file_name("Deep learning: a review", "Topic", &none), "Topic/Deep learning a review.md");
        assert_eq!(file_name("  [[Odd]] #title|^x  ", "", &none), "Odd title x.md");
        assert_eq!(file_name("???", "A/B/", &none), "A/B/Source.md");
        assert_eq!(file_name(".hidden", "", &none), "hidden.md");
        let taken = |rel: &str| rel == "T/Same.md" || rel == "T/Same 2.md";
        assert_eq!(file_name("Same", "T", &taken), "T/Same 3.md");
        let long = "word ".repeat(40);
        let rel = file_name(&long, "", &none);
        assert!(rel.chars().count() <= SLUG_CHARS + 3, "{rel}");
        assert!(!rel.contains(" .md"), "{rel}");
    }
}
