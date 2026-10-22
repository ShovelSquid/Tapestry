---
phase: 03-canvas-graph-editing
plan: "03"
subsystem: vault-host, vault-store
tags: [rust, mpsc, vault, store, journal, undo, write-path]
status: complete

requires:
  - phase: 03-canvas-graph-editing
    provides: "03-01 per-folder frames (VaultIndex built per snapshot)"
provides:
  - "VaultHost::write(cmds) -> Result<u64, SelectError> on an unbounded queue (never Busy) and VaultHost::drain_reports() -> Vec<WriteReport>"
  - "WriteReport { ticket, outcomes, failure: Option<WriteFailure { index, kind, message }> }, WriteFailureKind { Conflict, Exists, NotFound, LinkRefused, Failed, Stopped }"
  - "Worker applies queued batches, publishes one new-generation snapshot, then sends reports; every published snapshot has a strictly increasing index.generation"
  - "FileChange { rel, before, after } and Outcome.files filled by every Store write path"
  - "VaultCmd::WriteBody { rel, body, base_hash }, VaultCmd::SetLinkDescription { rel, span, description, base_hash }, VaultCmd::Restore { files: Vec<RestoreFile { rel, expect, text }> }, store::TRASH_DIR"
  - "journal Event::NoteDeleted { path, trashed_as } and Event::NoteRestored { path }; private Store::journal_link_delta"
affects: [03-05, 03-06, 03-07, 03-08, 06]

actuals:
  tokens: 15710
  tasks: 3
  commits: 3
plan_head_before: ff682298af64530d98939ded35dd2bab705ed3bb

tech-stack:
  added: []
  patterns:
    - "Ticketed write batches: UI sends, worker's Store writes, snapshot published before the report"
    - "Undo/redo as whole-file Restore built from Store-reported FileChange text, all hashes checked before any write"
    - "Link-delta journaling: multiset diff of (target, description) over links::parse(before/after)"

key-files:
  created: []
  modified:
    - apps/canvas/src/vault_host.rs
    - crates/vault/src/store.rs
    - crates/vault/src/journal.rs
    - crates/vault/src/lib.rs
    - crates/vault/tests/store.rs

key-decisions:
  - "Write latency is bounded by the existing 100 ms command poll: measured write-to-report 110-126 ms (3 runs, includes a rescan of the one-note vault). No wake message on the bounded command channel, so SelectRoot Busy semantics are unchanged"
  - "WriteFailureKind mapping: Conflict->Conflict, Exists->Exists, NotFound->NotFound, SameNote/NoLinkAt/Link/Block->LinkRefused, Io/Splice/BadPath/Symlink->Failed; no open vault -> Stopped 'No vault is open.'"
  - "Trash file name is <now_ms>-<n>-<rel> with '%' escaped as %25 and '/' as %2F (n is the first unused counter), inside <vault>/.tapestry/trash/; the scan skips it because .tapestry starts with a dot"
  - "Restore refuses a batch naming the same file twice (case-insensitive) with BadPath, since a second expectation would be stale after the first write"
  - "A Restore entry whose current state already equals its target writes nothing and reports no FileChange"

patterns-established:
  - "Host write tests: start_with + wait_for_reports(host, n) with a 5 s deadline"
  - "Store tests build undo/redo commands from Outcome.files (undo_of / redo_of helpers in tests/store.rs)"

requirements-completed: []

coverage:
  - id: D1
    description: "A write sent from the UI side is applied by the worker, published as a higher-generation snapshot, and reported by ticket with exact before/after text"
    requirement: "CANV-03"
    verification:
      - kind: unit
        ref: "apps/canvas/src/vault_host.rs#write_applies_publishes_a_new_generation_and_reports"
        status: pass
      - kind: unit
        ref: "apps/canvas/src/vault_host.rs#write_queue_never_reports_busy"
        status: pass
      - kind: unit
        ref: "apps/canvas/src/vault_host.rs#write_failures_are_reported_by_ticket_and_keep_the_snapshot"
        status: pass
      - kind: unit
        ref: "apps/canvas/src/vault_host.rs#failure_kinds_map_every_store_error"
        status: pass
    human_judgment: false
  - id: D2
    description: "Every Store write path reports FileChange before/after; no-op writes report none"
    requirement: "CANV-09"
    verification:
      - kind: integration
        ref: "crates/vault/tests/store.rs#outcome_files_record_before_and_after"
        status: pass
    human_judgment: false
  - id: D3
    description: "WriteBody keeps frontmatter bytes, refuses stale hashes, skips unchanged bodies, journals link deltas"
    requirement: "CANV-04"
    verification:
      - kind: integration
        ref: "crates/vault/tests/store.rs#write_body_keeps_frontmatter_bytes_and_journals_link_delta"
        status: pass
      - kind: integration
        ref: "crates/vault/tests/store.rs#write_body_refuses_a_stale_base_hash"
        status: pass
    human_judgment: false
  - id: D4
    description: "SetLinkDescription replaces only the alias (or inserts one, escaped in tables), refuses bad input without writing, journals removed then added"
    requirement: "CANV-06"
    verification:
      - kind: integration
        ref: "crates/vault/tests/store.rs#link_description_replaces_only_the_alias"
        status: pass
      - kind: integration
        ref: "crates/vault/tests/store.rs#link_description_refuses_bad_input_without_writing"
        status: pass
      - kind: integration
        ref: "crates/vault/tests/store.rs#link_description_journals_removed_then_added"
        status: pass
    human_judgment: false
  - id: D5
    description: "Restore checks all hashes first, restores exact bytes, trashes instead of deleting, journals NoteDeleted/NoteRestored and link deltas, refuses bad paths and symlinks; round-trips through the host"
    requirement: "CANV-09"
    verification:
      - kind: integration
        ref: "crates/vault/tests/store.rs#restore_checks_every_hash_before_writing_any"
        status: pass
      - kind: integration
        ref: "crates/vault/tests/store.rs#restore_moves_a_created_note_to_trash_and_back"
        status: pass
      - kind: integration
        ref: "crates/vault/tests/store.rs#restore_removes_layout_keys_added_to_an_unpositioned_note"
        status: pass
      - kind: integration
        ref: "crates/vault/tests/store.rs#restore_journals_link_deltas"
        status: pass
      - kind: integration
        ref: "crates/vault/tests/store.rs#restore_refuses_bad_paths_and_symlinks"
        status: pass
      - kind: unit
        ref: "apps/canvas/src/vault_host.rs#write_restore_reports_files_for_undo"
        status: pass
    human_judgment: false

duration: 7min
completed: 2026-10-22
---

# Phase 3 Plan 03: Host write path, body/description edits and Restore Summary

**Ticketed, never-busy write queue on the vault worker that publishes a new-generation snapshot before each report. Every Store write now reports exact before/after file text. Three new hash-guarded commands: WriteBody, SetLinkDescription, and a trash-based whole-file Restore for undo and redo.**

## Performance

- **Duration:** about 7 min
- **Started:** 2026-10-22T22:22Z
- **Completed:** 2026-10-22T22:29Z
- **Tasks:** 3
- **Files modified:** 5

## Accomplishments

- **Host write path.** `VaultHost::write` sends a `WriteJob { ticket, cmds }` on an unbounded `mpsc::channel` and returns the ticket at once. Only a stopped worker refuses it (`SelectError::Stopped`). At the top of every loop the worker drains all queued jobs. It applies each job's commands in order and stops at the first error; the earlier commands stay applied and are reported. If anything wrote files, it rebuilds and publishes one snapshot, then sends the reports in ticket order and requests a repaint.
- **Generations.** A worker-local counter stamps `index.generation` in `snapshot_of` before the index is wrapped in `Arc`. This covers every publish path: open, fallback, switch, refresh, external change and write.
- **Outcome.files.** `FileChange { rel, before, after }` is filled for CreateNote, SetLayout, SetFolderWorld (before `None` when Folder.md is created), InsertAnchor, AddLink (target first, then source), RemoveLink, WriteBody, SetLinkDescription and Restore.
- **WriteBody and SetLinkDescription.** Both share `read_guarded`, which checks the base hash, and `rewrite_with_delta`, which writes nothing for unchanged text, writes atomically and journals the link delta. A description is inserted before `]]` with `\|` when the link's line is in a Table block.
- **Restore.** A check phase runs over every file first: check_rel, a duplicate check, check_existing_parent, symlink and directory refusal, and the hash or absence comparison. The apply phase then rewrites, recreates (journaling `NoteRestored`) or trashes (journaling `NoteDeleted`), and journals each file's link delta.

## Task Commits

1. **Task 1 (tracer): ticketed write queue, post-write snapshots, Outcome.files**: `e9aa08e` (feat)
2. **Task 2: WriteBody and SetLinkDescription with link-delta journaling**: `fde30d3` (feat)
3. **Task 3: hash-guarded Restore with vault trash**: `545b935` (feat)

TDD: each task's tests were written first and failed to compile against the missing API (RED), then the implementation made them pass (GREEN). Following the plan's commit instruction, test and implementation went in one `feat` commit per task.

## Files Created/Modified

- `apps/canvas/src/vault_host.rs`: WriteFailureKind, failure_kind, WriteFailure, WriteReport, WriteJob, Writes, apply_queued_writes, VaultHost::write/drain_reports, a generation counter threaded through open/build/refresh, and 5 new tests
- `crates/vault/src/store.rs`: FileChange, Outcome.files, the WriteBody/SetLinkDescription/Restore variants, RestoreFile, TRASH_DIR, read_guarded, rewrite_with_delta, write_body, set_link_description, journal_link_delta, restore, move_to_trash
- `crates/vault/src/journal.rs`: Event::NoteDeleted, Event::NoteRestored
- `crates/vault/src/lib.rs`: re-exports FileChange and RestoreFile
- `crates/vault/tests/store.rs`: 11 new tests plus helpers (change, read, hash, note_vault, link_events, link_span, restore, undo_of, redo_of)

## Decisions Made

See `key-decisions` in the frontmatter. Notes on journal compatibility:

- `NoteDeleted` and `NoteRestored` are additive variants of the `kind`-tagged enum. Older readers drop lines they cannot parse (`journal::read` uses `filter_map(.. .ok())`), so existing journals and older builds keep working.
- **Target form differs between events (for Phase 6 replay).** The existing `AddLink` journals `LinkAdded.target` as the target note's rel (`"Blocks.md"`). The existing `RemoveLink`, and the new `journal_link_delta`, journal the link's target text (`"Blocks"`), as the plan specifies, because the Store has no index to resolve it. Replay must resolve link text through the index, as `LinkRemoved` already required. Nothing was changed in the existing events.
- `journal_link_delta` treats a change of only the subpath (for example `#^a` to `#^b` with the same description) as no link change. This matches the plan's (target, description) key.
- A trashed note's links are journaled as `LinkRemoved` (its text diffed against `""`), and a recreated note's links as `LinkAdded`.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 2 - Missing critical] Restore refuses duplicate rels in one batch**
- **Found during:** Task 3
- **Issue:** Two entries for the same file (or the same file differing only in case, on case-insensitive macOS) would both pass the check phase against the same current bytes. The second write would then go through against a stale expectation, which breaks the guard behind T-03-08.
- **Fix:** The check phase returns `BadPath(rel)` on a repeated lowercase rel.
- **Files modified:** crates/vault/src/store.rs
- **Commit:** 545b935

**2. [Rule 2 - Missing critical] Trash names escape `%` as well as `/`**
- **Found during:** Task 3
- **Issue:** Replacing only `/` with `%2F` makes `a%2Fb.md` and `a/b.md` produce the same trash name.
- **Fix:** `%` is escaped as `%25` first, then `/` as `%2F`. The name stays reversible, and the journal's `trashed_as` is authoritative either way.
- **Files modified:** crates/vault/src/store.rs
- **Commit:** 545b935

**3. [Additional test] failure_kinds_map_every_store_error**
- Added a unit test that pins the WriteFailureKind mapping for every WriteError variant, because later plans branch on these kinds.

**Total deviations:** 2 auto-fixed (both Rule 2) and 1 extra test. **Impact:** none on the planned API shape.

## Issues Encountered

- `cargo build` shows dead-code warnings for `VaultHost::write`, `drain_reports` and their fields. They have no caller until 03-05 wires the space module to them. The `Rescan`/`request_rescan` warning was already there. Not suppressed.
- After a trash move, the watcher's removal event classifies as `Removed` and triggers one redundant snapshot rebuild. This is harmless, and suppressing it would need own-removal tracking in `classify`.

## Known Stubs

None.

## Threat Flags

None. The write channel, Restore, and trash are all covered by T-03-08 through T-03-13 in the plan's threat model.

## Next Phase Readiness

- 03-05 to 03-08 can emit `VaultCmd` batches through `VaultHost::write`, read `WriteReport`s each frame, and build undo/redo entries from `Outcome.files` (see the `undo_of`/`redo_of` helpers in `crates/vault/tests/store.rs`).
- CANV-03, CANV-04, CANV-06 and CANV-09 are not yet marked complete. Their UI halves land in later plans.
- Ready for 03-04.

## Verification

- `cargo test -p tapestry-canvas-app --offline vault_host`: 19 passed
- `cargo test -p tapestry-vault --offline --test store`: 32 passed (outcome_files, write_body x2, link_description x3, restore x5 included)
- `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline`: all suites ok, 0 failed
- `cargo build -p tapestry-canvas -p tapestry-canvas-app --offline`: ok, no errors
- Acceptance greps: `pub fn write(&self, cmds: Vec<VaultCmd>) -> Result<u64, SelectError>`, `pub fn drain_reports(&self) -> Vec<WriteReport>`, `pub files: Vec<FileChange>`, the FileChange re-export, the `index.generation` assignment, `Restore { files: Vec<RestoreFile> }`, NoteDeleted/NoteRestored, and `remove_file` count 0 in `fn restore`: all pass
- Claims: `tools/claims/claim add ... --lock whole -m "03-03 write path"` at start (core-b7's dormant claim on crates/vault did not block); all five released at the end ("0 claims left")

## Self-Check: PASSED
