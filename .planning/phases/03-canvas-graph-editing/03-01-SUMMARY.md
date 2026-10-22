---
phase: 03-canvas-graph-editing
plan: "01"
subsystem: vault
tags: [rust, layout, frames, fnv1a, frontmatter, f64]

requires:
  - phase: 01-vault-core
    provides: "layout::stable_point/normalize_rel/place_free, frontmatter::splice_layout, Store SetFolderWorld, VaultIndex"
provides:
  - "layout::Frame (ROOT, to_root, from_root) and per-folder f64 frame chain via layout::folder_frames"
  - "layout::folder_regions (16x16 lattice, centre cell reserved) and layout::subfolder_slots (8x4 band below parent cards), both FNV-1a path-hash only"
  - "Region/slot/scale constants (REGION_LATTICE, REGION_CELL, SUB_SCALE, SLOT_*, MIN/MAX_LEVEL_SCALE, MAX_SALT_TRIES)"
  - "frontmatter::format_key_num and WORLD_SCALE_DECIMALS (world-scale keeps 6 decimals in splice, no-op check and verify)"
  - "FolderMeta.world_xy / FolderMeta.world_scale read key by key; VaultIndex::folder_frames"
  - "nested-vault fixture (A, A/B, A/B/C, Topic, Empty) and common::temp_nested_vault"
affects: [03-02, 03-04, 03-08, canvas camera, folder move]

actuals:
  tokens: 5554
  tasks: 2
  commits: 2
plan_head_before: ef9496314c2aabf8011c41c9bdc8d314fe30b64f

tech-stack:
  added: []
  patterns:
    - "Folder-local coordinates; only folder_frames relates folders (root = (x, y) + scale * local, f64)"
    - "Deterministic placement: normalized path + salted FNV-1a, sorted processing, rehash on collision, bounded fallback walk"
    - "Per-key number precision in the frontmatter splice"

key-files:
  created:
    - crates/vault/tests/fixtures/nested-vault/ (9 files)
  modified:
    - crates/vault/src/layout.rs
    - crates/vault/src/frontmatter.rs
    - crates/vault/src/index.rs
    - crates/vault/tests/common/mod.rs
    - crates/vault/tests/store.rs
    - crates/vault/tests/index.rs
    - crates/vault/tests/frontmatter.rs

key-decisions:
  - "Folder.md convention (one-way door, HUMAN-QUESTIONS #23): world-x/world-y = folder origin in parent-local units, world-scale = scale relative to parent (default 1 top-level, 0.25 per nesting level)"
  - "world-scale written with up to 6 decimals; other layout keys keep 1"
  - "A folder whose nearest present ancestor is the root is placed as a top-level folder (lattice region, default scale 1)"
  - "subfolder_slots fallback scans rows from the top of the band and continues below it, so it fills free band cells before leaving the band"
  - "Stored level scales: non-finite or <= 0 take the depth default; finite positive clamp to [0.01, 4.0]"

patterns-established:
  - "Golden layout values are pinned literals, never recomputed from the code under test"

requirements-completed: []

coverage:
  - id: D1
    description: "A world-scale written by the Store (0.015625, 0.25) reads back exactly through scan, index and frames; partial Folder.md keys honoured"
    requirement: "CANV-08"
    verification:
      - kind: integration
        ref: "crates/vault/tests/store.rs#folder_world_scale_survives_store_scan_and_frames"
        status: pass
      - kind: integration
        ref: "crates/vault/tests/index.rs#folder_meta_reads_partial_world_keys"
        status: pass
    human_judgment: false
  - id: D2
    description: "Top-level folder regions are deterministic, distinct, skip the centre cell and survive lattice overflow"
    requirement: "CANV-07"
    verification:
      - kind: unit
        ref: "crates/vault/src/layout.rs#folder_regions_are_stable_distinct_and_skip_the_centre_cell"
        status: pass
      - kind: unit
        ref: "crates/vault/src/layout.rs#region_collisions_rehash_in_sorted_order"
        status: pass
    human_judgment: false
  - id: D3
    description: "Subfolder slots depend only on sibling paths; bad stored values cannot break the frame chain"
    requirement: "CANV-08"
    verification:
      - kind: unit
        ref: "crates/vault/src/layout.rs#subfolder_slots_depend_only_on_sibling_paths"
        status: pass
      - kind: unit
        ref: "crates/vault/src/layout.rs#folder_frames_sanitize_bad_values"
        status: pass
    human_judgment: false
  - id: D4
    description: "world-scale keeps 6 decimals in splice_layout and its verify guard; re-writing the same value is a no-op"
    verification:
      - kind: unit
        ref: "crates/vault/tests/frontmatter.rs#world_scale_precision_is_kept_and_no_op_detected"
        status: pass
    human_judgment: false
  - id: D5
    description: "Folder.md coordinate convention acceptable to Kaelen before 03-08 writes it into notes"
    verification: []
    human_judgment: true
    rationale: "One-way design choice about user note contents; logged as HUMAN-QUESTIONS #23 (non-blocking)"

duration: 6min
completed: 2026-10-22
status: complete
---

# Phase 3 Plan 01: Per-folder f64 frames Summary

**Each folder now has a single f64 frame to the root. It comes from the folder's Folder.md world keys, read one key at a time, or else from a salted FNV-1a hash of its path (top-level folders on a lattice, subfolders in a slot band). world-scale now keeps 6 decimals, so 0.25 and 0.015625 read back exactly instead of being rounded to 0.3 and 0.**

## Performance

- **Duration:** about 6 min
- **Started:** 2026-10-22T21:59:00Z
- **Completed:** 2026-10-22T22:04:16Z
- **Tasks:** 2
- **Files modified:** 16 (7 source/test files, 9 fixture files)

## Accomplishments

- `layout::Frame` with `ROOT`, `to_root` and `from_root`, plus `folder_regions`, `subfolder_slots` and `folder_frames`. Parents are processed first and missing parents are skipped (a folder hangs from its nearest present ancestor). Everything is plain f64 with no new dependency.
- `frontmatter::format_key_num` and `WORLD_SCALE_DECIMALS = 6`. They are used for the written line, the no-op comparison and the `verify` read-back. `format_num` itself is unchanged.
- `FolderMeta.world_xy` and `FolderMeta.world_scale` are read independently (both must be finite). `world` keeps its old all-three meaning. Added `VaultIndex::folder_frames()`.
- Bad values are handled: NaN, 0 or negative scales fall back to the depth default, scales are clamped to [0.01, 4.0], and a non-finite world-x/world-y falls back to the hashed place. Both fallback walks are bounded by the folder count.
- Nested fixture vault plus `common::temp_nested_vault`.

## Chosen constants

`REGION_LATTICE = 16`, `REGION_CELL = 6000.0`, `REGION_SALT = 0x5245_4749_4f4e`, `SUB_SCALE = 0.25`, `SLOT_BAND = 2000.0`, `SLOT_CELL = 1200.0`, `SLOT_COLUMNS = 8`, `SLOT_ROWS = 4`, `SLOT_SALT = 0x534c_4f54`, `MIN_LEVEL_SCALE = 0.01`, `MAX_LEVEL_SCALE = 4.0`, `MAX_SALT_TRIES = 64`, `WORLD_SCALE_DECIMALS = 6`.

## Pinned goldens

These were captured once from the Task 1 implementation and pinned as literals in `crates/vault/src/layout.rs` tests.

- `folder_regions(["Topic", "A", "Empty", "Research", "Zeta"])`: A (-12000, -6000), Empty (-18000, -42000), Research (-24000, -48000), Topic (18000, -30000), Zeta (-42000, -30000).
- `subfolder_slots(["A/B", "A/D", "A/E"])`: A/B (0, 4400), A/D (-3600, 3200), A/E (-3600, 5600).

## Task Commits

1. **Task 1 (tracer): a folder scale written by the Store comes back exactly as a frame through scan and index.** Commit `f3b8fa8` (feat). The test was written first and failed to compile (RED: missing `Frame`, `SUB_SCALE` and `folder_frames`), then passed (GREEN). For the tracer gate in auto mode, verify was re-run end to end after the commit and passed before expanding.
2. **Task 2: region and slot rules are deterministic and bad stored values cannot break the frame chain.** Commit `26ac5c0` (test, includes the `level_scale` hardening). `folder_frames_sanitize_bad_values` failed before the fix (Zero → 0.0) and passed after it. The region/slot golden tests and the index/frontmatter tests passed against the Task 1 implementation, which they pin.

Both commits used pathspec commits, and `git show --stat HEAD` listed only plan paths. No Cargo.toml or Cargo.lock change.

## Files Created/Modified

- `crates/vault/src/layout.rs`: frame model, regions, slots, constants and 4 new tests
- `crates/vault/src/frontmatter.rs`: `format_key_num` and `WORLD_SCALE_DECIMALS`; splice and verify format by key
- `crates/vault/src/index.rs`: split world keys and `VaultIndex::folder_frames`
- `crates/vault/tests/common/mod.rs`: `temp_nested_vault`
- `crates/vault/tests/store.rs`: `folder_world_scale_survives_store_scan_and_frames`
- `crates/vault/tests/index.rs`: `folder_meta_reads_partial_world_keys`
- `crates/vault/tests/frontmatter.rs`: `world_scale_precision_is_kept_and_no_op_detected`. The `golden` helper now compares with `format_key_num`, and the `world_keys_splice_like_card_keys` expectation was corrected from `world-scale: 0.3` to `world-scale: 0.25`.
- `crates/vault/tests/fixtures/nested-vault/`: Welcome.md, A/Alpha.md, A/Beta.md, A/B/B.md, A/B/Delta.md, A/B/C/Gamma.md, Topic/Topic.md, Topic/Notes.md, Empty/.keep

## Decisions Made

- In `round_to`, a value so large that multiplying by 10^decimals overflows is printed as it is (it has no fraction left). This keeps `format_key_num` free of `inf` output and exponent form.
- A folder whose nearest present ancestor is the root is treated as top-level. Scan always lists intermediate folders, so this only matters for hand-built inputs.
- After `MAX_SALT_TRIES`, the `subfolder_slots` fallback scans row by row from the first band row and continues below the band. The plan's wording ("next free cell row by row below the band") allows either reading, and this one stays compact.
- `ring_cells` orders each ring by (distance², j, i), so the region fallback is deterministic.

## Deviations from Plan

None. The plan was executed as written. The only edit to an existing expectation is the planned `0.3 → 0.25` correction. One clippy `type_complexity` warning on new code was fixed with a `StoredWorld` alias before the Task 1 commit.

## Issues Encountered

- The first `git commit -- $P` failed because zsh does not word-split variables. I re-ran it with explicit paths and nothing was committed by the failed attempt.
- `cargo fmt --check` reports drift that was already in the untouched parts of `frontmatter.rs`. I did not reformat the whole file because that is out of scope.

## Claims

`tools/claims/claim add crates/vault/src/frontmatter.rs crates/vault/src/index.rs crates/vault/src/layout.rs crates/vault/tests --lock whole -m "03-01 folder frames"`. The only other claims on crates/vault belonged to dormant core-b7 sessions, which do not block. All four claims were released at the end of the plan ("0 claims left").

## Human Questions

Item **#23** was added to `.context/HUMAN-QUESTIONS.md`. It covers the Folder.md coordinate convention (a one-way door) and records that #20 is superseded. It is non-blocking.

## Verification

- `cargo test -p tapestry-vault --offline --test store folder_world_scale_survives_store_scan_and_frames`: ok
- `cargo test -p tapestry-vault --offline --lib layout`: 5 passed (the 4 new tests plus `placement_and_normalization_are_stable`)
- `cargo test -p tapestry-vault --offline --test index folder_meta_reads_partial_world_keys`: ok
- `cargo test -p tapestry-vault --offline --test frontmatter world_scale_precision_is_kept_and_no_op_detected`: ok
- `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline`: exit 0, 232 tests passed, no failures
- `cargo build -p tapestry-canvas -p tapestry-canvas-app --offline`: Finished, no errors

## User Setup Required

None.

## Next Phase Readiness

03-02 (camera and re-parenting on the app side) can use `VaultIndex::folder_frames()`, `Frame::to_root` and `Frame::from_root`, and the nested fixture. CANV-07 and CANV-08 are not marked complete here, because the folder move (03-08) and rendering (03-04/03-08) are still to come.

---
*Phase: 03-canvas-graph-editing*
*Completed: 2026-10-22*

## Self-Check: PASSED
