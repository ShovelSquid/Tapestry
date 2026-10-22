---
phase: 02-shell
plan: "05"
reviewed: 2026-10-22T17:30:00Z
depth: standard
scope: "git diff e5fb82c..41a0e10 -- apps/canvas/src/shell.rs (commits 8c354c6, e4373e2, 6c84c92, f52fb8e)"
files_reviewed: 1
files_reviewed_list:
  - apps/canvas/src/shell.rs
findings:
  critical: 0
  warning: 1
  info: 5
  total: 6
status: issues_found
---

# Phase 02 Plan 05: Code Review Report

**Reviewed:** 2026-10-22T17:30:00Z
**Depth:** standard
**Files Reviewed:** 1
**Status:** issues_found

## Summary

I reviewed the 02-05 gap-closure diff to `apps/canvas/src/shell.rs`, which adds:

- `GraphCamera::center`, `zoom` and `world_to_screen`
- `note_world_center` and `folder_world_centers`
- `WorkspaceMarker` and `workspace_markers`
- the `CAMERA_*` constants
- the `resolve_navigation` refactor
- marker painting in `workspace()`
- six `camera_*` tests

I traced the surrounding code: `NavigationTarget::new`, `navigation_target`, `palette_entries`, `VaultIndex::build` placement, and the main.rs `Navigate` call sites. I also ran `cargo test -p tapestry-canvas-app --offline camera`, and all 6 tests pass.

What checks out:
- The transform is right. The focus point maps exactly to `canvas.center()` because `(world - center) = 0` before the cast.
- `folder_world_centers` uses the same contained set as the old filter. For "a/b/c" it counts the note under "a", "a/b" and "a/b/c". Root notes count only under "".
- The zoom clamp and the non-finite fallback behave as specified.
- The f64-to-f32 overflow path cannot send inf or NaN to the painter.
- The root folder is excluded consistently in the explorer, the palette and the markers.

The one real defect is in the design: the camera caches its world centre at the moment you select something, and the vault watcher then changes the snapshot under it. Everything else is Info.

## Warnings

### WR-01: The camera centre is a stale copy from selection time, so the "selected item at the centre" promise breaks after any vault refresh

**File:** `apps/canvas/src/shell.rs:305-311, 327-334, 410-425` (consumer: `workspace()` at 2516)

**Issue:** `GraphCamera::center()` and `zoom()` read `focus.center` and `focus.scale`. Those values are copied out of the snapshot once, in `navigate()`. `workspace_markers()` places every marker from the *current* `view.snapshot`, but it still sets `focused` by key match against the old target.

`vault_host` runs a live file watcher (vault_host.rs:1, 72, 318-333), so the snapshot changes without anyone selecting anything. This patch is the first to let those stale values drive the whole picture:

- **Focused note moves on disk.** Example: the note gains or edits `x:`/`y:` frontmatter, or its Folder.md `world-x`/`world-y`/`world-scale` changes. Its ink "focused" dot is now drawn away from `canvas.center()`, or dropped as off-canvas. Another note's faint dot can sit at the centre. The title label still names the old target.
- **Folder centroid shifts.** A note is added to, removed from or moved within a focused folder that has no Folder.md world point. The centroid changes, but the camera stays on the old one.
- **Focused note or folder is deleted.** The camera stays centred on a ghost point and keeps the old zoom.
- **Vault switch.** The new vault is drawn offset by a world point from the old vault, at the old vault's zoom. Any note or folder whose key happens to match is painted as focused, but not at the centre.

This breaks the plan's must-have truth: "the world point a marker is drawn at and the world point the camera centres on come from the same helpers ... so a selected item lands at the centre by construction". That is only true in the frame where you made the selection. The prior review's IN-04 was cosmetic, a stale title. With 02-05 it becomes a SHELL-06 correctness problem.

**Fix:** In each frame, resolve the focus target against the snapshot being drawn. Fall back to the cached value only if the target no longer resolves, or clear the focus in that case. For example, in `workspace_markers` (and anywhere else the camera is applied to a view):

```rust
// Re-resolve against the snapshot being drawn so centre and markers share one source.
let live = camera
    .focus
    .as_ref()
    .and_then(|focus| resolve_navigation(view, &focus.target));
let camera = GraphCamera { focus: live };
let camera = &camera;
// ... existing placement through camera.world_to_screen(...)
```

Alternatively, add `GraphCamera::refresh(&mut self, view: &VaultView)` and have main.rs call it when the snapshot generation or root changes. If a target no longer resolves, set `focus = None`, which also closes IN-04. Add a test that navigates to a note, rebuilds the view with that note's frontmatter `x` changed, and asserts that the focused marker is still at `canvas.center()`.

## Info

### IN-01: Case-variant duplicate keys produce more than one ink "focused" mark

**File:** `apps/canvas/src/shell.rs:425, 447-450`

**Issue:** `index.notes` and `index.folders` are keyed by the case-sensitive `rel`, but `focused` compares lowercased keys. If a vault has `Notes/A.md` and `Notes/a.md`, or folders `Research` and `research`, both markers are flagged `focused` and both are painted in ink. This can happen on a case-sensitive filesystem or in a vault synced from one. It breaks the UI-SPEC rule that the selected item is the only focal mark. `position()` moves only the first one to the end, and the camera centres on whichever entry `resolve_navigation`'s `.find` hits first. The ambiguity in resolution predates this patch, but the duplicate ink mark is new.

**Fix:** Mark `focused` by exact `rel` identity. One way is to store the resolved `rel` in `ResolvedNavigation` and compare `note.rel == focus.rel` rather than comparing keys.

### IN-02: A non-finite focus centre silently recentres on the origin and drops the focused mark

**File:** `apps/canvas/src/shell.rs:305-311, 339-344`

**Issue:** A finite frontmatter rect can still overflow in `note_world_center`, e.g. `x: 1.7e308` with `w: 1.7e308` gives `x + w/2 = inf`. A folder centroid sum can also overflow. In either case `center()` returns `[0,0]`, so the camera shows the origin while the title names the selected note. The focused marker sits at inf, so it is culled and no ink mark is drawn. This is safe, since nothing non-finite reaches the painter, but the result looks broken and nothing reports it. The test `camera_zoom_is_clamped_and_bad_scales_fall_back_to_one` locks this behaviour in.

**Fix:** Accept it and document it for the stub. Or have `navigate()` return `false` when the resolved centre is non-finite, so the camera keeps its previous focus.

### IN-03: The non-finite marker test cannot tell the `is_finite` guard from the bounds check

**File:** `apps/canvas/src/shell.rs:422, 1951-1970`

**Issue:** `Rect::contains` already returns false for inf and NaN, because every comparison with them is false. `camera_markers_skip_off_canvas_and_non_finite_positions` would therefore still pass with the `is_finite` check removed. T-02-12 says this test covers the non-finite path, but in practice the test exercises only the bounds check. Behaviour is correct today.

**Fix:** Optional. Unit-test `world_to_screen` directly, for example asserting that `!camera.world_to_screen(canvas, [1e300, 0.0]).x.is_finite()`, so the overflow mapping is pinned down independently. Or note in a comment that `contains` is the real guard.

### IN-04: Duplicated test fixture

**File:** `apps/canvas/src/shell.rs:1724-1740, 1836-1851`

**Issue:** `two_note_view()` repeats the body of `view_of()` with fixed arguments.

**Fix:** `fn two_note_view() -> VaultView { view_of(&["", "Research"], vec![scanned("Research/Alpha.md"), scanned("Research/Beta.md")]) }`.

### IN-05: The new code adds rustfmt drift

**File:** `apps/canvas/src/shell.rs` (test module, e.g. the `fn marker<'a>(...)` signature and the long `assert!` lines in the camera tests)

**Issue:** `rustfmt --check --edition 2024` reports 28 diff hunks in the file now, against 17 at `e5fb82c`, so this patch adds 11. This is style only, but it makes a later `cargo fmt` diff noisy.

**Fix:** Run `cargo fmt -p tapestry-canvas-app` when shell.rs is next claimed.

---

_Reviewed: 2026-10-22T17:30:00Z_
_Reviewer: Claude (gsd-code-reviewer)_
_Depth: standard_
