---
phase: 04-silent-research
fixed_at: 2026-10-23T04:25:25Z
review_path: .planning/phases/04-silent-research/04-REVIEW.md
iteration: 3
findings_in_scope: 1
fixed: 1
skipped: 0
status: all_fixed
---

# Phase 4: Code Review Fix Report (iteration 3)

**Fixed at:** 2026-10-23T04:25:25Z
**Source review:** .planning/phases/04-silent-research/04-REVIEW.md
**Iteration:** 3 (the last one: no re-review follows)

**Summary:**
- Findings in scope: 1 (WR-01; scope `critical_warning`, so IN-01 to IN-09 were not attempted)
- Fixed: 1, in two commits: the finding itself, and one more writer that shared the bug
- Skipped: 0

## Fixed Issues

### WR-01: `dismissed::append` blocks the vault thread forever when `dismissed.jsonl` is a FIFO, which stalls every later save

**Files modified:** `crates/research/src/safe_fs.rs`, `crates/research/tests/symlinks.rs`
**Commit:** 0bbafed
**Applied fix:** `safe_fs::append` now uses the same guards as `read_small`:
- It refuses a target that is a symlink or not a regular file, checked with `symlink_metadata`. A missing file is still created.
- On unix it opens with `O_NOFOLLOW | O_NONBLOCK`. A FIFO swapped in after the check, with no reader, fails the open with `ENXIO` instead of blocking.
- It runs `fstat` on the opened file and refuses anything that is not a regular file.

A new `refused_write` helper gives the error accurate wording: "refusing to write X: it is not a regular file". The `replace` doc now says why a FIFO at its target is safe.

**Tests added (`crates/research/tests/symlinks.rs`):**
- `dismissed_writes_refuse_a_ledger_that_is_itself_a_fifo`: makes `dismissed.jsonl` a FIFO, then calls `load`, `append` and `remove` inside `within(...)` (5 s timeout).
  - `load` is empty; `append` and `remove` each return `Err`.
  - The FIFO is left in place.
  - After the FIFO is deleted, `append` and `load` work normally.
- `state_save_replaces_a_state_json_that_is_a_fifo_without_opening_it`: covers the other safe_fs writer, `replace`. `State::save` over a FIFO `state.json` returns at once, leaves a regular file, and the state reads back.

The `within` timeout message now says "blocked on the planted file" instead of "read through", because it now covers writes too.

### WR-01 (same bug in another writer): the vault journal append

**Files modified:** `crates/vault/src/journal.rs`, `crates/vault/tests/store.rs`
**Commit:** ccc2300
**Applied fix:** I reviewed the other writers, as the orchestrator asked:
- **`safe_fs::replace`** (used by `State::save`, `dismissed::remove` and `Cache::put`) is safe. Its temp file is opened with `create_new` (`O_CREAT | O_EXCL`), which never opens an existing FIFO or follows a link. `rename(2)` then swaps the directory entry without opening it.
- **`Store::write_atomic`** is safe. It refuses a target that is not a regular file before it starts, and it writes the same temp-and-rename way.
- **`journal::append`** shared the bug. It used a blocking `O_CREAT | O_APPEND` open with no file-type check. `Store::open` refuses a FIFO journal that is there at open (e25bfca). But a journal replaced by a FIFO after open would hang the next journaled write (create, keep, dismiss) on the vault thread, which is the same failure as WR-01.

`journal::append` now refuses a journal that is a symlink or not a regular file, both before the open and again on the opened file.

Limit: `tapestry-vault` has no `libc` dependency. Adding one would change the shared `Cargo.lock`, so this open has no `O_NONBLOCK`. A FIFO swapped in during the instant between the check and the open could still block. This is recorded with the matching read-side gap from #44(b) as `.context/HUMAN-QUESTIONS.md` #45.

**Test added (`crates/vault/tests/store.rs`):** `a_write_refuses_a_journal_swapped_for_a_fifo_after_open`. It opens a store, replaces `journal.jsonl` with a FIFO, then applies `CreateNote` on a thread with a 5 s timeout. The write returns `Err` and the FIFO is left in place.

## Verification

All of the following ran in the **main checkout** (`/Users/kaelencook/Tapestrees/core`, branch `ws/core`). There was no worktree, so the results can be reproduced from this tree.

- **The new tests fail on the old code.** I put each pre-fix source file back temporarily (`git show HEAD:<file>`) and ran the new test, then restored the fixed file and confirmed it byte for byte with `cmp`:
  - `dismissed_writes_refuse_a_ledger_that_is_itself_a_fifo` panicked after 5 s with "dismissed::append on its own FIFO did not return".
  - `a_write_refuses_a_journal_swapped_for_a_fifo_after_open` panicked after 5 s with "a write blocked opening a FIFO journal".
  - Both pass with the fix.
- **`cargo test -p tapestry-research -p tapestry-vault -p tapestry-source-meta -p tapestry-embed -p tapestry-canvas-app --offline`:** exit 0. 511 passed, 0 failed, 5 ignored. The ignored tests were already ignored, none are new.
- **`cargo build --workspace --offline`:** exit 0. There are two warnings, both in `apps/canvas/src/vault_host.rs` (lines 44 and 341). That file was not touched in this iteration.
- Each commit was checked with `git show --stat HEAD` and contains only its two files. No foreign changes were staged.

**Not verified:**
- **The swap window on the vault journal.** The race between the check and the open is not covered and has no test (see the limit above).
- **The research `O_NONBLOCK` path.** The test plants the FIFO before `append` runs, so the `symlink_metadata` check refuses it first. The race where a FIFO appears between that check and the open, and the open fails with `ENXIO`, is not exercised by any test. It relies on documented `open(2)` behaviour, which the reviewer checked by hand on this machine.
- **Non-unix builds.** The FIFO tests are `#[cfg(unix)]`, and I built and tested only on macOS.
- **The running app.** I did not run it to dismiss a card on a vault with a FIFO ledger. The fix is covered at the crate level only.
- **IN-01 to IN-09** were out of scope and are unchanged.

---

_Fixed: 2026-10-23T04:25:25Z_
_Fixer: Claude (gsd-code-fixer)_
_Iteration: 3_
