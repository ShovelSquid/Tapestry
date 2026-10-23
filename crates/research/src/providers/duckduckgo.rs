//! DuckDuckGo's HTML page: the last resort, undocumented and fragile, so a
//! challenge page or an empty page reads as `Blocked`.

use std::time::Duration;

use scraper::{Html, Selector};

use crate::Hit;
use crate::http::{Http, HttpBody, HttpReq, HttpResp, Method};
use crate::provider::{PER_QUERY, Provider, ProviderError, check_status, send, squash};

const URL: &str = "https://html.duckduckgo.com/html/";

pub fn request(q: &str) -> HttpReq {
    HttpReq {
        method: Method::Post,
        url: URL.to_owned(),
        query: Vec::new(),
        headers: Vec::new(),
        body: Some(HttpBody::Form(vec![("q".to_owned(), q.to_owned())])),
    }
}

pub fn parse(resp: &HttpResp) -> Result<Vec<Hit>, ProviderError> {
    if resp.status == 202 {
        return Err(ProviderError::Blocked);
    }
    check_status(resp)?;
    let doc = Html::parse_document(&resp.body);
    let result = Selector::parse("div.result").expect("static selector");
    let title = Selector::parse("a.result__a").expect("static selector");
    let snippet = Selector::parse("a.result__snippet, .result__snippet").expect("static selector");
    let mut hits = Vec::new();
    for node in doc.select(&result) {
        let Some(a) = node.select(&title).next() else { continue };
        let Some(href) = a.value().attr("href") else { continue };
        let url = target(href);
        if url.is_empty() {
            continue;
        }
        let text = node.select(&snippet).next().map(|s| s.text().collect::<String>()).unwrap_or_default();
        hits.push(Hit {
            provider: "duckduckgo".into(),
            title: squash(&a.text().collect::<String>()),
            url,
            abstract_text: squash(&text),
            doi: None,
            openalex: None,
            arxiv: None,
            referenced_works: Vec::new(),
        });
        if hits.len() >= PER_QUERY {
            break;
        }
    }
    if hits.is_empty() {
        return Err(ProviderError::Blocked);
    }
    Ok(hits)
}

/// The real URL behind a result link: direct, or the `uddg=` parameter of a
/// `//duckduckgo.com/l/?uddg=...` redirect.
pub fn target(href: &str) -> String {
    if let Some(start) = href.find("uddg=") {
        let rest = &href[start + 5..];
        let value = rest.split('&').next().unwrap_or(rest);
        return percent_decode(value);
    }
    if href.starts_with("//") {
        return format!("https:{href}");
    }
    href.to_owned()
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        let hex = bytes.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
        match (bytes[i], hex.and_then(|h| u8::from_str_radix(h, 16).ok())) {
            (b'%', Some(b)) => {
                out.push(b);
                i += 3;
            }
            (b, _) => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub struct DuckDuckGo;

impl Provider for DuckDuckGo {
    fn name(&self) -> &'static str {
        "duckduckgo"
    }

    fn min_spacing(&self) -> Duration {
        Duration::from_secs(3)
    }

    fn search(&self, q: &str, http: &dyn Http) -> Result<Vec<Hit>, ProviderError> {
        parse(&send(http, request(q))?)
    }
}

pub fn duckduckgo() -> DuckDuckGo {
    DuckDuckGo
}
