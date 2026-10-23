//! Source keys the user turned down, one `{"key": "..."}` per line in the
//! vault's `.tapestry/research/dismissed.jsonl`. The host appends; research
//! only reads, and skips lines it can't read.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub fn path(vault_root: &Path) -> PathBuf {
    vault_root.join(".tapestry").join("research").join("dismissed.jsonl")
}

pub fn load(vault_root: &Path) -> HashSet<String> {
    let Ok(text) = std::fs::read_to_string(path(vault_root)) else {
        return HashSet::new();
    };
    text.lines()
        .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
        .filter_map(|v| v.get("key")?.as_str().map(str::to_owned))
        .collect()
}
