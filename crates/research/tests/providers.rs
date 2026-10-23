mod common;

use common::{FakeHttp, fixture, recorded, resp};
use tapestry_research::providers::{arxiv, duckduckgo, openalex, tavily, wikipedia};
use tapestry_research::{HttpBody, Method, Provider, ProviderError};

// OpenAlex

#[test]
fn openalex_recorded_response() {
    let hits = openalex::parse(&recorded("openalex.json")).unwrap();
    assert_eq!(hits.len(), 5);
    let first = &hits[0];
    assert_eq!(first.provider, "openalex");
    assert_eq!(first.openalex.as_deref(), Some("W2059985735"));
    assert_eq!(first.doi.as_deref(), Some("10.1007/3-540-44541-2_17"));
    assert_eq!(first.url, "https://doi.org/10.1007/3-540-44541-2_17");
    assert_eq!(first.referenced_works.len(), 19);
    assert!(first.referenced_works.iter().all(|w| w.starts_with('W') && !w.contains('/')));
    // Null abstract → empty; present one rebuilt in word order.
    assert_eq!(first.abstract_text, "");
    assert!(!hits[1].abstract_text.is_empty());
    // No DOI → landing page or OpenAlex id, never empty.
    assert!(hits[2].doi.is_none());
    assert!(!hits[2].url.is_empty());
}

#[test]
fn openalex_abstract_inversion() {
    let body = r#"{"results":[{"id":"https://openalex.org/W1","title":"T",
        "abstract_inverted_index":{"graphs":[1,4],"Drawing":[0],"is":[2],"hard;":[3]}}]}"#;
    let hits = openalex::parse(&resp(200, &[], body)).unwrap();
    assert_eq!(hits[0].abstract_text, "Drawing graphs is hard; graphs");
    assert_eq!(hits[0].url, "https://openalex.org/W1");
}

#[test]
fn openalex_limits() {
    assert_eq!(
        openalex::parse(&resp(429, &[("x-ratelimit-remaining", "0")], "")),
        Err(ProviderError::Exhausted)
    );
    assert_eq!(
        openalex::parse(&resp(429, &[("Retry-After", "2")], "")),
        Err(ProviderError::RateLimited { retry_after_s: 2 })
    );
    // A last good answer with too few credits left still returns its hits;
    // the next search is refused without a request.
    let mut low = recorded("openalex.json");
    low.headers.retain(|(k, _)| k != "x-ratelimit-remaining");
    low.headers.push(("x-ratelimit-remaining".into(), "5".into()));
    let http = FakeHttp::new(vec![Ok(low)]);
    let p = openalex::openalex(None);
    assert_eq!(p.search("graph drawing", &http).unwrap().len(), 5);
    assert_eq!(p.reset_after_s(), Some(86047));
    assert_eq!(p.search("graph drawing", &http), Err(ProviderError::Exhausted));
    assert_eq!(http.calls(), 1);
    assert!(p.search("graph drawing", &http).is_ok(), "asks again once the worker retries");
}

#[test]
fn openalex_request() {
    let req = openalex::request("graph drawing", None);
    assert_eq!(req.method, Method::Get);
    assert_eq!(req.url, "https://api.openalex.org/works");
    assert_eq!(req.param("search"), Some("graph drawing"));
    assert_eq!(req.param("per_page"), Some("5"));
    assert!(req.param("select").unwrap().contains("abstract_inverted_index"));
    assert!(req.param("api_key").is_none());
    assert_eq!(openalex::request("q", Some("k1")).param("api_key"), Some("k1"));
}

// arXiv

#[test]
fn arxiv_recorded_response() {
    let hits = arxiv::parse(&recorded("arxiv.xml")).unwrap();
    assert_eq!(hits.len(), 3);
    assert_eq!(hits[0].arxiv.as_deref(), Some("2108.07441"));
    assert_eq!(hits[1].arxiv.as_deref(), Some("2008.07764"), "version suffix dropped");
    assert!(hits[0].url.starts_with("https://arxiv.org/abs/2108.07441"), "{}", hits[0].url);
    assert!(!hits[0].title.is_empty() && !hits[0].title.contains('\n'));
    assert!(hits[0].abstract_text.len() > 50);
    assert!(hits[0].doi.is_none());
}

#[test]
fn arxiv_doi_from_namespace() {
    let body = fixture("arxiv.xml").replacen(
        "</entry>",
        "<arxiv:doi xmlns:arxiv=\"http://arxiv.org/schemas/atom\">10.1000/ABC.1</arxiv:doi></entry>",
        1,
    );
    let hits = arxiv::parse(&resp(200, &[], &body)).unwrap();
    assert_eq!(hits[0].doi.as_deref(), Some("10.1000/abc.1"));
}

#[test]
fn arxiv_errors() {
    assert!(matches!(arxiv::parse(&recorded("arxiv_error.xml")), Err(ProviderError::Parse(_))));
    assert_eq!(
        arxiv::parse(&resp(200, &[], "Rate exceeded.")),
        Err(ProviderError::RateLimited { retry_after_s: 3 })
    );
    assert!(matches!(arxiv::parse(&resp(503, &[], "")), Err(ProviderError::RateLimited { .. })));
}

#[test]
fn arxiv_request() {
    let req = arxiv::request("graph \"drawing\"");
    assert_eq!(req.url, "https://export.arxiv.org/api/query");
    assert_eq!(req.param("search_query"), Some("all:\"graph drawing\""));
    assert_eq!(req.param("max_results"), Some("5"));
}

// Wikipedia

#[test]
fn wikipedia_recorded_response() {
    let hits = wikipedia::parse(&recorded("wikipedia.json")).unwrap();
    assert_eq!(hits.len(), 3);
    assert!(hits.iter().any(|h| h.title == "Graph drawing"));
    for h in &hits {
        assert!(h.url.starts_with("https://en.wikipedia.org/wiki/"), "{}", h.url);
        assert!(!h.abstract_text.is_empty());
    }
    assert!(wikipedia::parse(&resp(200, &[], r#"{"batchcomplete":true}"#)).unwrap().is_empty());
}

#[test]
fn wikipedia_request() {
    let req = wikipedia::request("graph drawing");
    assert_eq!(req.param("gsrsearch"), Some("graph drawing"));
    assert_eq!(req.param("prop"), Some("extracts|info"));
    assert_eq!(req.param("explaintext"), Some("1"));
}

// Tavily

#[test]
fn tavily_response_and_limits() {
    let hits = tavily::parse(&recorded("tavily.json")).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[1].url, "https://arxiv.org/abs/1201.3011");
    assert!(hits[0].abstract_text.starts_with("Force-directed"));
    for status in [432, 433] {
        assert_eq!(tavily::parse(&resp(status, &[], "{}")), Err(ProviderError::Exhausted));
    }
    assert_eq!(
        tavily::parse(&resp(429, &[("Retry-After", "7")], "")),
        Err(ProviderError::RateLimited { retry_after_s: 7 })
    );
}

#[test]
fn tavily_request() {
    let req = tavily::request("graph drawing", "tvly-k");
    assert_eq!(req.method, Method::Post);
    assert_eq!(req.url, "https://api.tavily.com/search");
    assert!(req.headers.contains(&("Authorization".into(), "Bearer tvly-k".into())));
    let Some(HttpBody::Json(json)) = &req.body else { panic!("json body") };
    let v: serde_json::Value = serde_json::from_str(json).unwrap();
    assert_eq!(v["search_depth"], "basic");
    assert_eq!(v["include_answer"], false);
    assert_eq!(v["max_results"], 5);
}

// DuckDuckGo

#[test]
fn ddg_direct_and_uddg_hrefs() {
    let hits = duckduckgo::parse(&recorded("ddg.html")).unwrap();
    assert_eq!(hits.len(), 2);
    assert_eq!(hits[0].url, "https://en.wikipedia.org/wiki/Force-directed_graph_drawing");
    assert_eq!(hits[0].title, "Force-directed graph drawing - Wikipedia");
    assert!(hits[0].abstract_text.contains("graph drawing algorithms"));
    let hits = duckduckgo::parse(&recorded("ddg_uddg.html")).unwrap();
    assert_eq!(hits[0].url, "https://www.example.org/graphs?q=force&page=2");
    assert_eq!(hits[0].title, "Graphs & forces");
}

#[test]
fn ddg_blocked() {
    assert_eq!(duckduckgo::parse(&resp(202, &[], &fixture("ddg_anomaly.html"))), Err(ProviderError::Blocked));
    assert_eq!(duckduckgo::parse(&recorded("ddg_anomaly.html")), Err(ProviderError::Blocked));
    assert_eq!(duckduckgo::parse(&recorded("ddg_empty.html")), Err(ProviderError::Blocked));
}

#[test]
fn ddg_request() {
    let req = duckduckgo::request("graph drawing");
    assert_eq!(req.method, Method::Post);
    assert_eq!(req.url, "https://html.duckduckgo.com/html/");
    assert_eq!(req.body, Some(HttpBody::Form(vec![("q".into(), "graph drawing".into())])));
}

// Shared

#[test]
fn spacing_and_names() {
    use std::time::Duration;
    let cases: Vec<(Box<dyn Provider>, &str, u64)> = vec![
        (Box::new(openalex::openalex(None)), "openalex", 200),
        (Box::new(arxiv::arxiv()), "arxiv", 3000),
        (Box::new(wikipedia::wikipedia()), "wikipedia", 1000),
        (Box::new(tavily::tavily("k".into())), "tavily", 1000),
        (Box::new(duckduckgo::duckduckgo()), "duckduckgo", 3000),
    ];
    for (p, name, ms) in cases {
        assert_eq!(p.name(), name);
        assert_eq!(p.min_spacing(), Duration::from_millis(ms), "{name}");
    }
}

#[test]
fn transport_failure_is_network() {
    let http = FakeHttp::new(vec![Err("timed out".into())]);
    assert_eq!(wikipedia::wikipedia().search("q", &http), Err(ProviderError::Network("timed out".into())));
}
