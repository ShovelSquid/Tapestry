//! Real network calls, one per keyless provider. Ignored by default; run
//! with `cargo test -p tapestry-research --test live -- --ignored`.

use std::time::Duration;

use tapestry_research::{Provider, ProviderError, UreqHttp, arxiv, duckduckgo, openalex, wikipedia};

#[test]
#[ignore = "network"]
fn keyless_providers_answer() {
    let http = UreqHttp::new();
    let providers: Vec<Box<dyn Provider>> =
        vec![Box::new(openalex(None)), Box::new(arxiv()), Box::new(wikipedia()), Box::new(duckduckgo())];
    for p in providers {
        let result = p.search("force directed graph drawing", &http);
        println!("{}: {:?}", p.name(), result.as_ref().map(|h| h.len()));
        match (p.name(), result) {
            (_, Ok(hits)) => assert!(!hits.is_empty(), "{} gave no hits", p.name()),
            ("duckduckgo", Err(ProviderError::Blocked)) => {}
            (name, Err(e)) => panic!("{name}: {e:?}"),
        }
        std::thread::sleep(Duration::from_secs(1));
    }
}
