---
phase: 02-shell
plan: "05"
subsystem: ui
tags: [egui, camera, workspace, navigation, gap-closure]

requires:
  - phase: 02-shell
    provides: "GraphCamera::navigate / resolve_navigation, explorer and palette NavigationTarget actions (02-02), workspace() and workspace_overlay_rects (02-02, 02-04)"
  - phase: 01-vault
    provides: "VaultIndex notes with placed rects, FolderMeta.world from Folder/Folder.md"
provides:
  - "GraphCamera::center / zoom / world_to_screen: screen = canvas.center() + (world - center) * zoom"
  - "note_world_center and folder_world_centers, shared by resolve_navigation and the workspace markers"
  - "WorkspaceMarker + workspace_markers UI-state function (notes and non-root folders, focused last, off-canvas and non-finite dropped)"
  - "workspace() paints markers through the camera; the selected note or folder lands at canvas.center()"
  - "CAMERA_MIN_ZOOM 0.05, CAMERA_MAX_ZOOM 20.0, CAMERA_MARKER_MARGIN 24.0"
affects: [03-canvas, SHELL-06, 02-VERIFICATION]

plan_head_before: e5fb82cfe465d7fc514809a1098fa904dd00458d
actuals:
  tokens: 6043
  tasks: 2
  commits: 4

tech-stack:
  added: []
  patterns:
    - "One world-to-screen transform on the stub camera; every painted mark goes through it"
    - "Camera target and painted marker read the same world-position helper, so selection centres by construction"
    - "Headless egui paint test: Context::run_ui + FullOutput.shapes, clearing textures_delta before drop"

key-files:
  created: []
  modified:
    - apps/canvas/src/shell.rs

key-decisions:
  - "02-05: The workspace draws every indexed note (dot) and non-root folder (ring) through GraphCamera::world_to_screen; the selected item is the only ink mark, the old fixed accent dot at the canvas centre is gone"
  - "02-05: ResolvedNavigation.scale keeps the raw Folder.md world-scale; only GraphCamera::zoom sanitizes it (1.0 for non-finite/zero/negative, else clamped to [0.05, 20])"
  - "02-05: folder_world_centers is one pass over notes (O(notes x folder depth)); a folder's centroid counts descendant notes, the root counts only root notes"

patterns-established:
  - "Read-only stub camera: no pan/zoom input; Phase 3 replaces it with the spike-designed camera"

requirements-completed: [SHELL-06]

coverage:
  - id: D1
    description: "Selecting a note in the explorer or palette moves the camera so its marker is at canvas.center() and every other marker shifts by the same offset"
    requirement: SHELL-06
    verification:
      - kind: unit
        ref: "apps/canvas/src/shell.rs#camera_two_targets_place_the_same_world_point_differently"
        status: pass
      - kind: unit
        ref: "apps/canvas/src/shell.rs#camera_selecting_a_note_moves_it_to_the_canvas_center_and_moves_the_rest"
        status: pass
      - kind: automated_ui
        ref: "apps/canvas/src/shell.rs#camera_workspace_paints_the_selected_note_at_the_canvas_center"
        status: pass
    human_judgment: false
  - id: D2
    description: "Selecting a folder centres its marker (Folder.md world point, else descendant centroid) and matches resolve_navigation"
    requirement: SHELL-06
    verification:
      - kind: unit
        ref: "apps/canvas/src/shell.rs#camera_folder_targets_center_their_marker_and_match_navigation"
        status: pass
    human_judgment: false
  - id: D3
    description: "Vault layout values cannot break the transform or painter (zoom clamp, non-finite centre fallback, off-canvas and non-finite markers dropped)"
    verification:
      - kind: unit
        ref: "apps/canvas/src/shell.rs#camera_zoom_is_clamped_and_bad_scales_fall_back_to_one"
        status: pass
      - kind: unit
        ref: "apps/canvas/src/shell.rs#camera_markers_skip_off_canvas_and_non_finite_positions"
        status: pass
    human_judgment: false
  - id: D4
    description: "Native look of the moving dots and rings on a real multi-folder vault"
    verification:
      - kind: other
        ref: "TAPESTRY_SHOT=target/shell-camera.png:0.5 cargo run -p tapestry-canvas-app --offline"
        status: pass
    human_judgment: true
    rationale: "The default world/vault is empty, so the screenshot shows a blank graph; logged as HUMAN-QUESTIONS #20 (non-blocking)"

duration: 5min
completed: 2026-10-22
status: complete
---

# Phase 2 Plan 05: SHELL-06 Camera Gap Closure Summary

**The graph workspace now places a dot for every indexed note and a ring for every non-root folder through one stub-camera transform, `screen = canvas.center() + (world - focus.center) * zoom`. Selecting a note or folder in the explorer or Cmd-K moves its mark to the centre and moves everything else with it.**

## Performance

- **Duration:** about 5 min
- **Started:** 2026-10-22T16:58:10Z
- **Completed:** 2026-10-22T17:02:48Z
- **Tasks:** 2 (both TDD: RED then GREEN commits)
- **Files modified:** 1

## Accomplishments

- Closed the 02-VERIFICATION.md blocker "No world-to-screen transform exists, so there is no camera to move". `workspace()` now reads `GraphCamera.focus` through `world_to_screen`.
- Added a numeric two-target test. It shows the same world point lands at different screen points under Alpha and Beta, and the difference equals their world offset. Each target maps exactly to `canvas.center()`.
- Added a headless egui paint of `workspace()`. With Alpha selected, an ink r=5 circle sits at (400, 300) and a FAINT r=3 circle sits at Beta's point. After switching to Beta, the ink circle is again at (400, 300) and Alpha's faint circle has moved.
- Folder targets centre their ring. A `Folder.md` world point and scale are honoured within the zoom clamp, and nested folders count their descendants' notes.
- Hardened against vault data. A non-finite, zero or negative world-scale gives zoom 1.0. A finite scale is clamped to [0.05, 20]. A non-finite centre falls back to the origin. Marks outside the canvas plus 24 px, or with non-finite positions, never reach the painter.

## Task Commits

1. **Task 1 (tracer): selecting a note moves it to the workspace centre**
   - RED `8c354c6`: `test(02-05)`, 3 failing tests plus stubs that reproduce the gap. The paint test failed on the old red r=4 dot at the centre.
   - GREEN `e4373e2`: `feat(02-05)`, camera transform, `note_world_center`, `workspace_markers`, `workspace()` painting.
   - Tracer gate: verify re-run green (camera, navigation, screenshot), so the plan expanded.
2. **Task 2: folder markers and transform hardening**
   - RED `6c84c92`: `test(02-05)`, 3 failing tests, the `scanned_text` helper, the `CAMERA_*` constants, and a `folder_world_centers` stub.
   - GREEN `f52fb8e`: `feat(02-05)`, `folder_world_centers`, the clamped zoom and centre, folder rings, and the off-canvas filter.

**Plan metadata:** see the final `docs(02-05)` commit.

## Test Results

| Test | Result |
|------|--------|
| camera_two_targets_place_the_same_world_point_differently | ok |
| camera_selecting_a_note_moves_it_to_the_canvas_center_and_moves_the_rest | ok |
| camera_workspace_paints_the_selected_note_at_the_canvas_center | ok |
| camera_folder_targets_center_their_marker_and_match_navigation | ok |
| camera_zoom_is_clamped_and_bad_scales_fall_back_to_one | ok |
| camera_markers_skip_off_canvas_and_non_finite_positions | ok |

- `cargo test -p tapestry-canvas-app --offline navigation`: both existing navigation tests ok, unchanged.
- `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline`: all suites ok. Canvas-app has **87 passed** (81 baseline + 6), 2 ignored. Canvas has 21 passed. Vault: 9 unit plus 104 integration passed.
- `cargo build -p tapestry-canvas -p tapestry-canvas-app --offline`: ok, with no warnings from `src/shell.rs`. The two pre-existing `vault_host.rs` dead-code warnings (`Rescan`, `request_rescan`) are not from this plan.
- Screenshot: `TAPESTRY_SHOT=target/shell-camera.png:0.5 cargo run -p tapestry-canvas-app --offline` exited 0 with no panic and closed by itself. It wrote a non-empty `target/shell-camera.png` (run after both tasks). The default vault is empty, so the graph area is blank.

## Files Created/Modified

- `apps/canvas/src/shell.rs`:
  - `GraphCamera::center`, `zoom`, `world_to_screen`
  - `CAMERA_MIN_ZOOM`, `CAMERA_MAX_ZOOM`, `CAMERA_MARKER_MARGIN`
  - `note_world_center`, `folder_world_centers`
  - `WorkspaceMarker`, `workspace_markers`
  - `resolve_navigation` now reads the shared helpers for notes and folders
  - `workspace()` paints the markers and no longer paints the fixed `crate::DOT` dot
  - six `camera_*` tests and the `scanned_text`, `two_note_view` and `view_of` test helpers

`main.rs` and `REQUIREMENTS.md` were not edited by the task commits.

## Decisions Made

- Focus marks use `crate::INK`: a filled r=5 dot for a note, a 1.5 px r=10 ring for a folder. Unfocused marks are FAINT: a filled r=3 dot for a note, a 1 px r=8 ring for a folder. The UI-SPEC reserves the accent colour, and no labels go on unfocused marks.
- The focused marker is moved to the end of the list so it paints on top.
- The headless paint test clears `FullOutput.textures_delta` before drop. epaint debug-asserts on an unapplied font-atlas delta when no renderer consumes it. `run_ui` itself works headless, so the plan's fallback was not needed.

## Deviations from Plan

None. The plan was executed as written. One note on TDD: the plan allowed RED "to fail to compile or fail". To get an intentional assertion-level RED, each RED commit added signature stubs that reproduce the gap: `world_to_screen` ignored the focus, `workspace_markers` returned empty, and `folder_world_centers` returned an empty map. The matching GREEN commit replaced each stub. The first headless RED run crashed in a fixture (the TexturesDelta drop assert), which counts as an invalid RED. I fixed the test helper before the RED commit.

**Total deviations:** 0. **Impact:** none.

## Known Limitations

- Phase 1's index lays out each folder's unpositioned notes from the same (0,0) anchor. Notes in different folders can therefore share world positions, and their dots and rings can overlap, until Phase 3 gives folders their own world regions (Phase 3 SC4). This plan draws the index's placement as it is and adds no folder offsets.
- Read-only stub camera: no pan or zoom input and no cards. Phase 3 replaces it with the camera its spike designs.
- `workspace_markers` iterates every note and computes `folder_world_centers` every frame, which is O(notes × depth). That is accepted for the stub (T-02-13), and Phase 3's LOD camera replaces it.

## Claims

- `tools/claims/claim add apps/canvas/src/shell.rs --lock whole -m "02-05 SHELL-06 gap: workspace draws through GraphCamera"` before editing. Released after the Task 2 GREEN commit ("0 claims left").

## Human Check (non-blocking)

Logged as `.context/HUMAN-QUESTIONS.md` #20: on a real multi-folder vault, select notes and folders from the explorer and Cmd-K, and confirm the dark dot or ring jumps to the centre and the other marks shift.

## Next Phase Readiness

All five Phase 2 plans have SUMMARYs. The phase is ready for re-verification of SHELL-06 (gsd-verifier).

## Self-Check: PASSED

- FOUND: apps/canvas/src/shell.rs (`fn world_to_screen`, `fn folder_world_centers`, `fn workspace_markers`, `fn note_world_center`)
- FOUND commits: 8c354c6, e4373e2, 6c84c92, f52fb8e
- All Task 1 and Task 2 acceptance greps re-run and passing. `git diff --stat -- apps/canvas/src/main.rs .planning/REQUIREMENTS.md` was empty before the metadata step.
