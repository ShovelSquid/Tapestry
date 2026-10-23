mod common;

use common::temp_dir;
use tapestry_research::cache::{TTL_MS, key};
use tapestry_research::{Cache, Hit};

fn hits() -> Vec<Hit> {
    vec![Hit {
        provider: "arxiv".into(),
        title: "Spring embedders".into(),
        url: "https://arxiv.org/abs/1201.3011".into(),
        abstract_text: "Force-directed layouts.".into(),
        doi: None,
        openalex: None,
        arxiv: Some("1201.3011".into()),
        referenced_works: vec![],
    }]
}

#[test]
fn hit_within_a_day_miss_after() {
    let dir = temp_dir("cache");
    let cache = Cache::new(&dir);
    cache.put("arxiv", "graph drawing", 1000, &hits()).unwrap();
    assert_eq!(cache.get("arxiv", "graph drawing", 1000 + TTL_MS - 1), Some(hits()));
    assert_eq!(cache.get("arxiv", "graph drawing", 1000 + TTL_MS), None);
    assert_eq!(cache.get("wikipedia", "graph drawing", 1001), None, "per provider");
}

#[test]
fn survives_a_restart() {
    let dir = temp_dir("cache");
    Cache::new(&dir).put("openalex", "q one", 5, &hits()).unwrap();
    assert_eq!(Cache::new(&dir).get("openalex", "q one", 10), Some(hits()));
}

#[test]
fn query_normalization() {
    assert_eq!(key("arxiv", "Graph  Drawing"), key("arxiv", "drawing graph"));
    assert_ne!(key("arxiv", "graph drawing"), key("openalex", "graph drawing"));
    assert_eq!(key("arxiv", "x").len(), 64);
}

#[test]
fn corrupt_entry_is_a_miss() {
    let dir = temp_dir("cache");
    let cache = Cache::new(&dir);
    cache.put("arxiv", "q", 0, &hits()).unwrap();
    std::fs::write(dir.join(format!("{}.json", key("arxiv", "q"))), "{not json").unwrap();
    assert_eq!(cache.get("arxiv", "q", 1), None);
}
