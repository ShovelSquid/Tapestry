---
phase: 03-canvas-graph-editing
plan: "05"
subsystem: canvas-space
tags: [rust, egui, gestures, undo, vault-store, notices]
status: complete

requires:
  - phase: 03-canvas-graph-editing
    provides: "03-03 ticketed write path (VaultHost::write/drain_reports, Outcome.files, VaultCmd::Restore, trash); 03-04 Space, cards, pick"
provides:
  - "space::interact: Gesture state machine (Press/Move/Release/DoubleClick/Click), CanvasIntent, WriteRequest/WriteKind/Op, Place trait, unique_untitled, create_note_request, auto_pan_velocity, MIN_CARD_W/H"
  - "space::undo: UndoEntry/entry_from, undo_cmd/redo_cmd (hash-guarded Restore), UndoStack (cap 100), Chord/chord"
  - "space::notice: Notice (3 s info / 6 s error, hover pause, 0.2 s fade, bottom-centre Area) and the UI-SPEC copy constants"
  - "Space::{apply_gesture, pump, on_report, undo, redo, new_note}, Sent (request + held undo entry), placement memo, overlay, SpaceOutput.select_in_explorer, empty-vault copy"
  - "PaletteAction::NewNote (Cmd-K New note); Cmd-Z/Cmd-Shift-Z on the graph route to the space"
affects: [03-06, 03-07, 03-08]

actuals:
  tokens: 25400
  tasks: 3
  commits: 4
plan_head_before: c59a164839900c29e9d49e33bc21b8e08b2e9b53

tech-stack:
  added: []
  patterns:
    - "Pure gesture state machine fed Gesture values; Space translates raw egui pointer events and only queues WriteRequests; main.rs pumps them to the worker"
    - "Undo entries are built only from Store-reported FileChange text and replayed as one hash-guarded Restore"
    - "Transient overlay per rel, cleared when a snapshot shows the written rect or the write fails"

key-files:
  created:
    - apps/canvas/src/space/interact.rs
    - apps/canvas/src/space/undo.rs
    - apps/canvas/src/space/notice.rs
  modified:
    - apps/canvas/src/space/mod.rs
    - apps/canvas/src/space/cards.rs
    - apps/canvas/src/space/test_support.rs
    - apps/canvas/src/main.rs
    - apps/canvas/src/shell.rs

key-decisions:
  - "Pan now runs through the gesture machine too (CanvasIntent::PanBy), so one press/move/release path serves pan, move and resize"
  - "A press counts only where the canvas is the top egui layer (layer_id_at is none, the canvas layer, or Background), so the notice, palette and floating explorer never start canvas gestures"
  - "Dragging a card selects it on release (and syncs the explorer); a folder-header drag pans until 03-08 adds folder moves"
  - "Edit batches that fail part-way still push an undo entry for the commands that applied; undo/redo failures other than Conflict keep the entry for another try"
  - "Space::pump returns the reports it handled (tests wait on them); main.rs ignores the return"

requirements-completed: [CANV-02, CANV-03, CANV-09]

coverage:
  - id: D1
    description: "Double-click empty canvas or a folder frame body creates one positioned Untitled note in that folder in a single CreateNote; the new card appears selected"
    requirement: CANV-02
    verification:
      - kind: unit
        ref: "apps/canvas/src/space/interact.rs#double_click_emits_one_create_in_the_folder_under_the_pointer"
        status: pass
      - kind: integration
        ref: "apps/canvas/src/space/mod.rs#double_click_on_empty_canvas_creates_a_note_end_to_end"
        status: pass
    human_judgment: false
  - id: D2
    description: "Card move and resize write one SetLayout on release only when the rounded rect changed; overlay holds until the snapshot or snaps back on failure; placement memo; auto-pan; click selects and syncs the explorer"
    requirement: CANV-03
    verification:
      - kind: unit
        ref: "space::interact::tests::{write_count_zero_per_drag_frame_one_on_release, write_count_zero_for_a_click, write_count_zero_for_a_drag_back_to_the_start, resize_clamps_to_the_minimum_card_size, moving_an_unpositioned_card_writes_x_and_y_only, auto_pan_ramps_to_800_px_per_second_at_the_edge}"
        status: pass
      - kind: integration
        ref: "space::tests::{placement_memo_keeps_unpositioned_cards_still, overlay_holds_until_the_snapshot_or_snaps_back_on_failure, clicking_a_card_selects_it_and_syncs_the_explorer_without_navigating, move_card_end_to_end_writes_layout_once_on_release, esc_snaps_a_live_move_back_then_clears_the_selection}"
        status: pass
    human_judgment: false
  - id: D3
    description: "Undo/redo of create, move and resize restore exact bytes; an outside edit makes undo write nothing and drop the entry; notices with UI-SPEC copy"
    requirement: CANV-09
    verification:
      - kind: unit
        ref: "space::undo::tests::{entry_merges_files_per_rel, undo_and_redo_restores_expect_the_other_side, chord_maps_cmd_z_and_cmd_shift_z}; space::notice::tests::notices_expire_fade_and_pause_on_hover"
        status: pass
      - kind: integration
        ref: "space::tests::{undo_and_redo_create_move_and_resize_end_to_end, undo_conflict_drops_the_entry_and_writes_nothing, nothing_to_undo_shows_no_notice, failed_create_and_move_show_their_copy}"
        status: pass
    human_judgment: false
  - id: D4
    description: "Drag/resize feel, cursors, auto-pan and notices in the native window"
    verification:
      - kind: automated_ui
        ref: "target/space-cards.png, target/space-grip.png"
        status: pass
    human_judgment: true
    rationale: "Pointer feel and cursor icons need a person at the native window (HUMAN-QUESTIONS #28)"

duration: 18min
completed: 2026-10-22
---

# Phase 3 Plan 05: Card editing Summary

**Cards can now be edited as objects. Double-clicking empty canvas creates a positioned `Untitled N.md` in the folder under the pointer. Cards move and resize with one frontmatter write on release. Cmd-Z and Cmd-Shift-Z undo and redo those edits by restoring the exact bytes the Store reported, with a bottom-centre notice for each.**

## Performance

- **Duration:** 18 min
- **Started:** 2026-10-22T23:18:00Z
- **Completed:** 2026-10-22T23:36:31Z
- **Tasks:** 3 / 3
- **Files modified:** 8 (3 created)

## Accomplishments

- **Create (CANV-02).** A double-click on empty canvas or a frame body sends one `CreateNote`. Its body already holds `x = click − 115`, `y = click − 75`, and the Store adds `created:`. The card is selected as soon as a snapshot contains it. Cmd-K "New note" creates at the canvas centre in the focus folder. A ready vault with no notes shows "This vault is empty" and its hint, centred.
- **Move and resize (CANV-03).** Drags change only the overlay, and release sends one `SetLayout` only when the one-decimal rounded rect changed. A computed card's resize also writes x/y, so it never jumps. Unpositioned cards keep their first computed placement for the session. The dragged card is drawn last. The canvas auto-pans in the 32 px edge band. Cursors are Grab, Grabbing and ResizeNwSe, and the resize grip hairlines show on hovered and selected cards.
- **Selection.** A card click returns `SpaceOutput.select_in_explorer`, and main.rs sets `explorer.selected` from it without navigating. Esc snaps a live move or resize back, and otherwise clears the selection.
- **Undo (CANV-09).** Entries come only from `Outcome.files`. Undo or redo sends one `Restore` that expects the hash of the side it replaces:
  - Undoing a create moves the note to `.tapestry/trash/`.
  - Undoing a move of a never-positioned card removes its x/y again.
  - If a file changed since, nothing is written, the entry is dropped, and the error notice shows.
- **Keys.** Cmd-Z on the graph goes to the space; marks keep Cmd-Z on the other destinations.

## Write-count results

| Test | Result |
|------|--------|
| write_count_zero_per_drag_frame_one_on_release (20 moves, 0 writes; 1 write on release at x 360) | ok |
| write_count_zero_for_a_click (< 6 px, returns Select only) | ok |
| write_count_zero_for_a_drag_back_to_the_start (out 200 px, back within 0.04) | ok |
| move_card_end_to_end_writes_layout_once_on_release (Beta +100/+40 at zoom 1, file x 400 / y 40, one FileChange, no second report within 300 ms) | ok |
| Store `unchanged_layout_is_not_written_and_bad_frontmatter_is_untouched` | ok |

## Undo coverage per op

| Op | Undo | Redo | Checked by |
|----|------|------|------------|
| create note | file to `.tapestry/trash/` (1 file there) | same bytes back | undo_and_redo_create_move_and_resize_end_to_end |
| move card (never positioned, Alpha) | fixture bytes back, rect None again | via the redo stack (same Restore mirror) | same test; undo_and_redo_restores_expect_the_other_side |
| resize card (Beta) | fixture bytes back, w/h None, same screen rect | same mirror | same test |
| any, after an outside edit | Conflict: nothing written, entry dropped, "Can’t undo: a note changed since. Your files were left as they are." | — | undo_conflict_drops_the_entry_and_writes_nothing |

Connect, edit description and remove connection come in 03-07; move folder comes in 03-08.

## Task Commits

1. **Task 1: double-click create, gesture machine, pump** — `b6979b2` (feat)
2. **Task 2: move/resize, memo, overlay, auto-pan, explorer sync, grip** — `ab5d16a` (feat)
3. **Task 3: undo/redo, notices, Cmd-Z routing, New note** — `6a53b05` (feat)

The ledger range `c59a164..HEAD` also contains `1f59756`, the orchestrator's backlog 999.2 docs commit, made mid-run. It is not plan work, so the plan made 3 of the 4 measured commits.

## Verification

- `cargo test -p tapestry-canvas-app --offline space::`: 59 passed.
- `cargo test -p tapestry-canvas-app --offline palette`: 13 passed, including `palette_lists_new_note_and_routes_it_to_the_graph`.
- `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline`: all passed (canvas-app 146 passed, 2 ignored).
- `cargo build -p tapestry-canvas -p tapestry-canvas-app --offline`: passes, with 0 warnings from `src/space/`.
- `TAPESTRY_SHOT=target/space-cards.png:0.5 cargo run -p tapestry-canvas-app --offline`: the app wrote the PNG and closed by itself. It shows the empty-vault heading and hint centred.
- An extra shot, `target/space-grip.png`, ran on a nested fixture copy with `TAPESTRY_GOTO=A/Beta.md`. Beta is selected with its corner grip.
- The space never writes files itself: `grep fs::write` in `space/` finds only `test_support::edit_outside`.

## Decisions Made

See key-decisions above. Design questions were answered with the plan and UI-SPEC defaults.

## Deviations from Plan

1. **Pan moved into the gesture machine.** `CanvasIntent::PanBy` was added; the plan said later plans add variants. The old egui `drag_delta` pan code in `show` was replaced, so pan, move and resize share one press/move/release path. The existing pan and wheel tests still pass.
2. **Commit split.** `interact.rs` landed whole in Task 1, move/resize logic and its unit tests included. Task 1 only exercised the logic through `apply_gesture`; Task 2 wired the overlay into drawing, frames, the memo and the rest. Task 1 carried temporary `#[expect(dead_code)]` attributes naming the Task 2/3 wiring, and the later tasks removed them.
3. **`outbox` and `in_flight` hold `Sent { request, entry }`** instead of a bare `WriteRequest`, so an undo or redo carries its entry while in flight, as the plan described.
4. **`Interaction` takes a `Place` trait** (card lookup plus screen-to-local) rather than raw geometry, so the unit tests run on a flat one-px-per-unit placement.
5. **Placement-memo fixture.** `placement_memo_keeps_unpositioned_cards_still` adds its three notes to the scanned nested fixture through the new `test_support::nested_view_with`. The test also asserts that without the memo, U2 would take U1's old place.
6. **Extra tests**, beyond the plan's list:
   - `esc_cancels_a_live_move_and_middle_drag_pans`
   - `op_labels_match_the_undo_copy`
   - `esc_snaps_a_live_move_back_then_clears_the_selection`
   - `resize_grip_shows_on_the_selected_card_only`
   - `stack_caps_and_a_new_edit_ends_redo`
   - `copy_uses_curly_apostrophes`
   - `new_note_queues_a_create_at_the_canvas_centre_in_the_focus_folder`
7. **Test fixes during the run** (the code was unchanged):
   - The undo-cap test expected the wrong oldest entry.
   - The first new_note test forced `camera.focus` after `prepare` had re-parented it.

**Total deviations:** 5 structural choices plus extra tests. There is no scope creep and no Rule 4 item.

## Known Limits

- Undo after typing: once a card's body is edited (03-06), undoing an earlier move or create of that card reports a conflict. Body edits use the editor's own undo.
- New note does not open for editing yet (03-06). The empty-folder hint and folder moves come in 03-08.

## Threat Flags

None. T-03-19..23 are mitigated as planned:
- Hash-guarded Restore is covered by the conflict test.
- Fixed Untitled names join only index folder rels.
- No per-frame writes, per the write-count tests.
- Only `undo.rs` builds Restore, from FileChange text.
- UNDO_CAP is 100 and the stack clears on a vault switch.

## Human questions

#28: card editing feel, cursors, auto-pan, New note and the known undo limit.

## Claims

Claimed the 8 plan files under session core-b5 (`--lock whole`, "03-05 card editing"). The orchestrator's `release --all` dropped them mid-run, so they were re-claimed. They are released at the end of the plan. The hook flagged core-1e's dormant claims on main.rs, shell.rs, space/mod.rs and test_support.rs. Each commit ran with `# claims-ok` after `git status` showed only 03-05 changes on those paths.

## Self-Check: PASSED
