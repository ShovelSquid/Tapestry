//! A vault can come from anyone, so links planted under
//! `.tapestry/research` (or in the response cache) must never turn a
//! research write into a write outside it (CR-01).
#![cfg(unix)]

mod common;

use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use common::temp_dir;
use tapestry_research::cache::key;
use tapestry_research::{Cache, State, dismissed, state};

const SECRET: &str = "export PATH=/usr/bin\n";

/// A file outside the vault that a hostile link points at.
fn outside(name: &str) -> PathBuf {
    let dir = temp_dir(name);
    let file = dir.join("victim");
    std::fs::write(&file, SECRET).unwrap();
    file
}

fn research_dir(vault: &Path) -> PathBuf {
    let dir = vault.join(".tapestry").join("research");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn state_save_never_writes_through_a_planted_state_tmp() {
    let vault = temp_dir("symlink-state-tmp");
    let victim = outside("symlink-state-tmp-victim");
    symlink(&victim, research_dir(&vault).join("state.tmp")).unwrap();
    let mut s = State::load(&vault);
    s.roll_day("2026-10-22");
    s.save(&vault).unwrap();
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), SECRET);
    assert_eq!(State::load(&vault), s);
}

#[test]
fn state_save_refuses_a_symlinked_state_json_or_folder() {
    let vault = temp_dir("symlink-state-json");
    let victim = outside("symlink-state-json-victim");
    research_dir(&vault);
    symlink(&victim, state::path(&vault)).unwrap();
    assert!(State::default().save(&vault).is_err());
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), SECRET);

    let vault = temp_dir("symlink-state-dir");
    let elsewhere = temp_dir("symlink-state-dir-target");
    std::fs::create_dir_all(vault.join(".tapestry")).unwrap();
    symlink(&elsewhere, vault.join(".tapestry").join("research")).unwrap();
    assert!(State::default().save(&vault).is_err());
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0, "nothing lands outside");

    let vault = temp_dir("symlink-tapestry-dir");
    let elsewhere = temp_dir("symlink-tapestry-dir-target");
    symlink(&elsewhere, vault.join(".tapestry")).unwrap();
    assert!(State::default().save(&vault).is_err());
    assert_eq!(std::fs::read_dir(&elsewhere).unwrap().count(), 0, "nothing lands outside");
}

#[test]
fn dismissed_remove_never_writes_through_a_planted_temp() {
    let vault = temp_dir("symlink-dismissed-tmp");
    let victim = outside("symlink-dismissed-tmp-victim");
    let dir = research_dir(&vault);
    std::fs::write(dir.join("dismissed.jsonl"), "{\"key\":\"doi:10.1/a\"}\n{\"key\":\"doi:10.1/b\"}\n")
        .unwrap();
    symlink(&victim, dir.join("dismissed.jsonl.tmp")).unwrap();
    dismissed::remove(&vault, "doi:10.1/a").unwrap();
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), SECRET);
    assert_eq!(dismissed::load(&vault), ["doi:10.1/b".to_owned()].into());
}

#[test]
fn dismissed_append_and_remove_refuse_symlinks() {
    let vault = temp_dir("symlink-dismissed-ledger");
    let victim = outside("symlink-dismissed-ledger-victim");
    symlink(&victim, research_dir(&vault).join("dismissed.jsonl")).unwrap();
    assert!(dismissed::append(&vault, "doi:10.1/x").is_err());
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), SECRET);

    let vault = temp_dir("symlink-dismissed-dir");
    let elsewhere = temp_dir("symlink-dismissed-dir-target");
    std::fs::write(elsewhere.join("dismissed.jsonl"), "{\"key\":\"doi:10.1/a\"}\n").unwrap();
    std::fs::create_dir_all(vault.join(".tapestry")).unwrap();
    symlink(&elsewhere, vault.join(".tapestry").join("research")).unwrap();
    assert!(dismissed::append(&vault, "doi:10.1/x").is_err());
    assert!(dismissed::remove(&vault, "doi:10.1/a").is_err());
    assert_eq!(
        std::fs::read_to_string(elsewhere.join("dismissed.jsonl")).unwrap(),
        "{\"key\":\"doi:10.1/a\"}\n",
        "the ledger outside the vault is untouched"
    );
}

#[test]
fn cache_put_never_writes_through_a_planted_temp() {
    let dir = temp_dir("symlink-cache");
    let victim = outside("symlink-cache-victim");
    symlink(&victim, dir.join(format!("{}.tmp", key("arxiv", "graph drawing")))).unwrap();
    let cache = Cache::new(&dir);
    cache.put("arxiv", "graph drawing", 1000, &[]).unwrap();
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), SECRET);
    assert_eq!(cache.get("arxiv", "graph drawing", 1001), Some(vec![]));
}
