//! `recall`: progressive disclosure over the vault. Summaries first, then
//! titles, descriptions and link labels of matching notes, then bodies only
//! for the few notes that are wanted.

use std::collections::BTreeSet;

use serde_json::{Value, json};
use tapestry_vault::index::{NoteMeta, VaultIndex};

use crate::note;

pub const MAX_NOTES: usize = 10;
pub const MAX_BODIES: usize = 3;

pub struct Query<'a> {
    pub query: &'a str,
    pub folder: Option<&'a str>,
    /// 1: summaries; 2: also ranked notes; 3: also the best notes' bodies.
    pub depth: u8,
    /// Notes whose full text is wanted, at any depth.
    pub open: Vec<String>,
}

const STOP: [&str; 24] = [
    "a", "an", "and", "are", "as", "at", "be", "by", "for", "from", "how", "in", "is", "it",
    "of", "on", "or", "that", "the", "this", "to", "what", "when", "with",
];

/// Lowercase words, crude plural folding ("ids" → "id"), stopwords dropped.
pub fn words(text: &str) -> BTreeSet<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(|w| {
            let w = w.to_lowercase();
            match w.strip_suffix('s') {
                Some(stem) if stem.len() >= 2 && !stem.ends_with('s') => stem.to_owned(),
                _ => w,
            }
        })
        .filter(|w| !STOP.contains(&w.as_str()))
        .collect()
}

pub fn recall(index: &VaultIndex, q: &Query) -> Value {
    let depth = q.depth.clamp(1, 3);
    let scope = q.folder.map(|f| f.trim_matches('/')).unwrap_or("");
    let in_scope = |rel: &str| scope.is_empty() || rel.starts_with(&format!("{scope}/"));

    let mut summaries = Vec::new();
    let mut summary_rels = BTreeSet::new();
    let entry = note::summary_rel(scope);
    if let Some(meta) = index.notes.get(&entry) {
        summaries.push(summary(meta));
    }
    // Every folder's summary is an entry point, whether or not it is in scope.
    for folder in index.folders.keys() {
        summary_rels.insert(note::summary_rel(folder));
    }
    summary_rels.insert(note::summary_rel(""));
    for folder in index.folders.keys() {
        let parent = note::folder_of(folder);
        if parent == scope && folder != scope {
            if let Some(meta) = index.notes.get(&note::summary_rel(folder)) {
                summaries.push(summary(meta));
            }
        }
    }

    let mut out = json!({"depth": depth, "summaries": summaries});
    let mut ranked = Vec::new();
    if depth >= 2 {
        let wanted = words(q.query);
        ranked = index
            .notes
            .values()
            .filter(|m| in_scope(&m.rel) && !summary_rels.contains(&m.rel))
            .map(|m| (score(index, m, &wanted), m))
            .filter(|(s, _)| *s > 0.0)
            .collect::<Vec<_>>();
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0).then_with(|| a.1.rel.cmp(&b.1.rel)));
        ranked.truncate(MAX_NOTES);
        out["notes"] = ranked.iter().map(|(s, m)| card(index, m, *s)).collect();
    }

    let mut bodies: Vec<&NoteMeta> = Vec::new();
    if depth >= 3 {
        bodies.extend(ranked.iter().take(MAX_BODIES).map(|(_, m)| *m));
    }
    let mut missing = Vec::new();
    for rel in &q.open {
        match index.notes.get(rel) {
            Some(m) if !bodies.iter().any(|b| b.rel == m.rel) => bodies.push(m),
            Some(_) => {}
            None => missing.push(rel.clone()),
        }
    }
    if !bodies.is_empty() || depth >= 3 {
        out["bodies"] = bodies
            .iter()
            .map(|m| json!({"rel": m.rel, "hash": m.hash.to_string(), "text": &*m.text}))
            .collect();
    }
    if !missing.is_empty() {
        out["missing"] = json!(missing);
    }
    out
}

/// Title words count most, then the description, then link labels and the
/// folder name; body words only break ties.
fn score(index: &VaultIndex, m: &NoteMeta, wanted: &BTreeSet<String>) -> f64 {
    if wanted.is_empty() {
        return 0.0;
    }
    let title = words(&m.title);
    let description = words(&note::description(&m.text).unwrap_or_default());
    let labels: BTreeSet<String> = index
        .outlinks(&m.rel)
        .iter()
        .chain(index.backlinks(&m.rel).iter())
        .filter_map(|l| l.description.as_deref())
        .flat_map(words)
        .collect();
    let folder = words(note::folder_of(&m.rel));
    let body = words(&m.text[m.body_start..]);
    wanted
        .iter()
        .map(|w| {
            if title.contains(w) {
                3.0
            } else if description.contains(w) {
                2.0
            } else if labels.contains(w) || folder.contains(w) {
                1.0
            } else if body.contains(w) {
                0.25
            } else {
                0.0
            }
        })
        .sum()
}

fn summary(m: &NoteMeta) -> Value {
    json!({
        "rel": m.rel,
        "title": m.title,
        "description": note::description(&m.text),
        "hash": m.hash.to_string(),
        "body": m.text[m.body_start..].trim(),
    })
}

fn card(index: &VaultIndex, m: &NoteMeta, score: f64) -> Value {
    let links: Vec<Value> = index
        .outlinks(&m.rel)
        .iter()
        .map(|l| json!({"to": l.target.target().unwrap_or(&l.path), "description": l.description}))
        .collect();
    json!({
        "rel": m.rel,
        "title": m.title,
        "description": note::description(&m.text),
        "links": links,
        "score": score,
    })
}
