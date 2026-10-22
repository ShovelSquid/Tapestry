---
phase: 03-canvas-graph-editing
plan: "02"
subsystem: canvas
tags: [rust, egui, glam, camera, f64, hit-testing, spike]

requires:
  - phase: 03-canvas-graph-editing
    provides: "03-01 layout::Frame chain, VaultIndex::folder_frames, nested-vault fixture"
provides:
  - "apps/canvas space module: camera, frames, pick, test_support"
  - "Camera {focus, center, zoom}: to_screen/from_screen (+ f64 screen_delta/from_delta), px_per_local, pan_by, zoom_at, reparent, fill, update_focus, fit_folder, centered_on"
  - "Fly (0.3 s ease-out cubic, log-space zoom) and ease_out_cubic"
  - "Frames::build over VaultIndex::folder_frames with parent/children/depth and padded own-local bounds; rect_in_parent, screen_rect, nearest, is_folder_note"
  - "visible() draw-order list and pick() -> Hit {Card(part), FolderHeader, Empty{folder, local}}; Lod by card screen height"
affects: [03-04, 03-05, 03-06, 03-07, 03-08]

actuals:
  tokens: 15340
  tasks: 3
  commits: 3
plan_head_before: 7aef060b04357b4a7389586acdd70016f628cf0a

tech-stack:
  added: []
  patterns:
    - "f64 camera maths, offset difference taken first, one f32 cast of the final screen delta"
    - "Re-parenting the camera keeps numbers bounded at depth; focus switch is invisible"
    - "One visible list in draw order; pick walks it in reverse (no per-card widgets)"

key-files:
  created:
    - apps/canvas/src/space/mod.rs
    - apps/canvas/src/space/camera.rs
    - apps/canvas/src/space/frames.rs
    - apps/canvas/src/space/pick.rs
    - apps/canvas/src/space/test_support.rs
  modified:
    - apps/canvas/src/main.rs

key-decisions:
  - "REACH_FILL 0.7: at MAX_ZOOM a child that cannot reach ENTER_FILL is entered once it fills 0.7 (fixture A/B/C needs zoom 8.34 > MAX_ZOOM 8 to reach 0.85); kept above EXIT_FILL so it cannot oscillate (HUMAN-QUESTIONS #24)"
  - "The 1e-9 round trip is asserted on the f64 path (screen_delta/from_delta); through egui's f32 Pos2 the loss is the final cast only, at most 5.1e-4 px on screen"
  - "Card rects beyond MAX_LOCAL 1e12 local units are left out of folder bounds, so one bad note cannot blow up a frame and cull its siblings"
  - "A camera whose focus folder disappears falls back to the nearest existing ancestor, keeping centre and zoom (non-finite values reset)"

patterns-established:
  - "Camera tests check the f64 transform at 1e-9 and the f32 screen point in px"

requirements-completed: []

coverage:
  - id: D1
    description: "World to screen to world round-trips at depths 0-8 with 1e6 root offsets; the scanned fixture round-trips at depth 3"
    requirement: "CANV-01"
    verification:
      - kind: unit
        ref: "apps/canvas/src/space/camera.rs#round_trip_at_depths_zero_to_eight_with_far_offsets"
        status: pass
      - kind: unit
        ref: "apps/canvas/src/space/camera.rs#round_trip_through_the_scanned_nested_vault_at_depth_three"
        status: pass
    human_judgment: false
  - id: D2
    description: "Re-parenting moves no card on screen; enter/exit hysteresis never oscillates; in past enter and out past exit restores the camera"
    requirement: "CANV-08"
    verification:
      - kind: unit
        ref: "apps/canvas/src/space/camera.rs#reparent_changes_no_card_screen_rect"
        status: pass
      - kind: unit
        ref: "apps/canvas/src/space/camera.rs#hysteresis_holds_focus_near_the_thresholds"
        status: pass
    human_judgment: false
  - id: D3
    description: "Pan has no drift, zoom keeps the point under the pointer and is clamped, fly lands exactly"
    requirement: "CANV-01"
    verification:
      - kind: unit
        ref: "apps/canvas/src/space/camera.rs#pan_one_pixel_a_thousand_times_has_no_drift_at_depth_three"
        status: pass
      - kind: unit
        ref: "apps/canvas/src/space/camera.rs#zoom_at_keeps_the_point_under_the_pointer"
        status: pass
      - kind: unit
        ref: "apps/canvas/src/space/camera.rs#fly_eases_out_and_lands_exactly"
        status: pass
    human_judgment: false
  - id: D4
    description: "One pick() resolves the depth-3 card and its parts, folder headers and the deepest empty folder; the visible list culls and orders"
    requirement: "CANV-01"
    verification:
      - kind: unit
        ref: "apps/canvas/src/space/pick.rs#pick_finds_the_depth_three_card_and_round_trips"
        status: pass
      - kind: unit
        ref: "apps/canvas/src/space/pick.rs#empty_points_resolve_to_the_deepest_folder_frame"
        status: pass
      - kind: unit
        ref: "apps/canvas/src/space/pick.rs#visible_list_culls_and_orders"
        status: pass
      - kind: unit
        ref: "apps/canvas/src/space/pick.rs#lod_follows_card_screen_height"
        status: pass
    human_judgment: false
  - id: D5
    description: "Zoom feel: MAX_ZOOM 8 with REACH_FILL 0.7 versus a higher zoom cap"
    verification: []
    human_judgment: true
    rationale: "Feel-only tuning; logged as HUMAN-QUESTIONS #24 (non-blocking)"

duration: 12min
completed: 2026-10-22
status: complete
---

# Phase 3 Plan 02: Space camera, re-parenting and pick Summary

**The app now has a `space` module with an f64 camera over the 03-01 folder frames. Focus switches between folders with 0.85/0.55 hysteresis and no visible change, a fly-to runs in 0.3 s, and one `visible()`/`pick()` pair resolves cards, card parts, folder headers and the deepest empty folder. The camera maths round-trips to within 1e-9 at depths 0 to 8 with root offsets of 1e6.**

## Performance

- **Duration:** about 12 min
- **Started:** 2026-10-22T22:06:57Z
- **Completed:** 2026-10-22T22:19:00Z
- **Tasks:** 3
- **Files:** 6 (5 created, 1 modified)

## Accomplishments

- `Camera { focus, center, zoom }` maps a point to the screen as `canvas.center + ((g.off - f.off) + g.scale*p - f.scale*center) * (zoom / f.scale)`. The offsets are subtracted first. `screen_delta` and `from_delta` are the f64 core, and `to_screen` and `from_screen` wrap them for egui.
- `reparent` changes the focus folder without moving anything on screen (worst case under 1e-6 px in f64; the f32 points stay within 1e-3 px). `update_focus` first exits while the focus fills less than 0.55, then enters the deepest chain of children that hold the canvas centre and fill at least 0.85 (or at least REACH_FILL at MAX_ZOOM). A focus folder that no longer exists falls back to its nearest existing ancestor.
- `zoom_at` keeps the point under the pointer fixed, clamps the zoom, and ignores NaN, infinite, zero or negative factors and NaN pointer positions. `pan_by`, `fit_folder` and `centered_on` are in place, plus `Fly` with ease-out cubic timing, a linear centre and a log-space zoom. A fly ends exactly on its target.
- `Frames::build` wraps `VaultIndex::folder_frames()` and adds parent, children, depth and own-local bounds, computed deepest folder first. It has no placement rule of its own. Folder.md notes are never cards.
- `visible()` lists everything in draw order: for each folder its frame, its header, its child folders, then its cards by rel with the raised card last. Root cards come after every folder. Subtrees that are off-canvas, under 4 px or non-finite are culled whole. `pick()` walks the list in reverse and has no per-card widgets.

## Constants

- **Camera** (`camera.rs`): `MIN_ZOOM 0.02`, `MAX_ZOOM 8.0`, `ENTER_FILL 0.85`, `EXIT_FILL 0.55`, `FLY_SECONDS 0.3`, `WHEEL_ZOOM_RATE 0.002`, and `REACH_FILL 0.7` (added, see Deviations).
- **Frames** (`frames.rs`): `FRAME_PAD 48.0`, `HEADER_BAND 64.0`, `EMPTY_W 960.0`, `EMPTY_H 640.0`, and `MAX_LOCAL 1e12` (added).
- **Pick** (`pick.rs`): `LOD_BLOCK_PX 8.0`, `LOD_TITLE_PX 40.0`, `CULL_PX 4.0`, `RESIZE_ZONE_PX 16.0`, `CARD_PAD 12.0`, `TITLE_ROW 24.0`.

Fixture fills: entering A from the root needs zoom 0.348, A/B from A needs 0.388, and A/B/C from A/B needs 8.34, which is over MAX_ZOOM.

## Measured worst round-trip error

These come from `deep_chain_view(8, 1e6)`, with the camera fitted to each level and every card corner of that level and all deeper levels checked.

| Focus depth | Fit zoom | f64 error / max(1,\|p\|) | Through the f32 Pos2 (screen px) |
|---|---|---|---|
| 0 | 0.02 (clamped) | 5.4e-10 | 5.1e-4 |
| 1 | 0.131 | 7.8e-12 | 4.6e-5 |
| 2 | 0.121 | 7.8e-12 | 4.8e-5 |
| 3 | 0.094 | 6.3e-15 | 4.6e-5 |
| 4 | 0.084 | 4.8e-13 | 4.0e-5 |
| 5 | 0.110 | 1.0e-13 | 4.0e-5 |
| 6 | 0.177 | 1.3e-14 | 3.9e-5 |
| 7 | 0.127 | 7.6e-15 | 4.2e-5 |
| 8 | 1.935 | 5.9e-17 | 1.9e-5 |

## f32 cast sites

- `camera.rs` `to_screen`: `d.x as f32, d.y as f32` is the only cast of camera maths.
- `pick.rs`: `px_per_local as f32` is stored on `Drawn`, and `HEADER_BAND as f32 * ppl` / `(CARD_PAD + TITLE_ROW) as f32 * px_per_local` size the header band and title zone. These are screen-px sizes, not positions.
- `from_screen` and `reparent` contain no f32 casts. `from_screen` widens the egui point to f64 before subtracting the canvas centre.

## No layer transform

The space draws in plain screen coordinates: every rect in `visible()` is already in screen px. So egui text, IME and widget hit testing (including the in-card `TextEdit` in 03-06) need no `Scene` and no `set_transform_layer`. The space module contains neither.

## Task Commits

1. **Task 1 (tracer): a point in the depth-3 folder of the scanned nested vault round-trips.** Commit `2926fb5` (feat). The tests were written first and failed to compile (RED: no `Camera`, `Frames` or `Rect`), then passed (GREEN). For the tracer gate in auto mode, verify was re-run end to end after the commit and passed before expanding.
2. **Task 2: zoom, pan, re-parenting with hysteresis, and fly-to.** Commit `d11807d` (feat). A probe was run first to measure the fills and errors, and was then removed. One test-script slip was fixed: ×40 from zoom 0.02 gives 0.8, not the clamp, so ×1000 is now used.
3. **Task 3: one visible list and one pick().** Commit `1976426` (feat). The tests were written first (RED: no `visible`, `pick`, `Drawn` or `lod_for_height`), then implemented (GREEN).

All three were pathspec commits, and `git show --stat HEAD` listed only plan paths. No Cargo.toml or Cargo.lock change.

## Decisions Made

See key-decisions above. Also:
- Header band: the top `HEADER_BAND` local units of a frame, cut at the frame bottom.
- The `Lod` on Frame and Header items is taken from their own rect height.
- `fit_folder` on an unknown rel uses its nearest existing ancestor. `centered_on` on an unknown folder focuses the root.
- `Frames::nearest` and `local_rect_on_screen` were added as shared helpers.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] The fixture's deepest folder could not be entered by zooming**
- **Found during:** Task 2
- **Issue:** From A/B, A/B/C fills at most 0.815 of the canvas at MAX_ZOOM 8, short of ENTER_FILL 0.85 (it would need zoom 8.34). Any one-card subfolder at the default 1/4 scale has the same problem on an 800×600 canvas. Because of this, the plan's "±1% around A/B/C's frame" script could not run.
- **Fix:** Added `REACH_FILL 0.7`. When the zoom is at MAX_ZOOM, a child that holds the centre and fills at least 0.7 is entered. Since 0.7 is above EXIT_FILL 0.55, it cannot flicker. The hysteresis test runs the plan's ±1% enter/exit scripts and the in-and-out restore on A → A/B, where 0.85 is reachable. It also proves that A/B/C is entered once at max zoom, stays put through ±1% steps, and exits once below 0.55.
- **Files modified:** apps/canvas/src/space/camera.rs
- **Commit:** d11807d (logged as HUMAN-QUESTIONS #24, non-blocking)

**2. [Rule 1 - Bug] The 1e-9 round trip is not reachable through egui's f32 Pos2**
- **Found during:** Task 2
- **Issue:** `to_screen` returns an f32 point, so the round trip through it is limited by f32 screen precision. At depth 0 with 1e6 offsets, that is about 0.93 local units (relative) at level 8, which is 5e-4 px on screen. The plan's literal `from_screen(to_screen(p))` within 1e-9 holds only for dyadic cases such as the Task 1 fixture.
- **Fix:** Added f64 `screen_delta`/`from_delta`, which `to_screen`/`from_screen` now wrap. The depth 0-8 test asserts 1e-9 × max(1, |p|) on the f64 path and at most 1e-3 px through the f32 point. The Task 1 test still uses `to_screen`/`from_screen` as written.
- **Files modified:** apps/canvas/src/space/camera.rs
- **Commit:** 2926fb5, d11807d

**3. [Rule 2 - Critical] Bad card values could cull a whole folder**
- **Found during:** Task 1
- **Issue:** A card at x 1e300 would stretch its folder's bounds, so the frame would go non-finite and the whole subtree (its normal cards included) would be culled.
- **Fix:** Card rects that are non-finite or beyond `MAX_LOCAL` 1e12 are left out of bounds. Such a card is still dropped from `visible()`, because its screen rect is non-finite. This is covered by `visible_list_culls_and_orders`.
- **Commit:** 2926fb5

**4. Minor**
- `deep_chain_view` and `Frames::screen_rect` landed in Task 1's commit, not Tasks 2 and 3. Task 3 did not modify frames.rs.
- An extra test, `update_focus_recovers_a_missing_folder`, covers threat T-03-06.
- `pick`'s parameters use the imported `Rect`/`Pos2` names, so the signature fits on one line for rustfmt.
- `#[allow(clippy::wrong_self_convention)]` is on `from_delta`/`from_screen` (the plan's names).

## Threat model

- T-03-05 (extreme card values): mitigated by non-finite screen rects being dropped, `MAX_LOCAL` keeping such rects out of bounds, and whole-subtree culling (`visible_list_culls_and_orders`).
- T-03-06 (zoom input and lost focus): mitigated by ignoring bad factors and pointers, clamping the zoom, and falling back to the nearest ancestor (`zoom_at_keeps_the_point_under_the_pointer`, `update_focus_recovers_a_missing_folder`).
- No new surface beyond the plan's threat model.

## Claims

`tools/claims/claim add apps/canvas/src/space --lock whole -m "03-02 camera spike"` and `tools/claims/claim add apps/canvas/src/main.rs -m "03-02: mod space; line only"`. Both paths were free beforehand (the whole-crate claims on apps/canvas are held by dormant core-b7 sessions). Both were released after the Task 3 commit.

## Human Questions

Item **#24** was added to `.context/HUMAN-QUESTIONS.md`. It asks whether REACH_FILL at the zoom cap is preferred over raising MAX_ZOOM. It is non-blocking.

## Verification

- `cargo test -p tapestry-canvas-app --offline space::`: 13 passed (the 12 planned tests plus `update_focus_recovers_a_missing_folder`)
- `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline`: 245 passed, 0 failed, 2 ignored (pre-existing)
- `cargo build -p tapestry-canvas -p tapestry-canvas-app --offline`: Finished, no errors
- The existing shell.rs `camera_`/`navigation_` tests are untouched: 12 passed
- `cargo clippy -p tapestry-canvas-app --tests`: no warnings in `space/`
- All acceptance greps pass: `mod space;` sits between shell_input and swarm; the to_screen and pick signatures, the 6 constants and the 7 functions are present; there is no Scene, set_transform_layer or ui.interact; and there is no Cargo change.

## Known Stubs

None that block the goal. `CardPart::Body { line: None }`, `CardPart::Port` and `Hit::Edge`/`EdgeLabel` are planned seams that 03-07 fills in. The module-level `#![allow(dead_code)]` in `space/mod.rs` is removed by 03-04.

## Next Phase Readiness

03-04 can paint `visible()` through this camera and replace the shell.rs stub camera. The update order is `zoom_at`/`pan_by`, then `update_focus` once per frame after input. CANV-01 and CANV-08 are not marked complete, because rendering (03-04) and folder moves (03-08) are still to come.

---
*Phase: 03-canvas-graph-editing*
*Completed: 2026-10-22*

## Self-Check: PASSED
