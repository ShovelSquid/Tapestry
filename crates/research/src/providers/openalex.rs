//! OpenAlex works search. Keyless calls share a per-IP daily budget, so
//! every response's `x-ratelimit-*` headers are read.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::Duration;

use serde::Deserialize;
use tapestry_source_meta::{normalize_doi, normalize_openalex};

use crate::Hit;
use crate::http::{Http, HttpReq, HttpResp};
use crate::provider::{PER_QUERY, Provider, ProviderError, check_status, retry_after, send, squash};

const URL: &str = "https://api.openalex.org/works";
const SELECT: &str = "id,doi,title,display_name,publication_year,referenced_works,abstract_inverted_index,primary_location";
/// A `search=` call costs this many credits.
pub const SEARCH_COST: u64 = 10;

pub fn request(q: &str, key: Option<&str>) -> HttpReq {
    let mut req = HttpReq::get(URL)
        .query("search", q)
        .query("per_page", &PER_QUERY.to_string())
        .query("select", SELECT);
    if let Some(key) = key {
        req = req.query("api_key", key);
    }
    req
}

/// Credits left, from `x-ratelimit-remaining`.
pub fn remaining(resp: &HttpResp) -> Option<u64> {
    resp.header("x-ratelimit-remaining").and_then(|v| v.parse().ok())
}

pub fn parse(resp: &HttpResp) -> Result<Vec<Hit>, ProviderError> {
    if resp.status == 429 {
        return Err(match remaining(resp) {
            Some(r) if r < SEARCH_COST => ProviderError::Exhausted,
            _ => ProviderError::RateLimited {
                retry_after_s: retry_after(resp).unwrap_or(1),
            },
        });
    }
    check_status(resp)?;
    let page: Page = serde_json::from_str(&resp.body).map_err(|e| ProviderError::Parse(e.to_string()))?;
    Ok(page.results.into_iter().map(Work::into_hit).collect())
}

#[derive(Deserialize)]
struct Page {
    #[serde(default)]
    results: Vec<Work>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Work {
    id: Option<String>,
    doi: Option<String>,
    title: Option<String>,
    display_name: Option<String>,
    referenced_works: Option<Vec<String>>,
    abstract_inverted_index: Option<BTreeMap<String, Vec<usize>>>,
    primary_location: Option<Location>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Location {
    landing_page_url: Option<String>,
}

impl Work {
    fn into_hit(self) -> Hit {
        let doi = self.doi.as_deref().map(normalize_doi).filter(|d| !d.is_empty());
        let openalex = self.id.as_deref().map(normalize_openalex).filter(|d| !d.is_empty());
        let url = match (&doi, self.primary_location.and_then(|l| l.landing_page_url), &self.id) {
            (Some(doi), _, _) => format!("https://doi.org/{doi}"),
            (None, Some(landing), _) => landing,
            (None, None, Some(id)) => id.clone(),
            (None, None, None) => String::new(),
        };
        Hit {
            provider: "openalex".into(),
            title: squash(&self.display_name.or(self.title).unwrap_or_default()),
            url,
            abstract_text: self.abstract_inverted_index.map(|ix| invert(&ix)).unwrap_or_default(),
            doi,
            openalex,
            arxiv: None,
            referenced_works: self
                .referenced_works
                .unwrap_or_default()
                .iter()
                .map(|w| normalize_openalex(w))
                .collect(),
        }
    }
}

/// `{word: [positions]}` back to the text, words in position order.
pub fn invert(index: &BTreeMap<String, Vec<usize>>) -> String {
    let mut slots: Vec<(usize, &str)> = index
        .iter()
        .flat_map(|(word, positions)| positions.iter().map(move |p| (*p, word.as_str())))
        .collect();
    slots.sort();
    slots.into_iter().map(|(_, w)| w).collect::<Vec<_>>().join(" ")
}

pub struct OpenAlex {
    key: Option<String>,
    /// Set after a response; `None` until the first.
    last: Mutex<Last>,
}

#[derive(Default)]
struct Last {
    remaining: Option<u64>,
    reset_s: Option<u64>,
}

impl Provider for OpenAlex {
    fn name(&self) -> &'static str {
        "openalex"
    }

    fn min_spacing(&self) -> Duration {
        Duration::from_millis(200)
    }

    /// Fewer credits left than a search costs: `Exhausted` without asking,
    /// once, so the worker parks OpenAlex until `reset_after_s`.
    fn search(&self, q: &str, http: &dyn Http) -> Result<Vec<Hit>, ProviderError> {
        {
            let mut last = self.last.lock().unwrap();
            if last.remaining.is_some_and(|r| r < SEARCH_COST) {
                last.remaining = None;
                return Err(ProviderError::Exhausted);
            }
        }
        let resp = send(http, request(q, self.key.as_deref()))?;
        {
            let mut last = self.last.lock().unwrap();
            last.remaining = remaining(&resp);
            last.reset_s = resp.header("x-ratelimit-reset").and_then(|v| v.parse().ok()).or(last.reset_s);
        }
        parse(&resp)
    }

    fn reset_after_s(&self) -> Option<u64> {
        self.last.lock().unwrap().reset_s
    }
}

/// OpenAlex, with the user's free key when there is one.
pub fn openalex(key: Option<String>) -> OpenAlex {
    OpenAlex {
        key,
        last: Mutex::new(Last::default()),
    }
}
