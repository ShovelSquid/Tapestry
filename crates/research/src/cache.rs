//! Responses kept on disk for a day, keyed by provider and query, so a
//! repeated search costs no request (arXiv asks for this; it also saves
//! OpenAlex credits). Everything here can be thrown away.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::Hit;

pub const TTL_MS: i64 = 24 * 60 * 60 * 1000;

pub struct Cache {
    dir: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Entry {
    stored_ms: i64,
    hits: Vec<Hit>,
}

impl Cache {
    pub fn new(dir: &Path) -> Self {
        Cache { dir: dir.to_owned() }
    }

    /// The hits stored for this search less than [`TTL_MS`] ago.
    pub fn get(&self, provider: &str, query: &str, now_ms: i64) -> Option<Vec<Hit>> {
        let text = std::fs::read_to_string(self.path(provider, query)).ok()?;
        let entry: Entry = serde_json::from_str(&text).ok()?;
        (now_ms - entry.stored_ms < TTL_MS && now_ms >= entry.stored_ms).then_some(entry.hits)
    }

    pub fn put(&self, provider: &str, query: &str, now_ms: i64, hits: &[Hit]) -> std::io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let entry = Entry {
            stored_ms: now_ms,
            hits: hits.to_vec(),
        };
        let path = self.path(provider, query);
        let tmp = path.with_extension("tmp");
        std::fs::write(&tmp, serde_json::to_string(&entry)?)?;
        std::fs::rename(tmp, path)
    }

    fn path(&self, provider: &str, query: &str) -> PathBuf {
        self.dir.join(format!("{}.json", key(provider, query)))
    }
}

/// `sha256(provider + "\n" + normalized query)` in hex.
pub fn key(provider: &str, query: &str) -> String {
    let digest = Sha256::digest(format!("{provider}\n{}", normalize_query(query)).as_bytes());
    digest.iter().map(|b| format!("{b:02x}")).collect()
}

/// Lowercase words, sorted, so word order and spacing don't matter.
pub fn normalize_query(query: &str) -> String {
    let mut words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    words.sort();
    words.join(" ")
}
