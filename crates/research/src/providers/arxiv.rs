//! arXiv's Atom API. Its terms allow one request per three seconds.

use std::time::Duration;

use atom_syndication::Feed;
use tapestry_source_meta::{normalize_arxiv, normalize_doi};

use crate::Hit;
use crate::http::{Http, HttpReq, HttpResp};
use crate::provider::{PER_QUERY, Provider, ProviderError, check_status, send, squash};

const URL: &str = "https://export.arxiv.org/api/query";

pub fn request(q: &str) -> HttpReq {
    let phrase = q.replace('"', " ");
    HttpReq::get(URL)
        .query("search_query", &format!("all:\"{}\"", squash(&phrase)))
        .query("start", "0")
        .query("max_results", &PER_QUERY.to_string())
        .query("sortBy", "relevance")
}

pub fn parse(resp: &HttpResp) -> Result<Vec<Hit>, ProviderError> {
    check_status(resp)?;
    if resp.body.trim_start().starts_with("Rate exceeded") {
        return Err(ProviderError::RateLimited { retry_after_s: 3 });
    }
    let feed = Feed::read_from(resp.body.as_bytes()).map_err(|e| ProviderError::Parse(e.to_string()))?;
    let mut hits = Vec::new();
    for entry in feed.entries() {
        if entry.id().contains("/api/errors") || entry.title().as_str() == "Error" {
            let why = entry.summary().map(|s| s.as_str().to_owned()).unwrap_or_default();
            return Err(ProviderError::Parse(format!("arXiv error: {why}")));
        }
        let url = entry
            .links()
            .iter()
            .find(|l| l.rel() == "alternate")
            .map(|l| l.href().to_owned())
            .unwrap_or_else(|| entry.id().to_owned());
        let doi = entry
            .extensions()
            .get("arxiv")
            .and_then(|ext| ext.get("doi"))
            .and_then(|items| items.first())
            .and_then(|e| e.value())
            .map(normalize_doi)
            .filter(|d| !d.is_empty());
        hits.push(Hit {
            provider: "arxiv".into(),
            title: squash(entry.title().as_str()),
            url: url.replacen("http://", "https://", 1),
            abstract_text: squash(entry.summary().map(|s| s.as_str()).unwrap_or_default()),
            doi,
            openalex: None,
            arxiv: Some(normalize_arxiv(entry.id())),
            referenced_works: Vec::new(),
        });
    }
    Ok(hits)
}

pub struct Arxiv;

impl Provider for Arxiv {
    fn name(&self) -> &'static str {
        "arxiv"
    }

    fn min_spacing(&self) -> Duration {
        Duration::from_secs(3)
    }

    fn search(&self, q: &str, http: &dyn Http) -> Result<Vec<Hit>, ProviderError> {
        parse(&send(http, request(q))?)
    }
}

pub fn arxiv() -> Arxiv {
    Arxiv
}
