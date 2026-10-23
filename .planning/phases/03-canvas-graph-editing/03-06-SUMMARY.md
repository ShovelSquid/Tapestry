---
phase: 03-canvas-graph-editing
plan: "06"
subsystem: canvas-space
tags: [rust, egui, text-edit, ime, autosave, wikilinks, autocomplete]
status: complete

requires:
  - phase: 03-canvas-graph-editing
    provides: "03-03 WriteBody with base hash and link-delta journaling; 03-04 cards (body_job, quantize_pt); 03-05 Space gestures, outbox/pump, notices"
provides:
  - "space::edit: CardEditor (body-only buffer, AUTOSAVE_SECONDS 0.4, due_save/flush/exit, on_saved/on_save_failed/on_save_conflict, on_snapshot, click_conflict), Conflict/ConflictAction (ARM_SECONDS 3.0), show_editor, show_conflict_strip, link_query, candidates, LinkComplete/CompleteStage, insert_link, take_popup_keys, show_popup"
  - "space::describe: DescriptionField (submit, helper, refresh, show), DescribeMode, DescribeOutcome, copy constants; shared with 03-07"
  - "space::cards: body_layouter and buffer_spans over one private job builder with body_job; body_area on whole points; paint_card(.., editing) returns the painted body galley"
  - "space::interact: CanvasIntent::Edit { rel, cursor } / ExitEdit, EditCursor, on_enter, press_while_editing; on_double_click(hit, index, body_char)"
  - "Space: editor, pending_edit (readable-first fly), parked editors, `[[` complete state, Space::editing() for 03-07 ports"
affects: [03-07, 03-08]

actuals:
  tokens: 28600
  tasks: 3
  commits: 3
plan_head_before: 8a8b2a7d12f8425781a45410696fb1c0be404e0e

tech-stack:
  added: []
  patterns:
    - "One job builder for painted and edited text; the editor's TextEdit layouter ignores egui's wrap width and uses the stable one"
    - "Editor state is pure (CardEditor); Space only queues its WriteRequests and settles SaveBody reports against the open or parked editor"
    - "Modal popups take their keys out of egui input before the TextEdit draws (the edit::keys retain pattern)"

key-files:
  created:
    - apps/canvas/src/space/edit.rs
    - apps/canvas/src/space/describe.rs
  modified:
    - apps/canvas/src/space/mod.rs
    - apps/canvas/src/space/cards.rs
    - apps/canvas/src/space/interact.rs

key-decisions:
  - "body_area starts on whole points: egui rounds widget positions, so a half-point body top made the editor text sit 0.5 px lower than the painted text"
  - "Leaving edit mode with the conflict strip open parks the buffer (with an error notice) instead of trapping the user or discarding edits; reopening the card restores it with the strip (HUMAN-QUESTIONS #31)"
  - "A failed save sets `failed` so autosave waits for the next keystroke instead of retrying every frame; exit still flushes"
  - "The placeholder is painted with the body's own size in FAINT rather than egui hint_text, whose colour egui overrides and whose size ignores the layouter"
  - "Esc is handled by Space::cancel in precedence order (popup/field, live drag, edit mode, selection); in the app the shell routes Esc there because egui drops the editor's focus at the start of the frame"

patterns-established:
  - "Readable-first: an edit request under 9 pt flies the folder to 1 px per local unit with the card centred and opens the editor when the fly lands; input that stops the fly drops it"

requirements-completed: [CANV-04]

coverage:
  - id: D1
    description: "Text typed in a card is saved to the note's file 0.4 s after the last keystroke and on exit through WriteBody with the base hash; the frontmatter never enters the buffer"
    requirement: CANV-04
    verification:
      - kind: unit
        ref: "space::edit::tests::{autosave_fires_once_after_idle_not_per_keystroke, exit_flushes_the_save, a_failed_save_keeps_the_buffer_and_waits_for_the_next_keystroke}"
        status: pass
      - kind: integration
        ref: "space::tests::typing_in_a_card_saves_the_body_end_to_end"
        status: pass
    human_judgment: false
  - id: D2
    description: "Entering and leaving edit mode does not move the text; the IME rect is in screen space inside the body"
    requirement: CANV-04
    verification:
      - kind: automated_ui
        ref: "space::cards::tests::edit_mode_handoff_keeps_galley_rows; space::edit::tests::ime_rect_is_inside_the_edited_card"
        status: pass
    human_judgment: true
    rationale: "IME composition and the feel of the handoff need a person at the native window (HUMAN-QUESTIONS #30)"
  - id: D3
    description: "Conflict strip with two-click actions; clean buffers take disk text silently; exit rules; readable-first fly; Enter edits; new notes open in edit mode with the placeholder"
    requirement: CANV-04
    verification:
      - kind: unit
        ref: "space::edit::tests::{clean_buffer_takes_the_disk_text, conflict_strip_appears_when_the_file_changes_while_dirty, conflict_actions_need_two_clicks_within_three_seconds}"
        status: pass
      - kind: integration
        ref: "space::tests::{readable_before_edit_flies_first, new_note_opens_in_edit_mode, enter_edits_the_selected_card, click_outside_or_esc_exits_edit_mode, conflict_strip_paints_and_its_buttons_act_on_the_second_click}"
        status: pass
    human_judgment: false
  - id: D4
    description: "`[[` autocomplete ranked by fuzzy_rank inserts index.build_link output after a validated description; saved and journaled as LinkAdded (SC3, the typing half of CANV-05)"
    requirement: CANV-05
    verification:
      - kind: unit
        ref: "space::edit::tests::{link_query_detects_an_open_double_bracket, autocomplete_ranks_with_the_palette_matcher_and_clamps_selection, picking_a_note_and_describing_inserts_the_shared_builder_output, escape_closes_the_popup_and_keeps_the_typed_text}; space::describe::tests::{description_field_blocks_empty_and_forbidden_text, the_field_submits_on_enter_and_cancels_on_esc}"
        status: pass
      - kind: integration
        ref: "space::tests::autocomplete_insert_is_saved_and_journaled_end_to_end"
        status: pass
    human_judgment: false

duration: 15min
completed: 2026-10-22
---

# Phase 3 Plan 06: In-card editing and `[[` autocomplete Summary

**You can now write inside a card on the canvas. One screen-space TextEdit sits over the card's body and uses the painter's own layout job, so the text does not move when editing starts or stops. The body is autosaved through `WriteBody` with the file's base hash, and a conflict strip guards against outside edits. Typing `[[` offers notes ranked like Cmd-K and inserts `[[Note|description]]` through `VaultIndex::build_link`.**

## Performance

- **Duration:** 15 min (2026-10-22T23:44Z to 23:59Z)
- **Tasks:** 3 / 3
- **Files:** 5 (2 created)

## Accomplishments

### Editing a card (CANV-04)

- **Opening the editor.**
  - A double-click on a card body opens the editor with the cursor at the clicked character. The character comes from last frame's painted body galley (`cursor_from_pos`).
  - A double-click on the title, or Enter with a card selected and the keyboard free, opens it with the cursor at the end of the body.
  - A note created by double-click or by Cmd-K New note opens in edit mode with its cursor at 0. Its empty body shows `Start writing…` in FAINT.
- **Readable first.** If the body's quantized size would be under 9 pt, the camera first flies the card's folder to 1 px per local unit with the card centred. The editor opens when the fly lands. Input that stops the fly cancels the request.
- **Layout handoff.** One private `layout_job` builder serves both `body_job` (painting, cut at 4000 characters) and `body_layouter` (the TextEdit, whole buffer).
  - Both use the same family, quantized size, 1.5 × q line height and stable wrap width.
  - Link tints in the editor are recomputed from `links::parse` of the buffer as you type.
  - The TextEdit uses `Frame::NONE`, so it has no margin. `body_area` starts on whole points, so the edited galley lands exactly where the painted one did. The test compares rows, character counts and position within 0.01.
- **Autosave.**
  - A save goes out 0.4 s after the last keystroke, and on exit.
  - It is a `WriteRequest { kind: SaveBody { rel }, cmds: [WriteBody { rel, body, base_hash }] }`, queued from `prepare` and sent by `pump`.
  - No second save is sent while one is in flight. Success shows nothing.
  - A failed save keeps the buffer, shows the write-failed notice, and pauses autosave until the next keystroke.
  - If an editor closes while its save is in flight, it is parked. Its report then settles it, and anything typed after that save is flushed.
- **External changes.**
  - A clean buffer takes the disk body silently.
  - A dirty buffer keeps its text, pauses autosave and shows the conflict strip at the top of the body. The strip has a FRAME_FILL band, 8 px vertical and 12-local horizontal padding, the 12 pt MUTED copy and two 12 pt INK text buttons, underlined on hover.
  - Each button's first click arms it for 3 s: the label turns DESTRUCTIVE and reads "Discard my edits?" or "Replace the file?". A second click within that time acts.
  - Load the file takes the disk text. Keep my version writes the buffer with the disk file's hash.
  - A save that the Store refuses with Conflict opens the strip too.
- **Leaving edit mode.**
  - Esc, a press outside the card, or any canvas gesture started outside it leaves edit mode and flushes the save.
  - A press inside the edited card goes to the editor, not to the canvas.
  - The wheel over the edited card scrolls its text instead of zooming.
  - `Space::cancel()` follows the Esc precedence: popup or field first, then a live drag, then edit mode, then the selection.
- **Ports.** `Space::editing()` exposes the edited note, so 03-07 can withhold ports on it (research Pitfall 10).

### `[[` autocomplete (SC3, the typing half of CANV-05)

- **Opening and ranking.**
  - `link_query` detects an open `[[query` before the caret. It does not match once the link is closed, at a newline, or when the text after `[[` is link syntax (`]`, `[`, `|`, `#`, `^`).
  - `candidates` ranks the palette's note entries with `shell::fuzzy_rank`, leaving out the edited note.
  - The popup sits 4 px below the caret row. It is 320 wide, shows 8 rows and then scrolls. Each row has the title at 14 pt and the folder at 12 pt FAINT monospace, truncated with `…`, with the full path in a tooltip.
  - With no matches it shows "No matches. Try a different search."
- **Keys.** Up, Down, Enter and Esc are taken out of the input before the TextEdit draws. The selection is clamped on each frame's re-rank.
- **Picking and describing.**
  - Enter or a click picks a note, and the popup turns into the `DescriptionField` (in `describe.rs`, shared with 03-07).
  - Enter with a valid description replaces `[[query` with exactly `index.build_link(target, None, description, in_table)`; table lines get `\|`. The cursor goes after the link, and the normal autosave writes it. The Store's link-delta journaling records LinkAdded.
  - An empty description, or one with forbidden characters, shows its message, which stays until the text changes.
  - Esc closes the popup or field, keeps the typed text and gives the editor its caret back.

## Task Commits

1. **Task 1 (tracer): type inside a card; body autosaved through WriteBody with the shared layouter**: `2f4a82a` (feat). The tracer gate (auto mode) re-ran the verify commands, which passed, and execution continued.
2. **Task 2: conflict strip, exit rules, readable-first fly, Enter to edit, new notes open for writing**: `d5b523b` (feat)
3. **Task 3: `[[` autocomplete and the shared description field**: `e9e6f8a` (feat)

## Verification

- `cargo test -p tapestry-canvas-app --offline space::`: 81 passed. Every behavior test named in the plan passes, plus these extra tests:
  - `a_failed_save_keeps_the_buffer_and_waits_for_the_next_keystroke`
  - `conflict_strip_paints_and_its_buttons_act_on_the_second_click`
  - `enter_edits_a_selected_card_and_a_press_outside_exits`
  - `the_field_submits_on_enter_and_cancels_on_esc`
- `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline`: all passed (canvas-app 168 passed, 2 ignored).
- `cargo build -p tapestry-canvas -p tapestry-canvas-app --offline`: passes. `grep -c 'src/space/'` on the build output is 0.
- Acceptance greps, each finding one line:
  - `AUTOSAVE_SECONDS: f64 = 0.4` and `ARM_SECONDS: f64 = 3.0`.
  - The conflict strip copy.
  - `build_link(` at the insertion, and `fuzzy_rank(` once in `edit.rs`.
  - "A connection needs a description." in `describe.rs`.
- No hand-built `"[[` link text appears in `edit.rs`, and `edit.rs` has no `std::fs`.

## Deviations from Plan

1. **Small signature additions.**
   - `show_editor` takes `q`, for the TextEdit font and the cursor height.
   - `insert_link` takes `now`, to mark the buffer edited.
   - `CardEditor` gained `caret` (the byte offset of the caret, used by `link_query` and to restore focus) and `failed` (stops autosave from retrying a failed save every frame).
   - `LinkComplete` holds its ranked `rows`, `anchor`, and a private `moved` flag.
   - `paint_card` gained an `editing` flag and returns the painted body galley.
2. **`body_area` rounds to whole points** (Rule 1). The first handoff test found the editor 0.5 px below the painted text, because egui rounds widget positions. Painted bodies now start on whole points too.
3. **New-note editing goes through the readable-first rule.** When the camera is fitted to a folder, a created card is often under 9 pt, so the editor opens after the fly. The test drives prepare past the fly.
4. **The description field keeps asking for focus until it has it.** An egui Area's first frame is a sizing pass that drops a focus request, so the field gets the keyboard one frame after it opens.
5. **Exit with an open conflict parks the buffer** instead of discarding it or refusing to exit. This was a design call; see Decisions and HUMAN-QUESTIONS #31.
6. **`press_while_editing` landed in Task 1**, not Task 2, because without it a click inside the editor would start a card drag.

There is no Rule 4 item and no scope creep.

## Known Limits

- A buffer parked with an unresolved conflict lives only for the session. It is lost if the app quits or the vault switches.
- In edit mode the whole body is laid out with no character cap. Very large notes cost one layout per frame for that card only (T-03-27, low).
- The card's own Cmd-Z is the TextEdit's undo. Canvas undo of an earlier move or create of an edited card reports a conflict, as noted in 03-05.
- CANV-05 stays Pending. The drag-made connection comes in 03-07, which reuses `DescriptionField`.

## Threat Flags

None. T-03-24..27 are mitigated as planned:
- WriteBody carries the base hash, and a conflict opens the strip. Keep my version needs two clicks and sends the disk hash.
- The buffer is body-only.
- Descriptions pass `validate_description`, and link text comes only from `build_link`.
- Autosave is debounced, and the full body loads only in edit mode.

## Human questions

- #30: in-card editing native check (IME, handoff feel, conflict strip with Obsidian, `[[` flow).
- #31: the conflict-exit design default.

## Claims

Claimed `space/edit.rs`, `describe.rs`, `mod.rs`, `cards.rs` and `interact.rs` under session core-b5 (`--lock whole`, "03-06 in-card editing"). They are released at the end of the plan. The claims hook flagged core-1e's dormant claims on `space/mod.rs` and `cards.rs`, so each commit ran with `# claims-ok` after `git status` showed only 03-06 changes on those paths.

## Self-Check: PASSED
