use std::sync::Arc;

use tapestry_embed::{Embed, HashEmbed};
use tapestry_research::{Deriver, QueryConfig, keywords};

const GRAPHS: &str = "Force directed graph drawing places graph nodes with spring forces. \
    Graph layout algorithms balance spring forces against node repulsion.";
const GRAPHS_MORE: &str = "Force directed graph drawing places graph nodes with spring forces. \
    Graph layout algorithms balance spring forces against node repulsion. \
    Spring forces pull linked graph nodes together in the layout.";
const BEES: &str = "Honeybee colonies forage nectar from flowering meadows. \
    Worker bees dance to share nectar locations with the colony hive.";

fn deriver() -> Deriver {
    Deriver::new(QueryConfig::default(), Arc::new(HashEmbed { dims: 64 }))
}

#[test]
fn idle_pause_after_new_topic_yields_one_query() {
    let mut d = deriver();
    assert!(d.observe("Notes/a.md", GRAPHS, 0).is_none());
    assert!(d.tick(2499).is_none());
    let q = d.tick(2500).expect("query after the idle pause");
    assert_eq!(q.prompting_rel, "Notes/a.md");
    assert!(q.text.contains("graph"), "{}", q.text);
    assert!(q.topic.is_some());
    assert!(d.tick(10_000).is_none(), "only one query per pause");
}

#[test]
fn same_topic_continued_yields_none() {
    let mut d = deriver();
    d.observe("a.md", GRAPHS, 0);
    assert!(d.tick(3000).is_some());
    d.observe("a.md", GRAPHS_MORE, 4000);
    assert!(d.tick(7000).is_none());
}

#[test]
fn topic_change_after_idle_yields_exactly_one_query() {
    let mut d = deriver();
    d.observe("a.md", GRAPHS, 0);
    assert!(d.tick(3000).is_some());
    d.observe("a.md", BEES, 4000);
    let q = d.tick(6500).expect("new topic");
    assert!(q.text.contains("nectar"), "{}", q.text);
    assert!(d.tick(9000).is_none());
}

#[test]
fn edits_push_the_deadline() {
    let mut d = deriver();
    d.observe("a.md", GRAPHS, 0);
    d.observe("a.md", GRAPHS, 2000);
    assert!(d.tick(2600).is_none());
    assert_eq!(d.next_deadline(), Some(4500));
    assert!(d.tick(4500).is_some());
    assert_eq!(d.next_deadline(), None);
}

#[test]
fn observe_can_return_another_notes_query() {
    let mut d = deriver();
    d.observe("a.md", GRAPHS, 0);
    let q = d.observe("b.md", BEES, 3000).expect("a.md is idle");
    assert_eq!(q.prompting_rel, "a.md");
    assert_eq!(d.tick(5500).unwrap().prompting_rel, "b.md");
}

#[test]
fn notes_keep_separate_topics() {
    let mut d = deriver();
    d.observe("a.md", GRAPHS, 0);
    assert!(d.tick(3000).is_some());
    // The same topic in a second note is still that note's first query.
    d.observe("b.md", GRAPHS, 3000);
    assert_eq!(d.tick(6000).unwrap().prompting_rel, "b.md");
}

#[test]
fn source_cards_are_never_researched() {
    let card = format!(
        "---\nsource: \"openalex\"\nurl: \"https://x.org\"\nfound: \"2026-10-22T00:00:00Z\"\nsuggested: true\n---\n# T\n\n{GRAPHS}\n"
    );
    let mut d = deriver();
    assert!(d.observe("card.md", &card, 0).is_none());
    assert!(d.tick(10_000).is_none());
}

#[test]
fn frontmatter_and_short_bodies() {
    let mut d = deriver();
    let fm = "---\nx: 10\ny: 20\ntags: [zebra, quokka, narwhal]\n---\n";
    d.observe("a.md", &format!("{fm}{GRAPHS}"), 0);
    let q = d.tick(3000).unwrap();
    for w in ["zebra", "quokka", "narwhal"] {
        assert!(!q.text.contains(w), "frontmatter leaked: {}", q.text);
    }
    d.observe("b.md", "Short note.", 0);
    d.observe("c.md", "", 0);
    assert!(d.tick(10_000).is_none());
}

struct NoEmbed;
impl Embed for NoEmbed {
    fn embed(&self, _: &str) -> Option<Vec<f32>> {
        None
    }
    fn dims(&self) -> usize {
        1
    }
}

#[test]
fn keyword_fallback_without_embeddings() {
    let mut d = Deriver::new(QueryConfig::default(), Arc::new(NoEmbed));
    d.observe("a.md", GRAPHS, 0);
    let q = d.tick(3000).unwrap();
    assert!(q.topic.is_none());
    d.observe("a.md", GRAPHS_MORE, 4000);
    assert!(d.tick(7000).is_none());
    d.observe("a.md", BEES, 8000);
    assert!(d.tick(11_000).is_some());
}

#[test]
fn keywords_rank_and_filter() {
    let k = keywords("The graph and the graph; a node, the NODE, an edge. 2024 https", 6);
    assert_eq!(k[..2], ["graph".to_owned(), "node".to_owned()]);
    assert!(!k.iter().any(|w| w == "the" || w == "and" || w == "2024"));
    let urls = "see https://example.com/graph [[Note|desc]] ^blockid alpha beta gamma";
    let mut d = deriver();
    d.observe("a.md", urls, 0);
    let q = d.tick(3000).unwrap();
    assert!(!q.text.contains("example") && !q.text.contains("blockid"), "{}", q.text);
}

#[test]
fn short_or_empty_bodies_never_search() {
    let mut d = deriver();
    d.observe("empty.md", "", 0);
    d.observe("blank.md", "   \n\t", 0);
    d.observe("word.md", "Graphs.", 0);
    d.observe("fm.md", "---\nx: 10\ny: 20\ntags: [graph, drawing, spring, forces, layout]\n---\n", 0);
    assert!(d.tick(2500).is_none());
    assert!(d.tick(10_000).is_none());
    assert_eq!(d.next_deadline(), None);
}
