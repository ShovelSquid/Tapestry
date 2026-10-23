---
phase: 04-silent-research
plan: "03"
subsystem: vault-store
status: complete
tags: [vault, store, frontmatter, keep, dismiss, undo, research]
requires: []
provides:
  - "tapestry_vault::frontmatter::{SOURCE_KEYS, splice_source_keep, is_source_card}; Want::Bool in the verify guard"
  - "tapestry_vault::KeptAnchor { prompting_rel, line, base_hash } (crate root and store::)"
  - "VaultCmd::CardKept { rel, base_hash, anchor: Option<KeptAnchor> } (CR-1)"
  - "VaultCmd::CardDismissed { rel, base_hash } (CR-2)"
  - "Keep and Dismiss return FileChanges, so the existing Restore undoes and redoes them"
affects: [04-01, 04-04, 04-05, 04-06, phase-5-proposals]
tech-stack:
  added: []
  patterns:
    - "A second app-owned key set (suggested, prompted-by) spliced as value bytes and verified like layout keys"
    - "Two-note write: compute and verify both texts first, write the prompting note then the card, roll the prompting note back if the card write fails"
    - "Dismiss is move_to_trash plus journal, never unlink; refused for any note without a source key"
key-files:
  created: []
  modified:
    - crates/vault/src/frontmatter.rs
    - crates/vault/src/store.rs
    - crates/vault/src/lib.rs
    - crates/vault/tests/frontmatter.rs
    - crates/vault/tests/store.rs
    - crates/vault/tests/watch.rs
key-decisions:
  - "Keep flips suggested: true to false in the value bytes only (A3); a non-boolean suggested is Conflict, a multi-line or unfindable one KeyNotSpliceable, as splice_layout refuses the same shapes"
  - "prompted-by is written JSON-quoted (serde_json, as source_meta::render), replacing the value bytes or inserted before the closing --- with the region's line ending; a quoted value whose closing quote the line edit cannot see (\"a #b\") is refused"
  - "A source card is a note whose parsed frontmatter has a non-empty scalar source key (source_meta::read's provider rule); Keep on anything else only journals, Dismiss on anything else is NotFound"
  - "CardKept with an anchor whose prompting note is the card itself (case-insensitive) is refused as SameNote"
  - "A keep that changes nothing still journals CardKept (consistent with the journal-only paths)"
requirements-completed: [RSRCH-03, RSRCH-04]
duration: 7 min
completed: 2026-10-23
commits: 3
plan_head_before: aee0ca167311045d91fe902f4134484455b71abf
actuals:
  tokens: 8400
  tasks: 3
  commits: 3
coverage:
  - deliverable: "CR-1 Keep flips suggested as a verified value-bytes edit, returns the file, journals CardKept, and Restore puts it back"
    human_judgment: false
    verification:
      - kind: test
        ref: "crates/vault/tests/store.rs#card_kept_flips_suggested_and_returns_the_file"
        status: pass
      - kind: test
        ref: "crates/vault/tests/store.rs#card_kept_on_a_plain_note_only_journals"
        status: pass
      - kind: test
        ref: "crates/vault/tests/store.rs#card_kept_conflict_writes_nothing"
        status: pass
      - kind: test
        ref: "crates/vault/tests/frontmatter.rs#source_keep_flips_only_the_value"
        status: pass
      - kind: test
        ref: "crates/vault/tests/frontmatter.rs#source_keep_writes_prompted_by"
        status: pass
      - kind: test
        ref: "crates/vault/tests/frontmatter.rs#source_keep_refuses_unspliceable_forms"
        status: pass
  - deliverable: "Keep anchors provenance on the prompting line (reusing an existing ^id), writes both notes only when both are safe, and one Restore undoes both"
    human_judgment: false
    verification:
      - kind: test
        ref: "crates/vault/tests/store.rs#card_kept_inserts_an_anchor_and_records_it"
        status: pass
      - kind: test
        ref: "crates/vault/tests/store.rs#card_kept_reuses_an_existing_anchor"
        status: pass
      - kind: test
        ref: "crates/vault/tests/store.rs#card_kept_refuses_a_heading_line"
        status: pass
      - kind: test
        ref: "crates/vault/tests/store.rs#card_kept_anchor_conflict_writes_nothing"
        status: pass
      - kind: test
        ref: "crates/vault/tests/store.rs#card_kept_twice_is_idempotent"
        status: pass
      - kind: test
        ref: "crates/vault/tests/store.rs#insert_anchor_command_reuses_and_creates_and_checks_hash"
        status: pass
  - deliverable: "CR-2 Dismiss trashes only source cards, journals CardDismissed then NoteDeleted, and Restore brings the card back"
    human_judgment: false
    verification:
      - kind: test
        ref: "crates/vault/tests/store.rs#card_dismissed_trashes_the_source_card"
        status: pass
      - kind: test
        ref: "crates/vault/tests/store.rs#card_dismissed_refuses_a_non_source_note"
        status: pass
      - kind: test
        ref: "crates/vault/tests/store.rs#card_dismissed_conflict_writes_nothing"
        status: pass
      - kind: command
        ref: "cargo build --workspace --offline"
        status: pass
---

# Phase 4 Plan 03: Keep and dismiss in the vault store Summary

**Keep and Dismiss now really write your notes through the Store, and Undo reverses them.**

- **Keep:** a source card's `suggested: true` becomes `suggested: false`. Only that word changes. With an anchor, Keep also puts a `^id` on the line that prompted the search, or reuses the id that line already has. It then records `prompted-by: "{note}#^{id}"` in the card.
- **Dismiss:** a source card moves into `.tapestry/trash/`. Dismiss refuses any note without a `source:` key.
- **Undo:** both commands report the files they changed, so the Phase 3 whole-file undo needed no new code.

## Performance

- Start: 2026-10-23T02:19:50Z. End: 2026-10-23T02:27:20Z (about 7 min).
- Tasks: 3 of 3. Files: 6 modified, none created. Commits: 3 task commits.

## Final command shapes

```rust
pub struct KeptAnchor { pub prompting_rel: String, pub line: usize, pub base_hash: Option<u64> }
VaultCmd::CardKept { rel: String, base_hash: Option<u64>, anchor: Option<KeptAnchor> }
VaultCmd::CardDismissed { rel: String, base_hash: Option<u64> }
pub fn splice_source_keep(text: &str, prompted_by: Option<&str>) -> Result<Option<String>, SpliceError>
pub fn is_source_card(text: &str) -> bool
pub const SOURCE_KEYS: [&str; 2] = ["suggested", "prompted-by"];
```

## Accomplishments

- **`frontmatter::splice_source_keep`.** It is built like `splice_layout`:
  - No frontmatter, or nothing to change, gives `Ok(None)`. Unparseable frontmatter gives `Unparseable`.
  - `suggested: true` changes to `false` in its value bytes only. A string, a list or another non-boolean gives `Conflict("suggested")`. A value on the next line, or a key the line edit can't find, gives `KeyNotSpliceable("suggested")`.
  - With `prompted_by`, the value is JSON-quoted with `serde_json`, as `source_meta::render` does. It replaces the old value bytes (a null value is filled as `splice_layout` fills `x:`). With no `prompted-by` key, a new line goes just before the closing `---`, using the region's line ending.
  - The result is checked with `verify`, using `Want::Bool(false)` and `Want::Text`. Comments, unknown keys, CRLF and a BOM all survive.
- **`frontmatter::is_source_card`** uses the same rule as `source_meta::read`: a parsed `source` key holding a non-empty scalar. tapestry-vault cannot depend on source-meta, so the rule is copied here.
- **`Store::card_kept`** runs in this order:
  1. Reads the card fresh and checks its `base_hash`. A note that is not a source card only journals `CardKept`.
  2. With an anchor: refuses a card that names itself (`SameNote`), reads the prompting note fresh and checks its `base_hash`, then runs `blocks::insert_anchor` with the Store's id generator. A refusal maps to `WriteError::Block`, as `InsertAnchor` does.
  3. Runs `splice_source_keep` with `"{prompting_rel}#^{id}"`.
  4. Only now writes anything: the prompting note first, and only when the anchor is new, then the card. If the card write fails, the prompting note's original text is written back.
  5. Journals `CardKept` once.

  The result is `Outcome { files: [prompting?, card?], written, id }`.
- **`Store::card_dismissed`** runs in this order:
  1. Reads the card and checks its `base_hash`.
  2. Gives `NotFound(rel)` for a note without a `source` key, before anything is touched.
  3. Calls `move_to_trash`, then journals `CardDismissed { path }` and `NoteDeleted { path, trashed_as }`, plus the link delta that `restore` journals for a trashed note.
  4. Returns `FileChange { before: Some(text), after: None }`.
- `card_event`, the old journal-only path, is removed.
- `KeptAnchor` is exported at the crate root.

## Task Commits

1. **Task 1 (tracer): Keep flips `suggested`, through the splice, the Store and the journal:** `fd1b3d2` (feat)
2. **Task 2: Keep anchors provenance on the prompting line:** `69bff78` (feat)
3. **Task 3: Dismiss trashes only source cards:** `9a4c4db` (feat)

Tracer gate (auto mode): after Task 1, I re-ran the tracer `<verify>` (`store card_kept`, `frontmatter source_keep`, `watch`) end-to-end. It passed before Task 2 started.

## Existing tests changed

- `crates/vault/tests/watch.rs`: the `CardKept` call now passes `{ rel, base_hash: None, anchor: None }`. It still targets Welcome.md, so it still only journals.
- `crates/vault/tests/store.rs`: `card_events_append_without_note_writes` was updated to the new shapes in Task 1 so it compiled. Task 3 deleted it, replacing it with the `card_kept_*` and `card_dismissed_*` tests. `grep -c` now prints 0.

## TDD Gate Compliance

Each task wrote its tests first and ran them to an intentional RED before the implementation. Following the plan's per-task pathspec commit instructions, each task was committed once as `feat(04-03)`, with tests and code together. There are no separate `test(04-03)` commits, as in 04-02. RED evidence:

- **Task 1:** I added stubs so the code compiled: `splice_source_keep` returning `Ok(None)`, the new command fields, and the old journal-only handler.
  - All 3 `source_keep_*` tests failed on their assertions (for example `left: Ok(None) right: Err(Conflict("suggested"))`).
  - `card_kept_flips_suggested_and_returns_the_file` failed on the byte comparison, because the card still held `suggested: true`.
  - `card_kept_conflict_writes_nothing` failed on the `Conflict` match.
  - `card_kept_on_a_plain_note_only_journals` passed against the stub. That is expected: it pins the journal-only behavior the stub already had.
- **Task 2:** with `KeptAnchor` exported but the anchor still ignored, all 5 new tests failed on their assertions.
- **Task 3:** with dismiss still journal-only, all 3 `card_dismissed_*` tests failed on their assertions.
- `gsd check tdd-red-evidence` parses TAP output, not cargo's. So the RED evidence is recorded here, as in 04-02.

## Decisions Made

- I followed A3: Keep flips `suggested` to `false` rather than deleting the line. `source_meta::read` treats both forms as kept.
- I followed A4: the commands gained `base_hash` and `anchor` fields.
- A quoted `prompted-by` value whose closing quote the line edit cannot see, such as `"a #b"`, where ` #` looks like a comment, gives `KeyNotSpliceable`. Editing only part of it would leave the rest of the old value behind.
- Repeating a keep writes nothing, but it still journals `CardKept`. This is consistent with the plan's "None → journal only".

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 2 - Missing critical] A card cannot be its own prompting note.**
- **Found during:** Task 2.
- **Issue:** If `prompting_rel` named the card itself, both texts would be computed from the same base and the card write would silently overwrite the inserted `^id`.
- **Fix:** A case-insensitive comparison returns `WriteError::SameNote` before anything is read or written. This mirrors `add_link`. The check is in `card_kept_anchor_conflict_writes_nothing`.
- **Files modified:** `crates/vault/src/store.rs`, `crates/vault/tests/store.rs`
- **Commit:** `69bff78`

**2. [Rule 2 - Missing critical] A partial quoted `prompted-by` edit is refused.** See Decisions. It is covered in `source_keep_refuses_unspliceable_forms`. Commit: `fd1b3d2`.

**3. TDD commit granularity.** One commit per task, following the plan's commit instructions (see TDD Gate Compliance).

**Total deviations:** 2 auto-fixed (both missing safety checks) plus 1 note on commit granularity. **Impact:** no change to scope. Every truth and prohibition in the plan is covered by a passing test.

## Coordination

- Claims: `tools/claims/claim add crates/vault/src/frontmatter.rs crates/vault/src/store.rs crates/vault/src/lib.rs crates/vault/tests/frontmatter.rs crates/vault/tests/store.rs crates/vault/tests/watch.rs --lock whole -m "04-03 CR-1/CR-2 keep and dismiss"`. The only other claims on `crates/vault` came from the ended, dormant session core-b7, so they did not block. All six were released after Task 3 with `tools/claims/claim release …`, and they now check free.
- Human questions: I appended **#38** to `.context/HUMAN-QUESTIONS.md` (untracked, not committed). It covers the flip instead of deleting the line (A3), the new command fields (A4), the one-way `prompted-by: "{rel}#^{id}"` convention, Dismiss refusing notes without a `source` key, and keeps that are journaled again.
- No manifest or lock changes. `git show --format= --name-only fd1b3d2 69bff78 9a4c4db -- Cargo.lock crates/vault/Cargo.toml` prints nothing. `serde_json` was already a vault dependency.

## Suite Results

| Command | Result |
|---|---|
| `cargo test -p tapestry-vault --offline --test store card_kept` | 8 passed |
| `cargo test -p tapestry-vault --offline --test frontmatter source_keep` | 3 passed |
| `cargo test -p tapestry-vault --offline --test store card_dismissed` | 3 passed |
| `cargo test -p tapestry-vault --offline --test store insert_anchor` | 1 passed |
| `cargo test -p tapestry-vault --offline --test watch` | 3 passed |
| `cargo test -p tapestry-vault --offline` | all ok, 0 failed (store 42, frontmatter 37) |
| `cargo build --workspace --offline` | Finished, no errors |
| `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline && cargo build -p tapestry-canvas -p tapestry-canvas-app --offline` | 369 passed, 0 failed, 2 ignored (already ignored before this plan); build Finished |

The workspace build prints two dead-code warnings, both in `apps/canvas/src/vault_host.rs`: `Command::Rescan` and `request_rescan`. This plan does not touch that file, so they are out of scope.

## Known Stubs

None.

## Threat Flags

None. T-04-13 to T-04-16 are mitigated as the threat register specifies, and no new surface was added. Dismiss only renames into `.tapestry/trash/` and never unlinks.

## Next Phase Readiness

Ready for 04-01 (wave 2, the plan that writes `Cargo.lock`), then 04-04 to 04-06. The host can now emit real `CardKept { anchor }` and `CardDismissed { base_hash }` commands. 04-05 adds the dismissed-ledger append and remove on the vault thread, keyed off these `FileChange`s.

## Self-Check: PASSED

- All 6 files in key-files exist.
- Commits `fd1b3d2`, `69bff78` and `9a4c4db` exist on `ws/core`.
- The acceptance greps pass:
  - `pub fn splice_source_keep` and `pub struct KeptAnchor` each appear once.
  - `insert_anchor(` appears in `card_kept` as well as the existing call sites.
  - `KeptAnchor` appears in lib.rs.
  - `move_to_trash(` appears in `card_dismissed`.
  - `fn card_events_append_without_note_writes` is counted 0 times.
