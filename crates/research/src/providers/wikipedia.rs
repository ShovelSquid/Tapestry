//! Wikipedia's Action API: titles, plain-text intros and URLs in one call.

use std::time::Duration;

use serde::Deserialize;

use crate::Hit;
use crate::http::{Http, HttpReq, HttpResp};
use crate::provider::{PER_QUERY, Provider, ProviderError, check_status, send, squash};

const URL: &str = "https://en.wikipedia.org/w/api.php";

pub fn request(q: &str) -> HttpReq {
    HttpReq::get(URL)
        .query("action", "query")
        .query("format", "json")
        .query("formatversion", "2")
        .query("generator", "search")
        .query("gsrsearch", q)
        .query("gsrlimit", &PER_QUERY.to_string())
        .query("prop", "extracts|info")
        .query("exintro", "1")
        .query("explaintext", "1")
        .query("exlimit", "max")
        .query("inprop", "url")
        .query("redirects", "1")
        .query("maxlag", "5")
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Answer {
    query: Option<Pages>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Pages {
    pages: Vec<Page>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Page {
    title: String,
    index: usize,
    extract: String,
    fullurl: String,
}

pub fn parse(resp: &HttpResp) -> Result<Vec<Hit>, ProviderError> {
    check_status(resp)?;
    let answer: Answer = serde_json::from_str(&resp.body).map_err(|e| ProviderError::Parse(e.to_string()))?;
    let mut pages = answer.query.map(|q| q.pages).unwrap_or_default();
    pages.sort_by_key(|p| p.index);
    Ok(pages
        .into_iter()
        .filter(|p| !p.fullurl.is_empty())
        .map(|p| Hit {
            provider: "wikipedia".into(),
            title: p.title,
            url: p.fullurl,
            abstract_text: squash(&p.extract),
            doi: None,
            openalex: None,
            arxiv: None,
            referenced_works: Vec::new(),
        })
        .collect())
}

pub struct Wikipedia;

impl Provider for Wikipedia {
    fn name(&self) -> &'static str {
        "wikipedia"
    }

    fn min_spacing(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn search(&self, q: &str, http: &dyn Http) -> Result<Vec<Hit>, ProviderError> {
        parse(&send(http, request(q))?)
    }
}

pub fn wikipedia() -> Wikipedia {
    Wikipedia
}
