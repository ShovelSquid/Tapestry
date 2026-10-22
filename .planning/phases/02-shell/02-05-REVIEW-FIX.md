---
phase: 02-shell
plan: "05"
fixed_at: 2026-10-22T00:00:00Z
review_path: .planning/phases/02-shell/02-05-REVIEW.md
iteration: 1
findings_in_scope: 2
fixed: 2
skipped: 0
status: all_fixed
---

# Phase 02 Plan 05: Code Review Fix Report

**Fixed at:** 2026-10-22
**Source review:** .planning/phases/02-shell/02-05-REVIEW.md
**Iteration:** 1

**Summary:**
- Findings in scope: 2. These are WR-01, plus IN-03, which the orchestrator asked for as an optional trivial fix.
- Fixed: 2
- Skipped: 0
- Left alone on purpose: IN-01, IN-02, IN-04 and IN-05. They are out of scope for this run.

## Fixed Issues

### WR-01: The camera centre is a stale copy from selection time

**Files modified:** `apps/canvas/src/shell.rs`, `apps/canvas/src/main.rs`
**Commit:** f8debbb
**Applied fix:**
- `ResolvedNavigation` now records `root`, which is the vault root the target was resolved in.
- New `GraphCamera::refresh(&mut self, view)` re-resolves the focus target against the current snapshot. It sets `focus = None` in three cases:
  - the target no longer resolves (deleted note or folder)
  - the view has no snapshot
  - the snapshot's root differs from the focus root (vault switch)

  The last case stops a key that matches in another vault from showing as focused.
- New `GraphCamera::live(&self, view)` returns a refreshed copy and leaves the stored camera unchanged.
- `workspace_markers` places markers through `camera.live(view)`. `workspace()` draws markers and the title from the live camera. As a result, the centre, the focused marker and the title all come from the snapshot being drawn. This also fixes the stale title noted in the earlier review's IN-04.
- `main.rs` change: one additive line, `self.graph_camera.refresh(&view);`, placed just before `shell::workspace(...)`. This makes the stored focus clear when its target disappears. Without it, a deleted target would come back as focused once it reappeared.
- Regression tests in `shell.rs`:
  - `camera_focus_follows_a_note_moved_in_a_new_snapshot`: Alpha gets `x`/`y` frontmatter in a new snapshot. Its focused marker and the ink dot stay at `canvas.center()`, and after `refresh` the camera centre is the moved point.
  - `camera_focus_follows_a_folder_centroid_that_shifts`: adding a far note moves the folder centroid, and the focused folder marker stays centred.
  - `camera_focus_clears_when_the_target_is_deleted`: no marker is focused and no ink mark is painted. `refresh` clears the focus, the focus stays cleared when the note returns, and a view with no snapshot also clears it.
  - `camera_focus_does_not_carry_into_another_vault_with_the_same_key`: the same keys under a different root do not show as focused, and `refresh` resets the camera to its default.
- Checked against the old code: with the live re-resolve removed from `workspace_markers`, the three marker tests (moved note, shifted centroid, vault switch) fail. With it in place, all of them pass.

**Status:** fixed. This is a logic change, so the developer should check that clearing the focus on a vault switch, even when reopening at the same canonical root, is the behaviour they want. Reopening the same root keeps the focus.

### IN-03: The non-finite marker test cannot tell the `is_finite` guard from the bounds check

**Files modified:** `apps/canvas/src/shell.rs`
**Commit:** 255ab5d
**Applied fix:** `camera_markers_skip_off_canvas_and_non_finite_positions` now asserts directly that `world_to_screen` maps `[1e300, 0]`, `[0, NaN]` and Far.md's world centre to non-finite screen coordinates. This tests the overflow mapping on its own, separately from the `Rect::contains` bounds check. It is a test-only change.

## Verification

- All builds and tests ran in the main checkout (`/Users/kaelencook/Tapestrees/core`, branch `ws/core`), not in an isolated worktree, as the orchestrator instructed.
- `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline`: every suite passed. The canvas app ran 91 passed and 2 ignored; the camera tests went from 6 to 10.
- `cargo build -p tapestry-canvas -p tapestry-canvas-app --offline`: succeeded. There are no warnings in `shell.rs`. The two remaining warnings were already there before this work and are in `vault_host.rs` (`Rescan`, `request_rescan`).

---

_Fixed: 2026-10-22_
_Fixer: Claude (gsd-code-fixer)_
_Iteration: 1_
