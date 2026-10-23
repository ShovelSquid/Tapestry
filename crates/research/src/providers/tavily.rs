//! Tavily web search, only when the user has set `TAVILY_API_KEY`.

use std::time::Duration;

use serde::Deserialize;

use crate::Hit;
use crate::http::{Http, HttpBody, HttpReq, HttpResp, Method};
use crate::provider::{PER_QUERY, Provider, ProviderError, check_status, send, squash};

const URL: &str = "https://api.tavily.com/search";

pub fn request(q: &str, key: &str) -> HttpReq {
    let body = serde_json::json!({
        "query": q,
        "search_depth": "basic",
        "max_results": PER_QUERY,
        "include_answer": false,
    });
    HttpReq {
        method: Method::Post,
        url: URL.to_owned(),
        query: Vec::new(),
        headers: vec![("Authorization".to_owned(), format!("Bearer {key}"))],
        body: Some(HttpBody::Json(body.to_string())),
    }
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Answer {
    results: Vec<Result1>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
struct Result1 {
    title: String,
    url: String,
    content: String,
}

pub fn parse(resp: &HttpResp) -> Result<Vec<Hit>, ProviderError> {
    if matches!(resp.status, 432 | 433) {
        return Err(ProviderError::Exhausted);
    }
    check_status(resp)?;
    let answer: Answer = serde_json::from_str(&resp.body).map_err(|e| ProviderError::Parse(e.to_string()))?;
    Ok(answer
        .results
        .into_iter()
        .filter(|r| !r.url.is_empty())
        .map(|r| Hit {
            provider: "tavily".into(),
            title: squash(&r.title),
            url: r.url,
            abstract_text: squash(&r.content),
            doi: None,
            openalex: None,
            arxiv: None,
            referenced_works: Vec::new(),
        })
        .collect())
}

pub struct Tavily {
    key: String,
}

impl Provider for Tavily {
    fn name(&self) -> &'static str {
        "tavily"
    }

    fn min_spacing(&self) -> Duration {
        Duration::from_secs(1)
    }

    fn search(&self, q: &str, http: &dyn Http) -> Result<Vec<Hit>, ProviderError> {
        parse(&send(http, request(q, &self.key))?)
    }
}

pub fn tavily(key: String) -> Tavily {
    Tavily { key }
}
