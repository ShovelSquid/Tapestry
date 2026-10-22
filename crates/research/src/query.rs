//! Turning typing into search queries (RSRCH-01): keywords for the query
//! text, an embedding for the topic, and a query only when the writer has
//! paused and the topic has moved since the last search from that note.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use tapestry_embed::{Embed, cosine};
use tapestry_vault::frontmatter;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct QueryConfig {
    /// How long the note must go without an edit before it can trigger.
    pub idle_ms: u64,
    /// A topic counts as new when its cosine to the last searched topic is
    /// below this.
    pub shift_threshold: f32,
    /// Keywords kept in a query.
    pub max_terms: usize,
}

impl Default for QueryConfig {
    fn default() -> Self {
        QueryConfig {
            idle_ms: 2500,
            shift_threshold: 0.75,
            max_terms: 6,
        }
    }
}

/// A search to run, prompted by one note.
#[derive(Debug, Clone, PartialEq)]
pub struct Query {
    /// Keywords joined by spaces.
    pub text: String,
    /// Vault-relative path of the note that prompted it.
    pub prompting_rel: String,
    /// The note's topic vector, `None` when the embedder was unavailable.
    pub topic: Option<Vec<f32>>,
}

/// Fewer keywords than this and a note says too little to search for.
const MIN_TERMS: usize = 3;

/// Without embeddings, a topic is new when the keyword sets' Jaccard
/// similarity falls below this.
const JACCARD_SHIFT: f32 = 0.5;

#[derive(Debug, Default)]
struct Track {
    body: String,
    last_edit_ms: i64,
    pending: bool,
    /// What the last query from this note was about.
    topic: Option<Vec<f32>>,
    terms: Vec<String>,
    searched: bool,
}

/// Remembers, per note, what was last searched for and when it was last
/// edited.
pub struct Deriver {
    cfg: QueryConfig,
    embed: Arc<dyn Embed>,
    notes: BTreeMap<String, Track>,
}

impl Deriver {
    pub fn new(cfg: QueryConfig, embed: Arc<dyn Embed>) -> Self {
        Deriver {
            cfg,
            embed,
            notes: BTreeMap::new(),
        }
    }

    /// Records an edit of `rel` (its whole text, frontmatter allowed), then
    /// returns a query from any note that has been idle long enough. Source
    /// cards are never researched.
    pub fn observe(&mut self, rel: &str, body: &str, now_ms: i64) -> Option<Query> {
        if tapestry_source_meta::read(body).is_some() {
            self.notes.remove(rel);
        } else {
            let track = self.notes.entry(rel.to_owned()).or_default();
            track.body = body.to_owned();
            track.last_edit_ms = now_ms;
            track.pending = true;
        }
        self.tick(now_ms)
    }

    /// The first note (in path order) that has gone `idle_ms` without an
    /// edit and moved to a new topic. Call again for the next one.
    pub fn tick(&mut self, now_ms: i64) -> Option<Query> {
        let idle = self.cfg.idle_ms as i64;
        let ready: Vec<String> = self
            .notes
            .iter()
            .filter(|(_, t)| t.pending && now_ms - t.last_edit_ms >= idle)
            .map(|(rel, _)| rel.clone())
            .collect();
        for rel in ready {
            if let Some(q) = self.settle(&rel) {
                return Some(q);
            }
        }
        None
    }

    /// When the next `tick` could return a query, if any note is waiting.
    pub fn next_deadline(&self) -> Option<i64> {
        self.notes
            .values()
            .filter(|t| t.pending)
            .map(|t| t.last_edit_ms + self.cfg.idle_ms as i64)
            .min()
    }

    /// Forget a note (deleted or renamed away).
    pub fn forget(&mut self, rel: &str) {
        self.notes.remove(rel);
    }

    fn settle(&mut self, rel: &str) -> Option<Query> {
        let max_terms = self.cfg.max_terms;
        let threshold = self.cfg.shift_threshold;
        let embed = Arc::clone(&self.embed);
        let track = self.notes.get_mut(rel)?;
        track.pending = false;
        let prose = prose(&track.body);
        let terms = keywords(&prose, max_terms);
        if terms.len() < MIN_TERMS {
            return None;
        }
        let topic = embed.embed(&prose).filter(|v| v.iter().any(|x| *x != 0.0));
        let shifted = if !track.searched {
            true
        } else {
            match (&track.topic, &topic) {
                (Some(last), Some(now)) => cosine(last, now) < threshold,
                _ => jaccard(&track.terms, &terms) < JACCARD_SHIFT,
            }
        };
        if !shifted {
            return None;
        }
        track.searched = true;
        track.topic = topic.clone();
        track.terms = terms.clone();
        Some(Query {
            text: terms.join(" "),
            prompting_rel: rel.to_owned(),
            topic,
        })
    }
}

/// The note's words without frontmatter, URLs or link and markup syntax.
fn prose(text: &str) -> String {
    let body = &text[frontmatter::body_start(text).min(text.len())..];
    let mut out = String::with_capacity(body.len());
    for token in body.split_whitespace() {
        if token.contains("://") || token.starts_with("www.") || token.starts_with('^') {
            continue;
        }
        out.push_str(token);
        out.push(' ');
    }
    out
}

/// The `max` most frequent content words of `text`, lowercase, ties broken
/// by first appearance. Words shorter than three letters, numbers and
/// common English words are left out.
pub fn keywords(text: &str, max: usize) -> Vec<String> {
    let mut counts: HashMap<String, (usize, usize)> = HashMap::new();
    let words = text
        .split(|c: char| !c.is_alphanumeric() && c != '\'')
        .map(|w| w.trim_matches('\'').to_lowercase())
        .filter(|w| w.chars().count() >= 3 && w.chars().any(char::is_alphabetic))
        .filter(|w| !STOPWORDS.contains(&w.as_str()));
    for (pos, word) in words.enumerate() {
        counts.entry(word).or_insert((0, pos)).0 += 1;
    }
    let mut ranked: Vec<(String, (usize, usize))> = counts.into_iter().collect();
    ranked.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.1.1.cmp(&b.1.1)));
    ranked.into_iter().take(max).map(|(w, _)| w).collect()
}

fn jaccard(a: &[String], b: &[String]) -> f32 {
    let a: BTreeSet<&String> = a.iter().collect();
    let b: BTreeSet<&String> = b.iter().collect();
    let union = a.union(&b).count();
    if union == 0 {
        return 1.0;
    }
    a.intersection(&b).count() as f32 / union as f32
}

const STOPWORDS: &[&str] = &[
    "about", "above", "after", "again", "against", "all", "also", "and", "any", "are", "aren't",
    "because", "been", "before", "being", "below", "between", "both", "but", "can", "can't",
    "cannot", "could", "couldn't", "did", "didn't", "does", "doesn't", "doing", "don't", "down",
    "during", "each", "even", "few", "for", "from", "further", "get", "gets", "had", "hadn't",
    "has", "hasn't", "have", "haven't", "having", "her", "here", "hers", "herself", "him",
    "himself", "his", "how", "however", "i'd", "i'll", "i'm", "i've", "into", "isn't", "it's",
    "its", "itself", "just", "let's", "like", "made", "make", "many", "may", "might", "more",
    "most", "much", "must", "mustn't", "myself", "need", "not", "now", "off", "once", "one",
    "only", "other", "ought", "our", "ours", "ourselves", "out", "over", "own", "really", "same",
    "see", "shan't", "she", "she'd", "she'll", "she's", "should", "shouldn't", "since", "some",
    "still", "such", "than", "that", "that's", "the", "their", "theirs", "them", "themselves",
    "then", "there", "there's", "these", "they", "they'd", "they'll", "they're", "they've",
    "thing", "things", "think", "this", "those", "though", "through", "too", "two", "under",
    "until", "use", "used", "using", "very", "want", "was", "wasn't", "way", "we'd", "we'll",
    "we're", "we've", "well", "were", "weren't", "what", "what's", "when", "when's", "where",
    "where's", "whether", "which", "while", "who", "who's", "whom", "why", "why's", "will",
    "with", "without", "won't", "would", "wouldn't", "yes", "yet", "you", "you'd", "you'll",
    "you're", "you've", "your", "yours", "yourself", "yourselves",
];
