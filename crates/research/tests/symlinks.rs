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

/// Runs `f` on its own thread and fails the test if it takes more than a
/// few seconds, so a read or write that would hang or eat memory fails
/// cleanly.
fn within<T: Send + 'static>(what: &str, f: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let _ = tx.send(f());
    });
    rx.recv_timeout(std::time::Duration::from_secs(5))
        .unwrap_or_else(|_| panic!("{what} did not return: it blocked on the planted file"))
}

/// A FIFO outside the vault with no writer: opening it to read blocks.
fn outside_fifo(name: &str) -> PathBuf {
    let fifo = temp_dir(name).join("fifo");
    let c = std::ffi::CString::new(fifo.as_os_str().as_encoded_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0, "mkfifo");
    fifo
}

#[test]
fn state_load_refuses_a_state_json_linked_to_dev_zero_or_a_fifo() {
    let vault = temp_dir("read-state-zero");
    research_dir(&vault);
    symlink("/dev/zero", state::path(&vault)).unwrap();
    let v = vault.clone();
    assert_eq!(within("State::load on /dev/zero", move || State::load(&v)), State::default());

    let vault = temp_dir("read-state-fifo");
    research_dir(&vault);
    symlink(outside_fifo("read-state-fifo-target"), state::path(&vault)).unwrap();
    let v = vault.clone();
    assert_eq!(within("State::load on a FIFO", move || State::load(&v)), State::default());

    // A FIFO planted as state.json itself (a tar can carry one).
    let vault = temp_dir("read-state-own-fifo");
    research_dir(&vault);
    let c = std::ffi::CString::new(state::path(&vault).as_os_str().as_encoded_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0, "mkfifo");
    let v = vault.clone();
    assert_eq!(within("State::load on its own FIFO", move || State::load(&v)), State::default());
}

#[test]
fn state_load_ignores_a_symlinked_folder_and_an_oversized_file() {
    let vault = temp_dir("read-state-dir");
    let elsewhere = temp_dir("read-state-dir-target");
    let paused = State { paused: true, ..State::default() };
    std::fs::write(elsewhere.join("state.json"), serde_json::to_string(&paused).unwrap()).unwrap();
    std::fs::create_dir_all(vault.join(".tapestry")).unwrap();
    symlink(&elsewhere, vault.join(".tapestry").join("research")).unwrap();
    assert_eq!(State::load(&vault), State::default(), "state outside the vault is not read");

    let vault = temp_dir("read-state-big");
    research_dir(&vault);
    let json = serde_json::to_string(&paused).unwrap();
    let padded = format!("{json}{}", " ".repeat(state::MAX_BYTES as usize));
    std::fs::write(state::path(&vault), padded).unwrap();
    assert_eq!(State::load(&vault), State::default());
    std::fs::write(state::path(&vault), json).unwrap();
    assert_eq!(State::load(&vault), paused, "a normal state.json still loads");
}

#[test]
fn dismissed_reads_refuse_a_ledger_linked_to_dev_zero_or_a_fifo() {
    let vault = temp_dir("read-dismissed-zero");
    symlink("/dev/zero", research_dir(&vault).join("dismissed.jsonl")).unwrap();
    let v = vault.clone();
    assert!(within("dismissed::load on /dev/zero", move || dismissed::load(&v)).is_empty());
    let v = vault.clone();
    assert!(within("dismissed::remove on /dev/zero", move || dismissed::remove(&v, "doi:10.1/a")).is_err());
    let v = vault.clone();
    assert!(within("dismissed::append on /dev/zero", move || dismissed::append(&v, "doi:10.1/a")).is_err());

    let vault = temp_dir("read-dismissed-fifo");
    symlink(outside_fifo("read-dismissed-fifo-target"), research_dir(&vault).join("dismissed.jsonl")).unwrap();
    let v = vault.clone();
    assert!(within("dismissed::load on a FIFO", move || dismissed::load(&v)).is_empty());
    let v = vault.clone();
    assert!(within("dismissed::remove on a FIFO", move || dismissed::remove(&v, "doi:10.1/a")).is_err());
}

/// Makes a FIFO at `path` with no reader and no writer.
fn fifo_at(path: &Path) {
    let c = std::ffi::CString::new(path.as_os_str().as_encoded_bytes()).unwrap();
    assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0, "mkfifo");
}

fn is_fifo(path: &Path) -> bool {
    use std::os::unix::fs::FileTypeExt;
    std::fs::symlink_metadata(path).is_ok_and(|m| m.file_type().is_fifo())
}

#[test]
fn dismissed_writes_refuse_a_ledger_that_is_itself_a_fifo() {
    // A FIFO planted as dismissed.jsonl itself (a tar can carry one): with
    // no reader, a blocking open for writing would never return and would
    // stall the vault thread behind it.
    let vault = temp_dir("write-dismissed-own-fifo");
    let ledger = research_dir(&vault).join("dismissed.jsonl");
    fifo_at(&ledger);
    let v = vault.clone();
    assert!(within("dismissed::load on its own FIFO", move || dismissed::load(&v)).is_empty());
    let v = vault.clone();
    let appended = within("dismissed::append on its own FIFO", move || dismissed::append(&v, "doi:10.1/a"));
    assert!(appended.is_err(), "append refuses a FIFO ledger: {appended:?}");
    let v = vault.clone();
    let removed = within("dismissed::remove on its own FIFO", move || dismissed::remove(&v, "doi:10.1/a"));
    assert!(removed.is_err(), "remove refuses a FIFO ledger: {removed:?}");
    assert!(is_fifo(&ledger), "the planted FIFO is left as it is");

    // The ledger still works once the FIFO is gone.
    std::fs::remove_file(&ledger).unwrap();
    dismissed::append(&vault, "doi:10.1/a").unwrap();
    assert_eq!(dismissed::load(&vault), ["doi:10.1/a".to_owned()].into());
}

#[test]
fn state_save_replaces_a_state_json_that_is_a_fifo_without_opening_it() {
    // `replace` writes a fresh temp file and renames it over the target, so
    // a FIFO at state.json is swapped out, never opened.
    let vault = temp_dir("write-state-own-fifo");
    research_dir(&vault);
    fifo_at(&state::path(&vault));
    let paused = State { paused: true, ..State::default() };
    let (v, s) = (vault.clone(), paused.clone());
    within("State::save over its own FIFO", move || s.save(&v)).unwrap();
    assert!(!is_fifo(&state::path(&vault)));
    assert_eq!(State::load(&vault), paused);
}

#[test]
fn dismissed_remove_leaves_an_oversized_ledger_whole() {
    let vault = temp_dir("read-dismissed-big");
    let ledger = research_dir(&vault).join("dismissed.jsonl");
    let line = "{\"key\":\"doi:10.1/a\"}\n";
    let big = line.repeat(dismissed::MAX_BYTES as usize / line.len() + 1);
    std::fs::write(&ledger, &big).unwrap();
    assert!(dismissed::load(&vault).is_empty(), "past the cap the ledger is not read");
    assert!(dismissed::remove(&vault, "doi:10.1/a").is_err(), "a ledger read in part is never rewritten");
    assert_eq!(std::fs::read_to_string(&ledger).unwrap(), big);

    std::fs::write(&ledger, line).unwrap();
    assert_eq!(dismissed::load(&vault), ["doi:10.1/a".to_owned()].into(), "a normal ledger still loads");
}
