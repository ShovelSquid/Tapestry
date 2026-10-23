use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use tapestry_research::{CARDS_PER_TRIGGER, Hit, plan_sources};
use tapestry_source_meta as source_meta;
use tapestry_vault::frontmatter;
use tapestry_vault::layout::Rect;
use tapestry_vault::{VaultCmd, VaultIndex, scan};

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// A throwaway vault holding `files`, indexed.
fn vault(files: &[(&str, &str)]) -> (PathBuf, VaultIndex) {
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let root = std::env::temp_dir().join(format!("tapestry-research-place-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    for (rel, text) in files {
        let path = root.join(rel);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
    std::fs::create_dir_all(&root).unwrap();
    let index = VaultIndex::build(&scan(&root).unwrap());
    // The index holds every note's text, so the files can go.
    let _ = std::fs::remove_dir_all(&root);
    (root, index)
}

fn hit(title: &str, doi: Option<&str>, url: &str) -> Hit {
    Hit {
        provider: "openalex".into(),
        title: title.into(),
        url: url.into(),
        abstract_text: format!("About {title}."),
        doi: doi.map(Into::into),
        openalex: None,
        arxiv: None,
        referenced_works: vec!["W1".into()],
    }
}

const PROMPT: &str = "Topic/Notes.md";
const PROMPT_TEXT: &str = "---\nx: 0\ny: 0\n---\nGraph drawing with spring forces.\n";

fn creates(cmds: &[VaultCmd]) -> Vec<(String, String)> {
    cmds.iter()
        .map(|c| match c {
            VaultCmd::CreateNote { rel, body } => (rel.clone(), body.clone()),
            other => panic!("unexpected command {other:?}"),
        })
        .collect()
}

fn rect_of(body: &str) -> Rect {
    let fm = frontmatter::split(body);
    let l = frontmatter::read_layout(&fm);
    Rect { x: l.x.unwrap(), y: l.y.unwrap(), w: l.w.unwrap(), h: l.h.unwrap() }
}

fn five_hits() -> Vec<Hit> {
    (1..=5).map(|i| hit(&format!("Paper {i}"), Some(&format!("10.1/{i}")), &format!("https://x.org/{i}"))).collect()
}

#[test]
fn writes_cards_without_touching_the_prompting_note() {
    let (_root, index) = vault(&[(PROMPT, PROMPT_TEXT)]);
    let cmds = plan_sources(&index, PROMPT, &five_hits(), "graph drawing", "2026-10-22T12:00:00Z", &HashSet::new());
    let made = creates(&cmds);
    assert_eq!(made.len(), CARDS_PER_TRIGGER);
    for (rel, body) in &made {
        assert_ne!(rel, PROMPT);
        assert!(rel.starts_with("Topic/"), "{rel}");
        let meta = source_meta::read(body).expect("a source card");
        assert_eq!(meta.query, "graph drawing");
        assert_eq!(meta.found, "2026-10-22T12:00:00Z");
        assert_eq!(meta.prompted_by, PROMPT);
        assert!(meta.suggested);
        assert_eq!(meta.referenced_works, vec!["W1".to_owned()]);
    }
}

#[test]
fn unknown_prompting_note_gives_nothing() {
    let (_root, index) = vault(&[(PROMPT, PROMPT_TEXT)]);
    assert!(plan_sources(&index, "Nope.md", &five_hits(), "q", "t", &HashSet::new()).is_empty());
}

#[test]
fn skips_present_dismissed_and_repeated_sources() {
    let existing = source_meta::render(
        &source_meta::read(&format!(
            "---\nsource: \"openalex\"\nurl: \"https://x.org/1\"\ndoi: \"10.1/1\"\nfound: \"t\"\nsuggested: true\n---\n"
        ))
        .unwrap(),
        "Paper 1",
        "",
        Some(Rect { x: 900.0, y: 900.0, w: 230.0, h: 150.0 }),
    );
    let (_root, index) = vault(&[(PROMPT, PROMPT_TEXT), ("Elsewhere/Paper 1.md", &existing)]);
    let mut hits = five_hits();
    hits.insert(2, hit("Paper 3 again", Some("10.1/3"), "https://y.org/3"));
    let dismissed: HashSet<String> = ["doi:10.1/2".to_owned()].into();
    let made = creates(&plan_sources(&index, PROMPT, &hits, "q", "t", &dismissed));
    let dois: Vec<String> = made.iter().map(|(_, b)| source_meta::read(b).unwrap().doi.unwrap()).collect();
    assert_eq!(dois, ["10.1/3", "10.1/4", "10.1/5"]);
}

#[test]
fn never_places_over_a_card() {
    let mut files = vec![(PROMPT.to_owned(), PROMPT_TEXT.to_owned())];
    // Fill the cells right of and below the prompting card.
    for (i, (x, y)) in [(260, 0), (260, 180), (0, 180), (520, 0)].iter().enumerate() {
        files.push((format!("Topic/Other {i}.md"), format!("---\nx: {x}\ny: {y}\n---\nBody\n")));
    }
    let refs: Vec<(&str, &str)> = files.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
    let (_root, index) = vault(&refs);
    let made = creates(&plan_sources(&index, PROMPT, &five_hits(), "q", "t", &HashSet::new()));
    let existing: Vec<Rect> = index.notes.values().filter(|n| n.folder == "Topic").map(|n| n.placed).collect();
    let placed: Vec<Rect> = made.iter().map(|(_, b)| rect_of(b)).collect();
    for (i, r) in placed.iter().enumerate() {
        assert!(existing.iter().all(|e| !r.intersects(e)), "card {i} overlaps an existing card: {r:?}");
        assert!(placed[..i].iter().all(|p| !r.intersects(p)), "card {i} overlaps another new card");
    }
}

#[test]
fn file_names_are_unique() {
    let (_root, index) = vault(&[(PROMPT, PROMPT_TEXT), ("Topic/Same.md", "---\nx: 2000\ny: 2000\n---\nx\n")]);
    let hits: Vec<Hit> = (1..=3).map(|i| hit("Same", Some(&format!("10.9/{i}")), "https://z.org")).collect();
    let made = creates(&plan_sources(&index, PROMPT, &hits, "q", "t", &HashSet::new()));
    let names: Vec<&str> = made.iter().map(|(r, _)| r.as_str()).collect();
    assert_eq!(names, ["Topic/Same 2.md", "Topic/Same 3.md", "Topic/Same 4.md"]);
}

#[test]
fn same_inputs_same_commands() {
    let (_root, index) = vault(&[(PROMPT, PROMPT_TEXT), ("Topic/B.md", "---\nx: 260\ny: 0\n---\nb\n")]);
    let a = plan_sources(&index, PROMPT, &five_hits(), "q", "t", &HashSet::new());
    let (_root2, index2) = vault(&[(PROMPT, PROMPT_TEXT), ("Topic/B.md", "---\nx: 260\ny: 0\n---\nb\n")]);
    let b = plan_sources(&index2, PROMPT, &five_hits(), "q", "t", &HashSet::new());
    assert_eq!(a, b);
}

#[test]
fn hostile_provider_text_never_becomes_links_or_ids() {
    let (_root, index) = vault(&[(PROMPT, PROMPT_TEXT), ("Topic/Alpha.md", "---\nx: 2000\ny: 2000\n---\nalpha\n")]);
    let hostile = Hit {
        provider: "openalex".into(),
        title: "See [[Alpha]] ^abc123".into(),
        url: "https://x.org/a".into(),
        abstract_text: "Uses [[Beta|x]] and ![[Gamma]].\nLast line ^zz9".into(),
        doi: None,
        openalex: None,
        arxiv: None,
        referenced_works: Vec::new(),
    };
    let made = creates(&plan_sources(&index, PROMPT, &[hostile], "graph drawing", "2026-10-22T12:00:00Z", &HashSet::new()));
    assert_eq!(made.len(), 1);
    let (rel, body) = &made[0];
    assert!(tapestry_vault::links::parse(body).is_empty(), "{body}");

    // Write the card into a vault beside the prompting note and index it.
    let (_root, index) = vault(&[
        (PROMPT, PROMPT_TEXT),
        ("Topic/Alpha.md", "---\nx: 2000\ny: 2000\n---\nalpha\n"),
        (rel.as_str(), body.as_str()),
    ]);
    let note = index.notes.get(rel.as_str()).expect("the card is indexed");
    assert!(note.blocks.is_empty(), "{:?}", note.blocks);
    assert!(index.links.iter().all(|l| l.source != *rel), "{:?}", index.links);

    let meta = source_meta::read(body).expect("a source card");
    assert_eq!(meta.provider, "openalex");
    assert_eq!(meta.url, "https://x.org/a");
    assert_eq!(meta.query, "graph drawing");
    assert_eq!(meta.found, "2026-10-22T12:00:00Z");
    assert_eq!(meta.prompted_by, PROMPT);
    assert!(meta.suggested);
}

#[test]
fn places_source_cards_at_230_by_240() {
    let (_root, index) = vault(&[(PROMPT, PROMPT_TEXT), ("Topic/Existing.md", "---\nx: 260\ny: 0\n---\nexisting\n")]);
    let made = creates(&plan_sources(&index, PROMPT, &five_hits(), "q", "t", &HashSet::new()));
    assert_eq!(made.len(), CARDS_PER_TRIGGER);
    let existing: Vec<Rect> = index.notes.values().filter(|n| n.folder == "Topic").map(|n| n.placed).collect();
    assert_eq!(existing.len(), 2);
    let placed: Vec<Rect> = made.iter().map(|(_, b)| rect_of(b)).collect();
    for (i, r) in placed.iter().enumerate() {
        assert_eq!((r.w, r.h), (230.0, 240.0), "card {i}: {r:?}");
        assert!(existing.iter().all(|e| !r.intersects(e)), "card {i} overlaps an existing card: {r:?}");
        assert!(placed[..i].iter().all(|p| !r.intersects(p)), "card {i} overlaps another new card");
    }
}
