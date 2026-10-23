---
phase: 04-silent-research
reviewed: 2026-10-23T04:20:20Z
depth: standard
files_reviewed: 41
files_reviewed_list:
  - apps/canvas/Cargo.toml
  - apps/canvas/src/embed.rs
  - apps/canvas/src/main.rs
  - apps/canvas/src/research_host.rs
  - apps/canvas/src/shell.rs
  - apps/canvas/src/space/cards.rs
  - apps/canvas/src/space/chip.rs
  - apps/canvas/src/space/edges.rs
  - apps/canvas/src/space/interact.rs
  - apps/canvas/src/space/mod.rs
  - apps/canvas/src/space/notice.rs
  - apps/canvas/src/space/pick.rs
  - apps/canvas/src/space/sources.rs
  - apps/canvas/src/space/test_support.rs
  - apps/canvas/src/space/undo.rs
  - apps/canvas/src/vault_host.rs
  - crates/research/src/cache.rs
  - crates/research/src/clock.rs
  - crates/research/src/dismissed.rs
  - crates/research/src/lib.rs
  - crates/research/src/place.rs
  - crates/research/src/safe_fs.rs
  - crates/research/src/state.rs
  - crates/research/src/worker.rs
  - crates/research/tests/cache.rs
  - crates/research/tests/derive.rs
  - crates/research/tests/dismissed.rs
  - crates/research/tests/pace.rs
  - crates/research/tests/place.rs
  - crates/research/tests/state.rs
  - crates/research/tests/symlinks.rs
  - crates/research/tests/worker.rs
  - crates/research/tests/common/mod.rs
  - crates/source-meta/src/lib.rs
  - crates/vault/src/frontmatter.rs
  - crates/vault/src/lib.rs
  - crates/vault/src/store.rs
  - crates/vault/tests/frontmatter.rs
  - crates/vault/tests/store.rs
  - crates/vault/tests/watch.rs
  - crates/research/tests/providers.rs
findings:
  critical: 0
  warning: 1
  info: 9
  total: 10
status: issues_found
---

# Phase 4: Code Review Report (iteration 3)

**Reviewed:** 2026-10-23T04:20:20Z
**Depth:** standard
**Files Reviewed:** 41
**Status:** issues_found

## Narrative Findings (AI reviewer)

## Summary

This re-review covers the fix commits `4d947c0` and `e25bfca`. They are the only source changes since the iteration-2 review (`git diff --stat b4cae66 HEAD -- apps crates` lists only `safe_fs.rs`, `state.rs`, `dismissed.rs`, `tests/symlinks.rs`, `vault/src/store.rs` and `vault/tests/store.rs`). `cargo test -p tapestry-research -p tapestry-vault --offline` passes in this tree.

**Iteration-2 WR-01 (the read side): resolved for reads.** `safe_fs::read_small` does these things in order:
- refuses a symlinked `.tapestry` or `research` folder
- refuses a target that is a symlink or not a regular file
- opens with `O_NOFOLLOW | O_NONBLOCK`
- runs `fstat` again on the opened file
- reads at most `cap + 1` bytes and refuses anything longer

`State::load`, `dismissed::load` and `dismissed::remove` all go through it, and so does the UI-thread ledger read at `space/mod.rs:1756`. A `/dev/zero` link, a FIFO link, a FIFO in place of the file, and an oversized file all return at once. `remove` never rewrites a ledger it read only in part. `Store::open` now refuses a journal that is not a regular file.

**The same threat model is still open on the write side.** `dismissed::append` still opens a planted FIFO ledger without `O_NONBLOCK`, so it blocks the vault thread. The fix report says the append "can no longer hang", but that holds only for its `load` dedupe. See WR-01 below.

**Iteration-1 fixes (CR-01, WR-01 to WR-09): all still hold.** The new commits change only `safe_fs` and the three research readers. `research_dir` keeps its symlink check before and after `create_dir_all`; the check is now the shared `check_research_dirs`. `replace` and `append` are unchanged, and none of the app-side files (WR-02 to WR-09) changed. The per-finding evidence from the iteration-2 table still applies.

**Info:** IN-01 to IN-08 were out of the fixer's `critical_warning` scope and are carried forward. IN-09 is new and covers the silent fallback when a capped read refuses a file.

## Warnings

### WR-01: `dismissed::append` blocks the vault thread forever when `dismissed.jsonl` is a FIFO, which stalls every later save

**File:** `crates/research/src/safe_fs.rs:127-140` (called from `crates/research/src/dismissed.rs:39-48`, which runs on the vault thread through `apps/canvas/src/vault_host.rs:483` and `:542`)

**Issue:** The iteration-2 fix made the reads safe against a planted FIFO. The append that follows the read is not:
1. A vault (a tar can carry one) has `.tapestry/research/dismissed.jsonl` as a FIFO, not a link.
2. The user dismisses a source card. `apply_queued_writes` calls `apply_ledger`, then `dismissed::append`.
3. `load` now refuses the FIFO quickly and returns an empty set.
4. `safe_fs::append` checks only `is_symlink`, which is false for a FIFO. It then opens with `O_CREAT | O_APPEND | O_WRONLY | O_NOFOLLOW`. On a FIFO with no reader, `open(2)` blocks until a reader appears, which never happens. I checked this on this machine: the same flags block for more than 2 s, and adding `O_NONBLOCK` gives `ENXIO` at once.
5. `apply_ledger` runs before the batch's reports are sent and before the snapshot is published. The vault thread never comes back:
   - The Dismiss never settles.
   - Every later save, move and Keep queues behind it.
   - Text typed after that point is never written, and is lost when the app quits.

Before the fix, the hang was in `load`. The fix moved it to the `open` in `append`, so it is not a regression. But the hang that WR-01 was meant to remove is still there. The new test `dismissed_reads_refuse_a_ledger_linked_to_dev_zero_or_a_fifo` calls `append` only against a `/dev/zero` *link*, which the symlink check refuses. It never calls `append` against a FIFO that is the ledger itself.

**Fix:** Refuse anything that is not a regular file. Open without blocking, then check the opened file again, as `read_small` does:
```rust
pub(crate) fn append(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(m) if m.file_type().is_symlink() => return Err(refused(path)),
        Ok(m) if !m.file_type().is_file() => return Err(refused_read(path, "it is not a regular file")),
        Ok(_) => {}
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut options = OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let mut file = options.open(path)?;
    if !file.metadata()?.file_type().is_file() {
        return Err(refused(path));
    }
    file.write_all(bytes)
}
```
Add a case to `tests/symlinks.rs` that calls `dismissed::append` on a vault whose `dismissed.jsonl` is a FIFO, inside `within(...)`, and asserts that it returns `Err`. `replace` is safe as it is, because `rename(2)` over a FIFO replaces the directory entry without opening it.

## Info

### IN-01: The ledger rule depends on the command kind, not the operation (carried forward)

**File:** `apps/canvas/src/vault_host.rs:461-475`
**Issue:** Any `Restore` that takes a source card from Some to None appends its key to the ledger. Any `Restore` that takes one from None to Some removes it. Today only the undo and redo of a Dismiss do that. A later undoable delete or rename of a source card would quietly change the ledger. The Space clears its cached ledger only for `Op::DismissSource` kinds, so that cache would also go stale.
**Fix:** Pass the `Op` (or a ledger flag) with the `Restore`, and edit the ledger only for the undo and redo of `Op::DismissSource`.

### IN-02: The remembered caret line can come from text typed after the save (carried forward)

**File:** `apps/canvas/src/space/mod.rs:1195`, `apps/canvas/src/space/mod.rs:2722`
**Issue:** `caret_line(after, sent, editor.caret)` measures the caret in the *current* buffer against `sent`, the body that was saved. If the user kept typing while the save was in flight, the line can point at a different paragraph.
**Fix:** Record the caret when the save is sent and use that value.

### IN-03: A comment on `Op::DismissSource` contradicts the undo behaviour (carried forward)

**File:** `apps/canvas/src/space/interact.rs:44`
**Issue:** The comment says "sent to the trash for good", but Dismiss can be undone.
**Fix:** Change it to "sent to the vault trash; undo restores it".

### IN-04: A vault-switch test can pass without testing anything (carried forward)

**File:** `apps/canvas/src/research_host.rs:725`
**Issue:** `a_vault_switch_drops_the_old_workers_batches` sleeps 50 ms and assumes the old worker has sent its batch by then. On a slow machine the test passes without exercising the drop.
**Fix:** Wait until the old worker has a pending `Write` before calling `sync(&view_two)`.

### IN-05: The embedding model downloads at app start whenever research is on (carried forward)

**File:** `apps/canvas/src/main.rs:341`
**Issue:** `embedder.start` runs at startup, even when no vault or note is open. The popover's disclosure lists only the keyword services.
**Fix:** Start the model on the first `Edited` sent to research, or mention the download in the disclosure.

### IN-06: A waiting Cmd-Z blocks undo for the rest of the session if the anchor's report never arrives (carried forward)

**File:** `apps/canvas/src/space/mod.rs:1524-1527`, `apps/canvas/src/space/mod.rs:1400-1405`
**Issue:** `undo_after_anchor` is cleared only in the Anchor settle arm or by a vault switch. If the vault worker dies, or hangs as in WR-01, after it accepts the anchor job, no report comes. From then on `undo()` returns early, with no notice, for every entry.
**Fix:** When `undo_after_anchor` is set but no `WriteKind::Anchor` for that card is left in `in_flight`, clear the flag and continue. Or clear it when `host.write` reports Stopped.

### IN-07: An edit sent before the anchor can turn the waiting Cmd-Z into an anchor-only undo (carried forward)

**File:** `apps/canvas/src/space/mod.rs:1388-1405`
**Issue:** Suppose an edit (for example `Op::MoveNote`) is still in flight ahead of the anchor when the user presses Cmd-Z:
1. The edit settles first and goes on top of the undo stack.
2. `merge_top` fails, so the anchor becomes its own `KeepSource` entry.
3. The deferred undo reverts only that anchor.

The Keep stays buried under the move.
**Fix:** Record which entry the undo is waiting for. Run the deferred undo only when `merge_top` merged the anchor into that entry.

### IN-08: After a double failure the card is left kept, with a dangling pointer and nothing to undo it (carried forward)

**File:** `crates/vault/src/store.rs:1079-1091`
**Issue:** If the prompting-note write fails and the card rollback also fails, `card_kept` returns `Err`. The card stays `suggested: false`, and its `prompted-by` points at a `^id` that was never written. There is no undo entry, and no snapshot is published, so the canvas keeps showing the card as Suggested.
**Fix:** Return an `Outcome` with the card's `FileChange` and an error flag instead of `Err`. Or add a dedicated failure kind with copy that says the card was kept without its anchor.

### IN-09: A research file refused by the read cap is silently treated as empty and is then overwritten or ignored (new)

**File:** `crates/research/src/state.rs:48-53`, `crates/research/src/dismissed.rs:25-30`, `crates/research/src/worker.rs:109`
**Issue:** `State::load` falls back to defaults on any refusal, and so does `dismissed::load`, with nothing logged. The two files behave differently afterwards:
- **`state.json` past 64 KiB.** It loads as defaults. The next `State::save` replaces it, so a saved pause or a lowered cap is lost.
- **`dismissed.jsonl` past 8 MiB.** It loads as empty, so every dismissed source can be suggested again. `append` keeps growing the file, so it never comes back under the cap.

Also, `state_exists` uses `Path::exists`, which follows a link. A planted `state.json` link therefore skips `cfg.default_cap`. That is harmless today, because both caps are 30.

The fixer recorded the ledger behaviour in `.context/HUMAN-QUESTIONS.md` #44(a).
**Fix:** Log once (`eprintln!`) when a read is refused for any reason other than `NotFound`. Use `symlink_metadata(...).is_ok()` for `state_exists`.

---

_Reviewed: 2026-10-23T04:20:20Z_
_Reviewer: Claude (gsd-code-reviewer)_
_Depth: standard_
