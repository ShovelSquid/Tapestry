//! Source keys the user turned down, one `{"key": "..."}` per line in the
//! vault's `.tapestry/research/dismissed.jsonl`. The host (the vault
//! thread) appends after a dismiss and removes on its undo; research only
//! reads, and skips lines it can't read. Appends are one small write and
//! removes rewrite through a temp file and a rename, so a reader loading at
//! any moment sees a whole ledger.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

pub fn path(vault_root: &Path) -> PathBuf {
    vault_root.join(".tapestry").join("research").join("dismissed.jsonl")
}

pub fn load(vault_root: &Path) -> HashSet<String> {
    let Ok(text) = std::fs::read_to_string(path(vault_root)) else {
        return HashSet::new();
    };
    text.lines().filter_map(key_of).collect()
}

fn key_of(line: &str) -> Option<String> {
    let v = serde_json::from_str::<serde_json::Value>(line).ok()?;
    v.get("key")?.as_str().map(str::to_owned)
}

/// Records `key` as dismissed: one `{"key": …}` line, written in a single
/// append. A key already in the ledger is left as it is.
pub fn append(vault_root: &Path, key: &str) -> std::io::Result<()> {
    let path = path(vault_root);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if load(vault_root).contains(key) {
        return Ok(());
    }
    let mut line = serde_json::to_string(&serde_json::json!({ "key": key }))?;
    line.push('\n');
    let mut file = std::fs::OpenOptions::new().create(true).append(true).open(&path)?;
    file.write_all(line.as_bytes())
}

/// Drops every line whose key is `key`, keeping every other line byte for
/// byte (unreadable ones too), by writing `dismissed.jsonl.tmp` and renaming
/// it over the ledger. Nothing to do when the ledger is missing.
pub fn remove(vault_root: &Path, key: &str) -> std::io::Result<()> {
    let path = path(vault_root);
    let text = match std::fs::read_to_string(&path) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let kept: String = text
        .split_inclusive('\n')
        .filter(|line| key_of(line.trim_end_matches(['\n', '\r'])).as_deref() != Some(key))
        .collect();
    let tmp = path.with_file_name("dismissed.jsonl.tmp");
    std::fs::write(&tmp, kept)?;
    std::fs::rename(tmp, path)
}
