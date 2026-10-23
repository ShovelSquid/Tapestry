//! Source keys the user turned down, one `{"key": "..."}` per line in the
//! vault's `.tapestry/research/dismissed.jsonl`. The host (the vault
//! thread) appends after a dismiss and removes on its undo; research only
//! reads, and skips lines it can't read. Appends are one small write and
//! removes rewrite through a temp file and a rename, so a reader loading at
//! any moment sees a whole ledger. No read or write follows a symlink at
//! the research folder or the ledger, and reads stop at `MAX_BYTES` (see
//! `safe_fs`).

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use crate::safe_fs;

pub fn path(vault_root: &Path) -> PathBuf {
    vault_root.join(".tapestry").join("research").join("dismissed.jsonl")
}

/// The most of `dismissed.jsonl` that is read: about 100,000 dismisses.
pub const MAX_BYTES: u64 = 8 * 1024 * 1024;

/// Every dismissed key; empty when the ledger is missing, unreadable,
/// longer than `MAX_BYTES`, or reached through a symlink (see
/// `safe_fs::read_small`).
pub fn load(vault_root: &Path) -> HashSet<String> {
    let Ok(text) = safe_fs::read_small(vault_root, &path(vault_root), MAX_BYTES) else {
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
    safe_fs::research_dir(vault_root)?;
    let path = path(vault_root);
    if load(vault_root).contains(key) {
        return Ok(());
    }
    let mut line = serde_json::to_string(&serde_json::json!({ "key": key }))?;
    line.push('\n');
    safe_fs::append(&path, line.as_bytes())
}

/// Drops every line whose key is `key`, keeping every other line byte for
/// byte (unreadable ones too), by writing a fresh temp file and renaming it
/// over the ledger. Nothing to do when the ledger is missing; a ledger that
/// can't be read whole (a symlink, a special file, past `MAX_BYTES`) is an
/// error and is left as it is.
pub fn remove(vault_root: &Path, key: &str) -> std::io::Result<()> {
    let path = path(vault_root);
    let text = match safe_fs::read_small(vault_root, &path, MAX_BYTES) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let kept: String = text
        .split_inclusive('\n')
        .filter(|line| key_of(line.trim_end_matches(['\n', '\r'])).as_deref() != Some(key))
        .collect();
    safe_fs::research_dir(vault_root)?;
    safe_fs::replace(&path, kept.as_bytes())
}
