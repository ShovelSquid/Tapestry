---
phase: 03-canvas-graph-editing
plan: "04"
subsystem: canvas-space, vault-index
tags: [rust, egui, painter, camera, text-layout, lod]
status: complete

requires:
  - phase: 03-canvas-graph-editing
    provides: "03-02 camera, frames, pick/visible list; 03-03 write path"
provides:
  - "space::Space view: pan (primary drag on empty canvas, middle drag anywhere), wheel/pinch zoom at the pointer, fly-to navigation, selection, SpaceOutput { canvas } kept clear of marks"
  - "space::cards: paint_card(painter, drawn, note, index, state) with LOD, stroke ladder, quantize_pt, body_job, line_y, LinkTint, BODY_CHAR_CAP"
  - "NoteMeta.text: Arc<str> and NoteMeta.body_start: usize"
  - "TAPESTRY_VAULT (open without remembering) and TAPESTRY_GOTO (navigate_now once)"
affects: [03-05, 03-06, 03-07, 03-08]

actuals:
  tasks: 3
  commits: 3

key-files:
  created:
    - apps/canvas/src/space/cards.rs
  modified:
    - apps/canvas/src/space/mod.rs
    - apps/canvas/src/space/frames.rs
    - apps/canvas/src/space/pick.rs
    - apps/canvas/src/space/test_support.rs
    - apps/canvas/src/main.rs
    - apps/canvas/src/shell.rs
    - apps/canvas/src/vault_host.rs
    - crates/vault/src/index.rs
    - crates/vault/tests/index.rs

key-decisions:
  - "TEXT_CEIL_PT is 208 rather than research's 128, so MAX_ZOOM 8 never clamps Display 26 text"
  - "Body wrap width is wrap_local × q / BODY_PT, so line breaks are identical at every zoom (tested at 1, 2.3, 7)"
  - "Ambiguous links tint as resolved (they have a pick); only Unresolved and ^id anchors are FAINT"
  - "Unused space items carry targeted #[expect(dead_code)] / cfg_attr(not(test)) attributes naming the plan that wires them, instead of a module-wide allowance"
---

# 03-04 Summary: painter cards replace the graph stub

The graph destination is now one pannable, zoomable canvas of painter-drawn note cards on the 03-02 camera (CANV-01). Explorer and Cmd-K selection fly the camera (SHELL-06 kept), and the Phase 2 stub is removed from shell.rs.

## Commits

- `b88867e` Task 1: painter-drawn cards on the space camera replace the graph stub view
- `9bab511` Task 2: explorer and Cmd-K fly the space camera; stub removed; TAPESTRY_VAULT and TAPESTRY_GOTO
- `a62cb04` Task 3: card bodies at a quantized size with stable wrapping, link tints and galley line_y; NoteMeta.text

## Task 3 (resumed)

The first executor exited after Task 2 and left the NoteMeta.text edits and their index test uncommitted. A second run kept those edits and finished the task:
- `body_job`: the raw body after the frontmatter, cut at 4000 characters, at size q with line height 1.5 q; resolved link spans are LINK, unresolved spans and `^id` anchors are FAINT.
- `line_y`: from `Galley::pos_from_cursor`; `None` for lines in the frontmatter or past the body.
- `paint_card` at Full LOD paints the body below the rule, clipped to the card, with a FAINT … at the bottom right when the body is cut or clipped. The title row's hover tooltip shows the full title.

## Rewritten SHELL-06 tests (old stub test → new test in space::tests)

The stub's `navigation_centers_valid_targets_and_ignores_stale_snapshot_keys` and ten `camera_*` tests map to the twelve `space::tests` named in the plan's artifact table: centre-landing, selected-card-at-centre, pan/wheel, two-targets, folder-fit-90%, small-card-1px-per-unit, stale-key, fly-0.3s-and-cancel, moved-note-keeps-selection, deleted-target-clears, vault-switch-reset and bad-layout-values.

## Verification

- `cargo test -p tapestry-canvas-app --offline space::cards`: 6 passed, including the five behavior tests (`card_text_is_laid_out_at_the_quantized_size`, `quantized_sizes_stay_in_a_bounded_set`, `wrapping_is_identical_at_every_zoom`, `line_y_matches_the_galley_row_of_each_file_line`, `ime_rect_of_a_text_edit_over_a_card_is_in_screen_space`).
- `note_meta_carries_text_and_body_start` passes.
- Full `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline` passes (canvas-app 117 passed, 2 ignored), and the build passes with 0 warnings from `src/space/`.
- `target/space-goto.png` (nested fixture copy, `TAPESTRY_GOTO=A/Alpha.md`): Alpha is selected and centred, and Alpha and Beta show title, rule and body text in MUTED. Alpha's body is clipped above its link line, and the FAINT … shows at the bottom right.

## Deviations

- The IME spike test asserts that `ime.rect` lies inside the body rect and that the centre of `ime.cursor_rect` does too. egui pads the cursor rect about 1.5 px past its row, so its full extent is not inside.
- `frames.rs` and `pick.rs` (not in files_modified) got dead-code expectations only, to meet the "no warnings from src/space/" criterion.
- A stray `cargo fmt -p tapestry-canvas-app` reformatted 17 files outside space/. Reverting them was refused by the permission classifier, so they stay uncommitted for Kaelen (HUMAN-QUESTIONS #27). None of that formatting is in any commit.

## Human questions

#25 (Task 2, native pan/zoom and folder fit), #26 (crisp text), #27 (stray fmt diffs).

## Claims

Claimed the plan's files plus frames.rs and pick.rs under session core-b5; released them at the end of the iteration.
