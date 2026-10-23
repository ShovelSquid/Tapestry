---
phase: 03-canvas-graph-editing
plan: "07"
subsystem: canvas-space
tags: [rust, egui, painter, bezier, wikilinks, gestures, undo]
status: complete

requires:
  - phase: 03-canvas-graph-editing
    provides: "03-03 AddLink / SetLinkDescription / RemoveLink with base hashes and Outcome.files; 03-04 cards and line_y; 03-05 gesture machine, outbox/pump, undo stack, notices; 03-06 Space::editing, DescriptionField, paint_card returning the body galley"
provides:
  - "space::cards: CardRows / RowSpan recorded from each painted body galley (line, y_min, y_max, centre, linkable, visible), card_rows, is_link_block, paint_port, PORT_RADIUS, PORT_HIT_PX, COPY_PORT_TOOLTIP"
  - "space::pick: pick(items, rows, edges, ..) with Port { line }, Body { line: Some }, Edge { link }, EdgeLabel { link }"
  - "space::edges: EdgeGeom, edge_points, label_text, build_edges over a Scene, edge_hit, curve, paint_dot, paint_label, Scene::pending; EDGE_PICK_PX 6.0, LABEL_FLOOR_PT 8.0, stroke and alpha constants"
  - "space::interact: Drag::Link, LinkTarget, anchorable_line, Describe::{Connect, Edit}, on_describe, EdgeRef, EdgeAction, edge_menu_items, EDGE_MENU_ACTIONS, edge_key_action, on_edge_action; Place::{hit, index, edge}"
  - "Space: Selection::Edge { source, span }, edge states, link-drag feedback, description field placement, edge context menu, removal notice with Undo, port_pos / line_row_center test helpers"
affects: [03-08]

actuals:
  tokens: 31000
  tasks: 3
  commits: 4
plan_head_before: e44b754cb5507b41e5b3d667e418e94193708594

tech-stack:
  added: []
  patterns:
    - "Edge shapes go into a slot reserved before the cards (Painter::add(Shape::Noop) then Painter::set), so edges are built from this frame's rows yet drawn under the cards"
    - "Connections are named by (source rel, link span), not by link index, across snapshots: selection, hover and in-flight state all match on that pair"

key-files:
  created:
    - apps/canvas/src/space/edges.rs
  modified:
    - apps/canvas/src/space/cards.rs
    - apps/canvas/src/space/pick.rs
    - apps/canvas/src/space/interact.rs
    - apps/canvas/src/space/mod.rs
    - apps/canvas/src/space/notice.rs

key-decisions:
  - "Curves are painted in a slot under the cards; source dots and labels are painted above the cards (the plan's single paint_edge became curve + paint_dot + paint_label because the layers differ)"
  - "Rows keep clipped lines (visible: false): a source line below the visible body leaves at the body's edge; a target line counts only when its row is visible"
  - "An endpoint whose card is off the canvas (folder not culled) uses its true screen rect, so the curve leaves the screen towards it; only a size-culled folder falls back to the nearest drawn ancestor frame's centre"
  - "A described edge stays selected: after SetLinkDescription its span is re-found in the Store-reported text by its start"
  - "The port and a live link drag use the Crosshair cursor (the UI-SPEC names none)"

patterns-established:
  - "Link drag: press on a Port starts the drag at once (no 6 px threshold); every move re-picks the target through Place::hit; release over another note opens the shared DescriptionField at the pending curve's midpoint"

requirements-completed: [CANV-05, CANV-06]
requirements-partial: [CANV-09]

coverage:
  - id: D1
    description: "Drag from a line's port to any note in any folder, describe it, and [[Note#^id|description]] is written on that line through AddLink (link_path from VaultIndex::link_path, anchor through insert_anchor); drops snap to the nearest anchorable block, the title links the whole note"
    requirement: CANV-05
    verification:
      - kind: unit
        ref: "space::interact::tests::{port_drag_emits_add_link_with_link_path_and_target_line, release_on_the_source_or_empty_canvas_writes_nothing, drop_line_snaps_to_the_nearest_anchorable_block}"
        status: pass
      - kind: integration
        ref: "space::tests::link_drag_across_folders_writes_a_described_block_link_end_to_end"
        status: pass
    human_judgment: false
  - id: D2
    description: "Every resolved, non-embed, non-self link drawn as a curve from its source line's row to the facing side of the target (block row when visible), with LOD-block, ancestor-frame and folder-header fallbacks, faint tiny edges, cut labels and bounding-rect culling; hover and selection states"
    requirement: CANV-06
    verification:
      - kind: unit
        ref: "space::edges::tests::{edge_starts_at_the_source_line_row, label_sits_at_the_curve_midpoint_and_cuts_at_32_chars, edge_is_picked_within_six_px_and_not_beyond, unresolved_self_and_embed_links_draw_no_edge, edges_fall_back_to_lod_blocks_and_ancestor_frames, both_endpoints_tiny_draws_faint_without_label, off_canvas_curves_are_culled, clicking_a_curve_or_label_selects_it}"
        status: pass
    human_judgment: false
  - id: D3
    description: "Edit a description (Enter, label double-click, menu), remove a connection with its text kept (Delete/Backspace, menu) with 'Connection removed.' and Undo; refused and conflicting writes show their copy"
    requirement: CANV-06
    verification:
      - kind: unit
        ref: "space::interact::tests::edge_context_menu_offers_edit_and_remove"
        status: pass
      - kind: integration
        ref: "space::tests::{enter_on_a_selected_edge_edits_its_description_end_to_end, delete_removes_the_connection_and_keeps_the_text_end_to_end, link_refused_and_conflict_show_their_copy, escape_cancels_a_live_link_drag}"
        status: pass
    human_judgment: false
  - id: D4
    description: "Undo and redo of connect (source and target files), edit description and remove restore exact bytes"
    requirement: CANV-09
    verification:
      - kind: integration
        ref: "space::tests::undo_and_redo_connect_describe_and_remove_end_to_end"
        status: pass
    human_judgment: false
  - id: D5
    description: "Native link-drag feel across folders (wheel zoom and edge auto-pan mid-drag) and label readability"
    verification:
      - kind: manual_procedural
        ref: ".context/HUMAN-QUESTIONS.md #32"
        status: unknown
    human_judgment: true
    rationale: "Pointer feel needs a person at the native window; the numeric path is covered by the end-to-end test"

duration: 20min
completed: 2026-10-23
---

# Phase 3 Plan 07: Connections Summary

**Notes can now be connected on the canvas. Hovering a line shows a blue port on the card's right edge. Dragging it onto another note, in any folder, and typing a description writes `[[Note#^id|description]]` on that line through the Store's `AddLink`. Every connection is drawn as a curve from its exact source line to the target, with its description on a pill. A selected connection can be described again or removed (its text stays), and connect, describe and remove all undo and redo exactly.**

## Performance

- **Duration:** 20 min (2026-10-23T00:01:46Z to 00:21:52Z)
- **Tasks:** 3 / 3
- **Files:** 6 (1 created)

## Accomplishments

### Line ports and the link drag (CANV-05)

- **Rows.** Every Full-LOD card that paints its body records `CardRows`: for each laid-out file line, the top of its first row, the bottom of its last row and the first row's centre, all from the painted galley (`line_y` / `pos_from_cursor`). A line is linkable when it is non-blank and sits in a paragraph, list item, quote, callout or table. The card being edited paints no body, so it records no rows and offers no ports (research Pitfall 10).
- **Ports.** `pick` returns `Port { line }` within 8 px of a visible linkable row's port at `(card.right, row centre)`, and `Body { line: Some(line) }` inside a row. The hovered linkable row shows a hollow port (radius 4, LINK 1.2 px, SHEET fill). Hovering the port shows "Drag to connect this line".
- **Drag.** A press on a port starts `Drag::Link` at once. Each move re-picks the target: another note's body line snaps through `anchorable_line` to the first line of the nearest paragraph, list item, quote, callout or table block (ties to the earlier block). A title, or a body point between rows, links the whole note. The source note, headers and empty canvas are not targets.
- **Feedback.** While dragging, the source row has a 12% LINK tint, a 1.3 px LINK curve runs from the port to the pointer, and the target card has a 2.0 LINK outline with a 3 px LINK bar beside the snapped block's rows. Wheel and pinch zoom keep working, and the 32 px edge band auto-pans as it does for card moves.
- **Describe.** Release over a target opens the shared `DescriptionField` (Create mode) at the pending curve's midpoint. Enter with a valid description queues one `WriteRequest { kind: Edit(Connect), cmds: [AddLink { .., link_path: index.link_path(target), base_hash: Some(source hash) }] }`. Esc, an empty or forbidden description, or a release elsewhere writes nothing. The new curve draws at 50% alpha until its report arrives. No link text is formatted in `space/`.

### Edges (CANV-06)

Endpoint rules as implemented (`edges::Scene::end`):

| End | Attaches at |
|-----|-------------|
| Full-LOD card | the side facing the other end's centre; source at its line's row centre (clamped to the visible body when the line is clipped), target at its `#^id` block row when that row is visible, else the card's vertical centre |
| Title or Block LOD card | the LOD rect's centre |
| Card off the canvas, folder not culled | its true screen rect, by the same rules |
| Card whose folder (or an ancestor) is under CULL_PX | the nearest drawn ancestor frame's centre |
| `Folder/Folder.md` | its folder header's centre (else the nearest drawn ancestor frame) |

- Control points: `max(|bx − ax| / 2, 40)` px horizontally towards the other end.
- A filled LINK dot (radius 3) marks the source end, and nothing marks the target end.
- When both ends are tiny (Block LOD or culled), the curve is 1.0 px at 40% alpha with no label.
- Labels are `quantize_pt(12 × source px_per_local)`, hidden below 8 pt, cut to 31 characters plus `…` past 32. They sit on a PAPER pill (padding and radius 4 local) centred on `sample(0.5)`.
- Curves whose `logical_bounding_rect` misses the canvas are dropped.
- Unresolved, self and embed links draw nothing.
- States: idle 1.3 px; hover 2.0 px with the full description as a tooltip; selected 2.5 px with an INK label and a 1 px RULE_LINE outline; half alpha while a description edit or removal of that link is in flight.

**Pick order** (`pick::pick`, reverse draw order):
1. Edge labels.
2. Cards, topmost first. Within a card: its port (unless in the resize corner), then resize, title, then body rows.
3. Edge curves within 6 px, checked before any header or frame.
4. Headers and frames.
5. The root.

A card drawn over a curve wins at that point.

**Draw order:** a shape slot is reserved before the cards. After the cards record this frame's rows, the edges are built and their curves fill the slot. Dots and labels, ports and link-drag feedback come next, then the editor, then the description field.

### Edge actions and undo (CANV-06, CANV-09)

- **Edge selection.** A click on a curve or label selects it as `Selection::Edge { source, span }`. The selection is dropped when no link has that span, and a successful description edit moves it to the new span. Dragging from a curve or label pans.
- **Edit description.** Enter with the keyboard free, a double-click on the label, or the context menu's "Edit description" opens the field in Edit mode, prefilled and all selected. Enter saves through `SetLinkDescription` with the source hash.
- **Remove connection.** Delete or Backspace, or "Remove connection", sends `RemoveLink` with the source hash. The link syntax goes and its text stays. The notice "Connection removed." shows with an Undo button that calls `undo()`.
- **Context menu.** A right-click on a curve or label selects it and opens an egui context menu with the two items (`edge_menu_items`), mapped through `EDGE_MENU_ACTIONS` to the same actions as the keys.
- **Failures.** LinkRefused shows the link-refused copy, Conflict shows the conflict copy, and anything else shows the write-failed copy. A failed Connect's pending curve goes with its in-flight entry, and the edge stays as the snapshot shows it.
- **Esc.** `Interaction::cancel` closes the description field first, then a live link drag. `Space::cancel` keeps the 03-06 precedence around it.

Undo coverage for connections (03-05's stack, entries from `entry_from` over Store-reported `FileChange`s):

| Op | Files | Undo | Redo | Checked by |
|----|-------|------|------|------------|
| connect | source line, and the target when a new `^id` was inserted | both files' exact bytes back (the new `^id` removed) | same bytes forward | undo_and_redo_connect_describe_and_remove_end_to_end |
| edit description | source | exact bytes back | forward | same test; enter_on_a_selected_edge_edits_its_description_end_to_end |
| remove connection | source | exact line back (also through the notice's Undo) | forward | same test; delete_removes_the_connection_and_keeps_the_text_end_to_end |

## Task Commits

1. **Task 1 (tracer): drag from a line to another note and describe it; block links drawn as labelled curves**: `0fd2475` (feat). The tracer gate re-ran the verify commands in auto mode; they passed, so the plan continued.
2. **Task 2: every connection drawn, culled, hovered and selected at any zoom and depth**: `abe4843` (feat)
3. **Task 3: edit a connection's description, remove it with its text kept, and undo or redo it**: `05fca9e` (feat)

The ledger range `e44b754..HEAD` also contains `c43c01c`, the orchestrator's STATE.md todo commit, made mid-run. It is not plan work, so the plan made 3 of the 4 measured commits.

## Verification

- `cargo test -p tapestry-canvas-app --offline space::interact`: 13 passed at Task 1 (14 after Task 3), including the plan’s four interact tests.
- `cargo test -p tapestry-canvas-app --offline space::edges`: 8 passed (the plan's seven plus `clicking_a_curve_or_label_selects_it`).
- `cargo test -p tapestry-canvas-app --offline space::`: 99 passed. This includes all six Task 3 behavior tests and the Task 1 end-to-end test.
- `cargo test -p tapestry-vault --offline --test store add_link`: 5 passed. `--test store link_description`: 3 passed.
- `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline`: all passed (canvas-app 186 passed, 2 ignored).
- `cargo build -p tapestry-canvas -p tapestry-canvas-app --offline`: passes. `grep -c 'src/space/'` on the build output is 0.
- Acceptance greps:
  - `link_path(` at the AddLink construction in `interact.rs`.
  - No `format!("[[` in `space/`.
  - One "Drag to connect this line" line in `cards.rs`.
  - `pub const EDGE_PICK_PX: f32 = 6.0`, `LABEL_FLOOR_PT` and `logical_bounding_rect` in `edges.rs`.
  - "Connection removed." in `notice.rs`.
  - "Remove connection", `SetLinkDescription` and `RemoveLink` in `interact.rs`.

## Deviations from Plan

1. **End-to-end drag moves the camera mid-drag.** Gamma (A/B/C at 1/8 scale, 6600 A-units below Alpha) cannot share an 800×600 screen with Alpha at Full LOD. The test presses on Alpha's port, moves the camera to Gamma while the button is held (the zoom-mid-drag case from the must-haves), then drops on Gamma's row. It drives real egui pointer events through `Headless`.
2. **`edge_starts_at_the_source_line_row` uses a synthetic pair.** In the fixture, Alpha's link line is clipped below its 150-unit card. The test's view puts Alpha (`h: 400`) and Gamma side by side at scale 1 in `A` and `A/B/C`, and checks both the right-hand and left-hand cases.
3. **The full endpoint rules landed in Task 1's `edges.rs`.** Task 1 needed only Full-to-Full edges. Task 2 added the tests, row visibility and clamping, hover, selection and in-flight states.
4. **Signatures.**
   - `build_edges(&Scene, measure)` takes a `Scene` (index, items, rows, frames, camera, canvas, `rect_of`) and a label `measure` closure instead of six positional arguments.
   - `EdgeGeom` also carries `label_pt` and `ppl`.
   - `CardRows` has `card` instead of `rel` (the map key is the rel). `RowSpan` adds `center` and `visible`.
   - `paint_edge` became `curve` + `paint_dot` + `paint_label` (see Decisions).
   - `Place` gained `hit`, `index` and `edge`.
5. **`notice.rs`** (not in files_modified) only lost its two `dead_code` expectations, now that `COPY_REMOVED` and `with_action` are used. It was claimed for the plan.
6. **Extra test:** `clicking_a_curve_or_label_selects_it` (selection by label and by curve, the 2.5 px selected and 2.0 px hover widths, the RULE_LINE outline).
7. **Existing test updated:** `card_text_is_laid_out_at_the_quantized_size` now also allows the label size, because Alpha's link label is painted at 3× zoom.

There is no Rule 4 item and no scope creep.

## Known Limits

- Several links on one line each draw their own dot at the same point. They share the start point but do not fan out separately.
- The context menu is exercised only through its item and action mapping. Opening it with a real right-click needs the native window (HUMAN-QUESTIONS #32).
- Hover and pick use last frame's edges. For one frame after a new snapshot, a hover can name a stale link index; selection resolves through (source, span), so it is never wrong.
- Pre-existing, out of scope: the `unused mut` warning in `describe.rs`'s test (03-06) and the `vault_host.rs` Rescan warnings.

## Threat Flags

None. T-03-28..31 are mitigated as planned:
- AddLink, SetLinkDescription and RemoveLink carry the source hash, and the edited card offers no ports.
- No link text is built in `space/`.
- Target lines snap to anchorable blocks, and undo restores the target's exact bytes.
- Curves are culled by bounding rect, labels hide below 8 pt, and tiny edges skip labels.

## Human questions

#32: connections native check (port, drag across folders with zoom and auto-pan, describe, select, Enter, Delete, Cmd-Z, label readability), with the design calls listed.

## Claims

Claimed `space/edges.rs`, `interact.rs`, `pick.rs`, `cards.rs` and `mod.rs` under session core-b5 (`--lock whole`, "03-07 connections"), and `notice.rs` before the Task 3 commit. All six were released by path at the end of the plan. The claims hook did not block any commit.

## Self-Check: PASSED
