---
phase: 03-canvas-graph-editing
plan: "08"
subsystem: canvas-space
tags: [rust, egui, painter, folders, camera, breadcrumb, undo]
status: complete

requires:
  - phase: 03-canvas-graph-editing
    provides: "03-01 layout::folder_frames, FolderMeta world_xy/world_scale, VaultCmd::SetFolderWorld; 03-02 Camera (reparent, update_focus, fit_folder, Fly); 03-04 visible/pick, cards, quantize_pt; 03-05 gesture machine, overlays, outbox, undo entry_from and notices; 03-07 edges painted in a slot under the cards"
provides:
  - "space::folders: FrameState, paint_frame (depth fills, outline ladder, header name, separator, frame LOD, empty-folder hint), frame_fill, header_rect, content_rect, COPY_EMPTY_FOLDER, Crumb, CRUMB_MAX_CHARS, CRUMB_SEPARATOR, breadcrumb_segments, show_breadcrumb"
  - "space::frames: Frames::build_with(index, rect_of, folder_xy), origin_in_parent, level_scale, FolderFrame.has_cards"
  - "space::interact: Drag::MoveFolder, FolderAt, Place::folder, Interaction.folder_overlay, dragged_folder, CanvasIntent::FlyFit"
  - "Space: frames painted before edges and cards, folder selection and explorer sync, focus moved out of a dragged folder, header fly-fit, breadcrumb in the title slot, MoveFolder undo/redo"
affects: [phase-3-verification, 04, 999.2]

actuals:
  tokens: 21500
  tasks: 3
  commits: 3
plan_head_before: 19a4500a53468c828fc6be17067b827d821ede0e

tech-stack:
  added: []
  patterns:
    - "A dragged region is an override fed into the vault's own frame chain (Frames::build_with), so its subtree follows without a second placement rule"
    - "Screen-space chrome that must not reach canvas gestures lives in its own foreground egui Area (the breadcrumb, like the notice), so the canvas's layer check drops its clicks"

key-files:
  created:
    - apps/canvas/src/space/folders.rs
  modified:
    - apps/canvas/src/space/frames.rs
    - apps/canvas/src/space/interact.rs
    - apps/canvas/src/space/mod.rs
    - apps/canvas/src/space/cards.rs
    - apps/canvas/src/space/pick.rs
    - apps/canvas/src/space/undo.rs

key-decisions:
  - "A header drag moves the camera focus out of the dragged folder first (re-parent to its parent, no visual change) and update_focus is paused while the drag is live; otherwise the focus frame would move with the folder and nothing would appear to move"
  - "A header move selects the folder on release (as a card move selects the card); a drag back to the start writes nothing"
  - "The breadcrumb collapses as few middle segments as needed (those nearest the vault first) into one … segment; the vault and the current segment always stay"
  - "The breadcrumb follows the camera focus (UI-SPEC); a folder fitted by its larger side is often not the focus (HUMAN-QUESTIONS #34)"
  - "Test-only items (Gesture::Click, Space::selection, UndoStack::undo_len/redo_len, Frames::build, rect_in_parent) are #[cfg(test)] instead of carrying dead-code expectations"

patterns-established:
  - "Folder overlays follow the card overlay rules: kept while live or until the snapshot's Folder.md holds the written origin, dropped by a failed write (snap_back) or an undo/redo of that Folder.md (clear_overlays)"

requirements-completed: [CANV-07, CANV-08, CANV-09]

coverage:
  - id: D1
    description: "Drag a folder header: the whole region (cards, subfolders) moves through an overlay, and release writes one SetFolderWorld { folder, x, y, scale } into Folder/Folder.md (created when missing, other bytes kept); a click selects the folder, a drag back writes nothing, Esc snaps it back"
    requirement: CANV-07
    verification:
      - kind: unit
        ref: "space::interact::tests::folder_header_drag_writes_once_on_release; space::frames::tests::override_moves_a_folder_and_its_children"
        status: pass
      - kind: integration
        ref: "space::tests::{moving_a_folder_region_writes_folder_md_end_to_end, dragging_the_focus_folder_moves_it_and_not_the_rest}"
        status: pass
    human_judgment: false
  - id: D2
    description: "Folder frames: depth-alternating fills, outline ladder, header name with ellipsis and tooltip, separator, LOD under 48 px, 6 pt text floor, empty-folder hint with double-click create; root has no frame, Folder.md is no card"
    requirement: CANV-08
    verification:
      - kind: automated_ui
        ref: "space::folders::tests::{frames_paint_fill_outline_and_header_name, frame_fills_alternate_by_depth, frame_lod_drops_header_text_below_48_px}; space::tests::empty_folder_shows_the_hint_and_double_click_creates_there"
        status: pass
    human_judgment: false
  - id: D3
    description: "Subfolders sit in their slot inside their parent at parent scale × world-scale, untouched by card moves; zooming into one switches focus with no visual change (card rects within 1e-3 px) and no flicker; header double-click flies to fit"
    requirement: CANV-08
    verification:
      - kind: integration
        ref: "space::tests::{subfolders_draw_inside_their_parent_at_their_slot, zooming_into_a_subfolder_switches_focus_with_no_visual_change, header_double_click_fits_the_folder}"
        status: pass
    human_judgment: false
  - id: D4
    description: "Undo and redo of a folder move: a created Folder.md goes to the trash and comes back byte-identical; an existing Folder.md gets its exact bytes back"
    requirement: CANV-09
    verification:
      - kind: integration
        ref: "space::tests::undo_move_folder_restores_or_trashes_folder_md_end_to_end"
        status: pass
    human_judgment: false
  - id: D5
    description: "Breadcrumb in the Phase 2 title slot: vault then folders to the focus, cuts and middle collapse, clicks fly to fit"
    verification:
      - kind: unit
        ref: "space::folders::tests::{breadcrumb_lists_vault_then_folders_to_the_focus, breadcrumb_cuts_long_segments_and_collapses_the_middle}"
        status: pass
      - kind: automated_ui
        ref: "space::tests::{breadcrumb_click_flies_to_that_folder, breadcrumb_sits_in_the_title_slot_below_the_error_line}"
        status: pass
    human_judgment: false
  - id: D6
    description: "Nested sub-worlds at depths 1-3 look right natively: no jitter at the focus switch, crisp text, alternating fills"
    verification:
      - kind: automated_ui
        ref: "target/canvas-depth1.png, target/canvas-depth2.png, target/canvas-depth3.png"
        status: pass
      - kind: manual_procedural
        ref: ".context/HUMAN-QUESTIONS.md #33, #34"
        status: unknown
    human_judgment: true
    rationale: "Shimmer and jump at the focus switch are perceptual; the numeric half is the 1e-3 px focus-switch test"

duration: 20min
completed: 2026-10-23
---

# Phase 3 Plan 08: Folder regions and nested sub-worlds Summary

**Folders are now regions on the canvas. Each non-root folder draws a rounded frame with its name in a header band. Fills alternate by depth, so a subfolder always reads against its parent. Dragging a header moves the whole region, cards and subfolders included, and writes one `SetFolderWorld` into that folder's `Folder.md`. The move undoes and redoes. Zooming into a subfolder makes it the camera focus without changing a pixel. A breadcrumb at the top left names the focus path, and its segments fly to their folder.**

## Performance

- **Duration:** 20 min (2026-10-23T00:30:46Z to 00:51:10Z)
- **Tasks:** 3 / 3
- **Files:** 7 (1 created)

## Accomplishments

### Moving a region (CANV-07)

- **Frames with an override.** `Frames::build_with(index, rect_of, folder_xy)` swaps a dragged folder's `world-x`/`world-y` (parent-local units) into the vault's own `layout::folder_frames` chain. Its subfolders and cards follow without any second placement rule. `build` is `build_with(.., &|_| None)`. The new helpers are `origin_in_parent` (what `world-x/y` hold) and `level_scale` (what `world-scale` holds).
- **Gesture.** A press on `Hit::FolderHeader` that travels 6 px becomes `Drag::MoveFolder { folder, parent, grab, start, level_scale }`. Moves only update `Interaction.folder_overlay`.
  - On release, if the one-decimal origin changed, exactly one `Write(Edit(Op::MoveFolder))` goes out with `SetFolderWorld { folder, x, y, scale: level_scale }`, and the folder is selected.
  - A press and release under 6 px gives `Select(Some(Folder))`. A drag back to the start writes nothing. Esc (`Interaction::cancel`) drops a live move.
  - A middle-button drag on a header still pans.
- **Space.**
  - The folder overlay follows the card overlay rules. It stays while the drag is live, or until the snapshot's `Folder.md` holds the written origin. A failed write or an undo of that `Folder.md` drops it.
  - The cursor is Grab over a header and Grabbing while dragging. Clicking a header selects the folder and returns it in `select_in_explorer`.
  - Auto-pan also runs during a folder drag.
  - If the camera focus is inside the dragged folder, it first re-parents up to the folder's parent (no visual change). `update_focus` is paused for the rest of the drag.
- **Store behaviour, end to end.** At root zoom 0.1, dragging A's header by (+200, +100) px moves every A card, A/B and A/B/C by exactly that much on screen (1e-3). Release creates `A/A.md` with `created`, `world-x` / `world-y` = old origin + (2000, 1000) and `world-scale: 1`, and the rebuilt frame sits there. Dragging Topic rewrites `world-x: 12000` → `14000` and `world-y: -6000` → `-5000` and adds `world-scale: 1`. "Topic folder note." and every other byte stay the same.

### Frames and sub-worlds (CANV-08)

- **`paint_frame`.**
  - Fill and corners: radius `16 × px per local` clamped to 2-16 px; fill FRAME_FILL at odd depths and PAPER at even depths.
  - Outline: idle 1.0 RULE_LINE, header hover 1.2 MUTED, selected or dragged 1.6 INK.
  - Header band: 64 local units tall. The name is at `quantize_pt(26 × ppl)` in the title family, INK, inset 16 local units, vertically centred, one row ending in `…`. The full name shows as a tooltip on hover. A 1 px RULE_LINE separator runs under the band.
  - Frame LOD: under 48 px tall, only the fill and outline are drawn. Text under 6 pt is never drawn.
  - Empty folder (no cards and no subfolders): "Empty folder. Double-click here to add a note." centred in the content area, Body 14 × ppl quantized, FAINT.
- **Draw order.** Frames are painted from the visible list (parents before children) before the edge slot, so they sit under the edges and cards. The visible list is still walked from the root every frame with culling (research Pattern 1).
- **Header double-click.** It gives `CanvasIntent::FlyFit { folder }`, which flies to `fit_folder(frames, folder, canvas, 0.9)` in 0.3 s. A double-click on a frame body still creates a note there. Esc never moves the camera.
- **Focus.** `update_focus` runs once per frame in `prepare`, after input, never during a fly or a folder drag. In the zoom test, scripted wheel steps toward A/B/C's centre switch the focus from the root to A, then A/B, then A/B/C. At each switch, the card rects painted before it (same camera view, old focus) and after it agree within 1e-3 px. Then 50 steps of ±1% wheel around that zoom change the focus at most once.

### Folder-move undo (CANV-09)

A successful MoveFolder report pushes an `entry_from(Op::MoveFolder, outcomes)` entry, the same way the other edits do.

| Case | Undo | Redo | Checked by |
|------|------|------|------------|
| A moved, `A/A.md` created by the move | `A/A.md` goes to `.tapestry/trash/`, and A goes back to its hashed region | `A/A.md` comes back byte-identical | undo_move_folder_restores_or_trashes_folder_md_end_to_end |
| Topic moved (`Topic.md` existed) | `Topic.md`'s exact bytes come back | forward again | same test |

The notices read "Undid move folder." and "Redid move folder.".

### Breadcrumb

- **Segments.** `breadcrumb_segments(vault_name, focus, max_width, measure)` gives the vault name, then each folder from the root to the focus. Targets are `Some("")`, `Some("A")`, …, and only the last segment is current.
  - A segment over 24 characters is cut to 23 plus `…`, with the full name as its tooltip.
  - When the row is wider than the slot, the fewest middle segments needed (those nearest the vault first) collapse into one `…` segment. It has no target, and its tooltip lists the hidden names joined by " › ". The vault and current segments always stay.
- **Painting.** `show_breadcrumb` draws 14 pt label buttons in a foreground `egui::Area`, so the canvas never sees their clicks. The current segment is INK; ancestors are MUTED and underlined on hover. Separators are FAINT. A hovered segment that has a target shows the PointingHand cursor.
- **Placement.** The breadcrumb sits in `workspace_overlay_rects(canvas, partial, true).1`: (16, 16) inset, below the partial-error line when that line shows. The vault name is the last part of the snapshot root's path. There is no breadcrumb until a snapshot exists. A click flies to `fit_folder(.., 0.9)`; the vault segment fits the root bounds, which hold all top-level content.

### Depth screenshots (ROADMAP SC5)

The plan's three commands, each run on a fresh copy of the fixture in `target/tmp/nested-vault`; each window closed by itself.

| Shot | What it shows |
|------|---------------|
| `target/canvas-depth1.png` (GOTO=A) | A's frame fitted to 90% of the height: a tall FRAME_FILL region with the selected 1.6 INK outline and a header separator line. Alpha and Beta are Title-LOD outlines near the top, with no text at this zoom. A/B's PAPER frame sits inside A, near the bottom (fills alternate). The Alpha → Gamma curve runs down to A/B's corner, and Welcome's curve to Alpha enters from the right. A's header name is under the 6 pt floor, so it is not drawn. The breadcrumb reads only "nested-vault": the frame is tall and narrow, so the focus stays at the root (#34). |
| `target/canvas-depth2.png` (GOTO=A/B) | A/B's PAPER frame, selected, fitted to the height, against A's FRAME_FILL ground. Delta is a small Title-LOD card at the top left, A/B/C a small block at the bottom right, and the Alpha → Gamma curve comes in from above. The breadcrumb again reads "nested-vault" (#34). No text inside the frames at this zoom. |
| `target/canvas-depth3.png` (GOTO=A/B/C) | C fills the view in a FRAME_FILL frame with a large, crisp "C" header and its separator. The Gamma card text is sharp: the title, "Gamma is three folders deep." with a FAINT `^g1`, and "Another Gamma paragraph." The Alpha connection enters at Gamma's first line. The breadcrumb reads "nested-vault › A › B › C" with C current. |

No jitter is visible in any still. The zoom-through feel is logged for Kaelen as #33.

## Task Commits

1. **Task 1 (tracer): drag a folder header to move its region, stored in Folder.md**: `b6639a7` (feat). In auto mode the tracer gate re-ran the four verify commands; they passed, so the plan continued.
2. **Task 2: folder frame chrome, subfolder slots, invisible focus switch, folder-move undo**: `a57cca3` (feat)
3. **Task 3: breadcrumb in the title slot, depth screenshots, phase gate**: `e5157e9` (feat)

The ledger was reset to `19a4500` (current HEAD at start). The stored value was `9187bfd`, from before the ws/research merge, so measuring from it would have counted the research stream's commits.

## Verification

- `cargo test -p tapestry-canvas-app --offline space::interact::tests::folder_header_drag_writes_once_on_release`: ok.
- `cargo test -p tapestry-canvas-app --offline space::tests::moving_a_folder_region_writes_folder_md_end_to_end`: ok.
- `cargo test -p tapestry-canvas-app --offline space::`: 116 passed. This includes every behavior test named in the plan, plus `dragging_the_focus_folder_moves_it_and_not_the_rest` and `header_rect_and_content_rect_follow_the_local_bands`.
- `cargo test -p tapestry-canvas-app --offline space::camera`: 8 passed (the 03-02 re-parent and hysteresis tests).
- `cargo test -p tapestry-vault --offline --test store set_folder_world`: ok.
- `shell_workspace_title_and_partial_error_do_not_overlap`: ok.
- Depth screenshots 1-3: each PNG was written and non-empty, and each app closed by itself. `git status --short -- crates/vault/tests/fixtures/nested-vault` is empty.
- **Phase gate.** `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline` passes: every suite ok, canvas-app 203 passed and 2 ignored. `cargo build -p tapestry-canvas -p tapestry-canvas-app --offline` passes, and `grep -c 'src/space/'` on the build output is 0.
- Acceptance greps:
  - `SetFolderWorld {` at the release write in `interact.rs`.
  - One `pub fn build_with(` in `frames.rs`.
  - No `format!("world-` or `push_str("world-` in `space/`.
  - One "Empty folder. Double-click here to add a note." line in `folders.rs`.
  - `FlyFit` in both `interact.rs` and `mod.rs`.

## Deviations from Plan

1. **[Rule 1 - Bug] Dragging the focus folder.** When the camera focus is the dragged folder or inside it, the focus frame moves with the overlay, so nothing appears to move and the grab point drifts. Fix: `focus_out_of_dragged_folder` re-parents up to the folder's parent when the drag starts, and `prepare` skips `update_focus` while a folder drag is live. Test: `dragging_the_focus_folder_moves_it_and_not_the_rest`. Commit `b6639a7`.
2. **`frames_paint_fill_outline_and_header_name` uses a small synthetic A.** The fixture's A frame is about 6800 local units tall (A/B's slot sits 2000 below), so at 600 px its name would be 2.3 pt, under the 6 pt floor. The test uses A with Alpha and Beta only, 600 px tall.
3. **End-to-end camera placement.** At zoom 0.1 the fixture's A frame is 680 px tall, taller than the 800×600 test canvas. `root_on` therefore puts the header 40 px below the canvas top. Subtree rects are compared from the frames (drawn or culled), not from the culled visible list.
4. **The focus-switch test pans A/B/C's centre to the canvas centre before zooming.** Without that, A/B/C never holds the canvas centre. It enters at MAX_ZOOM through REACH_FILL (A/B/C fills about 0.82 there).
5. **Existing tests updated for frames now being painted.** `card_text_is_laid_out_at_the_quantized_size` also allows the Display header size. `camera_selected_card_is_painted_at_the_canvas_center` checks only SHEET (card) rects. `double_click_emits_one_create_in_the_folder_under_the_pointer` now expects `FlyFit` for a header.
6. **Files outside `files_modified`.**
   - `cards.rs`: the DISPLAY_PT dead-code expectation was removed.
   - `pick.rs`: `Drawn.folder`/`depth` lost their expectations, now that frame painting reads them.
   - `undo.rs`: `undo_len`/`redo_len` became `#[cfg(test)]`.
   - All three were claimed for the plan.
7. **Signatures.**
   - `Place` gained `folder(rel) -> Option<FolderAt>`.
   - `Drag::MoveFolder` also carries `parent`.
   - `FolderFrame` gained `has_cards`.
   - `Frames::build` and `rect_in_parent` are now `#[cfg(test)]`.
   - The plan's Task 3 "Release this plan's claims" was done after the Task 3 commit.
8. **The depth-2 screenshot command ran twice.** The first run in a two-shot chained command wrote no PNG and printed nothing. A re-run of the plan's exact command wrote it. An earlier failed attempt (a zsh word-splitting mistake in my loop, which gave a bad path) panicked at `File::create` in main.rs's shot code; that was not an app bug.

There is no Rule 4 item.

## Known Limits

- A folder fitted by its larger side often does not become the camera focus, because focus entry uses the smaller side's fill (03-02). The breadcrumb then names only the vault, as in depth 1 and 2 (#34).
- The header tooltip shows the folder's name, not its full path.
- The collapsed `…` breadcrumb segment is not clickable (it has no target).
- Pre-existing, out of scope: the `unused mut` warning in `describe.rs`'s test and the `vault_host.rs` Rescan warnings. `.context/HUMAN-QUESTIONS.md` repeats items #28-#32 from earlier sessions; I left them as they are.

## Threat Flags

None. T-03-32..35 are mitigated as planned:
- Positions are written only through `SetFolderWorld` (`splice_layout` plus the verify guard; the Topic byte test).
- A created `Folder.md` goes through the Store's create path, and undo trashes it.
- Breadcrumb segments are cut at 24 characters with a middle collapse, header names are ellipsized, and header text is hidden under 48 px.
- Screenshots ran on a copy of the fixture.

## Human questions

- **#33:** the nested canvas check (the three PNG paths, zoom through A → B → C, header drag writing `world-x/world-y`, and the other gestures).
- **#34:** fitted folders and the breadcrumb focus (a design question with options).
- **#23:** the 03-01 one-way convention for Folder.md world keys, which this plan's gesture now writes.

## Claims

Under session core-b5, task "03-08 folder regions …", I claimed `space/folders.rs`, `frames.rs`, `interact.rs`, `mod.rs`, `pick.rs`, `cards.rs` and `undo.rs` (`--lock whole`). I released all seven by path after the Task 3 commit. The claims hook did not block any commit, although core-1e's dormant claims on `mod.rs` and `cards.rs` remain.

## Dead-code expectations in space/

None remain. `grep -rn "expect(dead_code" apps/canvas/src/space/` is empty.

## Self-Check: PASSED
