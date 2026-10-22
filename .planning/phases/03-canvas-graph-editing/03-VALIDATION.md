---
phase: "3"
slug: "canvas-graph-editing"
status: draft
nyquist_compliant: false
wave_0_complete: false
created: "2026-10-22"
---

# Phase 3 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution. Seeded from 03-RESEARCH.md "Validation Architecture".

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | Rust built-in `#[test]` (cargo test); headless `egui::Context::run_ui` for paint/interaction |
| **Config file** | none (workspace `Cargo.toml`; vault integration tests in `crates/vault/tests/`) |
| **Quick run command** | `cargo test -p tapestry-canvas-app --offline space::` / `cargo test -p tapestry-vault --offline <name>` |
| **Full suite command** | `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline && cargo build -p tapestry-canvas -p tapestry-canvas-app --offline` |
| **Estimated runtime** | ~60 seconds (full, warm build) |

---

## Sampling Rate

- **After every task commit:** Run the quick command for the touched module (`space::<mod>` or a vault `--test store <name>`)
- **After every plan wave:** Run the full suite command
- **Before `/gsd-verify-work`:** Full suite must be green; depth 1-3 screenshots taken and logged to HUMAN-QUESTIONS
- **Max feedback latency:** 60 seconds

---

## Per-Task Verification Map

Filled in by the planner per task. Requirement → test map from research:

| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| CANV-01 | world→screen→world round trip < 1e-9 local units at depths 0-3 and offsets up to 1e6; pan 1 px ×1000 at depth 3 has no drift > 1e-3 px; quantized font sizes stay in a bounded set while zooming 0.1→8 | unit | `cargo test -p tapestry-canvas-app --offline space::camera` | ❌ Wave 0 |
| CANV-01 | headless paint at zoom 3: card text `Shape::Text` galley font size == quantized size (not a scaled mesh) | automated_ui | `cargo test -p tapestry-canvas-app --offline space::cards` | ❌ Wave 0 |
| CANV-02 | double-click on `Hit::Empty{folder}` at depth 0 and 2 emits exactly one `CreateNote` with rel in that folder and x/y = local click; Store writes it with `created` + x/y | unit + vault integration | `cargo test -p tapestry-canvas-app --offline space::interact` ; `cargo test -p tapestry-vault --test store create_note` | ❌ / ✅ (extend) |
| CANV-03 | write count: 0 intents per drag frame, 1 on release, 0 for a click and for a drag back to the start; resize clamps min size; Store no-op `SetLayout` writes nothing | unit + vault integration | `cargo test -p tapestry-canvas-app --offline space::interact::write_count` ; `cargo test -p tapestry-vault --test store unchanged_layout` | ❌ / ✅ |
| CANV-04 | `WriteBody` keeps frontmatter bytes, refuses on base_hash mismatch, journals the link delta; autosave fires after 0.4 s idle, not per keystroke | vault integration + unit | `cargo test -p tapestry-vault --test store write_body` ; `cargo test -p tapestry-canvas-app --offline space::edit` | ❌ Wave 0 |
| CANV-05 | port drag from line L of A (folder X) dropped on body line of B (folder Y/Z) + description emits `AddLink{line: L, target_line: Some(_), link_path: index.link_path(B)}`; Store writes `[[B#^id\|desc]]` on line L; `[[` autocomplete inserts `index.build_link(..)` output; an empty description writes nothing | unit + vault integration | `cargo test -p tapestry-canvas-app --offline space::link` ; `cargo test -p tapestry-vault --test store add_link` | ❌ / ✅ (extend) |
| CANV-06 | edge start y == `line_y(source line)`; label at `sample(0.5)`; edge picked within 6 px; `SetLinkDescription` replaces the alias only (incl. table `\|`); `RemoveLink` keeps text | unit + vault integration | `cargo test -p tapestry-canvas-app --offline space::edges` ; `cargo test -p tapestry-vault --test store link_description` | ❌ Wave 0 |
| CANV-07 | `folder_region` golden positions for fixture paths (stable across runs, `./Topic/` == `Topic`, distinct cells, not the centre cell); moving a region emits one `SetFolderWorld` and Store writes world-x/world-y with world-scale precision kept (0.25 stays 0.25); partial `world-x/y` honored | unit (vault) + vault integration + app unit | `cargo test -p tapestry-vault --offline layout` ; `cargo test -p tapestry-vault --test store set_folder_world` ; `cargo test -p tapestry-canvas-app --offline space::folders` | ❌ / ✅ (extend) |
| CANV-08 | re-parent invariance (card screen rects identical ≤1e-6 px) at depths 1-3; hysteresis: ±1% around thresholds ×100 gives 0 focus changes; in/out restores the camera; `pick()` at depth 3 returns the card and `from_screen` round-trips; subfolder slot independent of sibling card moves | unit | `cargo test -p tapestry-canvas-app --offline space::camera::reparent` ; `space::pick` | ❌ Wave 0 |
| CANV-08 | screenshots at depths 1, 2, 3 (agent looks at the PNGs; logged to HUMAN-QUESTIONS) | manual-visual (non-blocking) | `cp -R crates/vault/tests/fixtures/nested-vault target/tmp/nested-vault && TAPESTRY_VAULT=target/tmp/nested-vault TAPESTRY_GOTO=A/B TAPESTRY_SHOT=target/canvas-depth2.png:1.5 cargo run -p tapestry-canvas-app --offline` | ❌ Wave 0 (fixture + env vars) |
| CANV-09 | undo/redo per op restores exact bytes (create → trashed and back; move of an unpositioned card → x/y absent again; connect → source line and target file restored; description; remove); conflict when the file changed externally drops the entry without writing | vault integration + unit | `cargo test -p tapestry-vault --test store restore` ; `cargo test -p tapestry-canvas-app --offline space::undo` | ❌ Wave 0 |
| SHELL-06 (regression) | explorer/palette selection centres the note/folder under the new camera; stale key leaves the camera unchanged; vault switch clears focus | unit | `cargo test -p tapestry-canvas-app --offline navigation` ; `camera` | ✅ (rewrite to the new camera) |
| Host write path | `Command::Write` applies, publishes a snapshot with generation+1, reports by ticket; never blocks (unbounded); OwnEcho no longer leaves a stale snapshot | integration (app) | `cargo test -p tapestry-canvas-app --offline vault_host::tests::write` | ❌ Wave 0 |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

### Per-task map (planner, 2026-10-22)

| Plan / Task | Requirement | Automated command (each has a `<fails_when>` in the plan) | Status |
|-------------|-------------|-----------------------------------------------------------|--------|
| 03-01 T1 (tracer) | CANV-07, CANV-08 | `cargo test -p tapestry-vault --offline --test store folder_world_scale_survives_store_scan_and_frames` | ⬜ |
| 03-01 T2 | CANV-07, CANV-08 | `cargo test -p tapestry-vault --offline layout`; `--test index folder_meta_reads_partial_world_keys`; `--test frontmatter world_scale_precision_is_kept_and_no_op_detected` | ⬜ |
| 03-02 T1 (tracer) | CANV-01, CANV-08 | `cargo test -p tapestry-canvas-app --offline space::` | ⬜ |
| 03-02 T2 | CANV-01, CANV-08 | `cargo test -p tapestry-canvas-app --offline space::camera` | ⬜ |
| 03-02 T3 | CANV-01, CANV-08 | `cargo test -p tapestry-canvas-app --offline space::pick` | ⬜ |
| 03-03 T1 (tracer) | Host write path, CANV-03 | `cargo test -p tapestry-canvas-app --offline vault_host::tests::write`; `cargo test -p tapestry-vault --offline --test store outcome_files_record_before_and_after` | ⬜ |
| 03-03 T2 | CANV-04, CANV-06 | `cargo test -p tapestry-vault --offline --test store write_body`; `... link_description` | ⬜ |
| 03-03 T3 | CANV-09 | `cargo test -p tapestry-vault --offline --test store restore`; `cargo test -p tapestry-canvas-app --offline vault_host::tests::write_restore_reports_files_for_undo` | ⬜ |
| 03-04 T1 (tracer) | CANV-01 | `cargo test -p tapestry-canvas-app --offline space::tests`; `TAPESTRY_SHOT=target/space-tracer.png:0.5` run | ⬜ |
| 03-04 T2 | SHELL-06 regression | `cargo test -p tapestry-canvas-app --offline camera`; `... navigation`; `... vault_host::tests::start_at_opens_a_folder_without_remembering_it`; `TAPESTRY_VAULT`/`TAPESTRY_GOTO=A` screenshot | ⬜ |
| 03-04 T3 | CANV-01 | `cargo test -p tapestry-canvas-app --offline space::cards`; `cargo test -p tapestry-vault --offline note_meta_carries_text_and_body_start` | ⬜ |
| 03-05 T1 (tracer) | CANV-02 | `cargo test -p tapestry-canvas-app --offline space::interact`; `... space::tests::double_click_on_empty_canvas_creates_a_note_end_to_end` | ⬜ |
| 03-05 T2 | CANV-03 | `cargo test -p tapestry-canvas-app --offline space::interact::tests::write_count`; `cargo test -p tapestry-vault --offline --test store unchanged_layout_is_not_written_and_bad_frontmatter_is_untouched` | ⬜ |
| 03-05 T3 | CANV-09 | `cargo test -p tapestry-canvas-app --offline space::undo`; `... space::`; `... palette` | ⬜ |
| 03-06 T1 (tracer) | CANV-04 | `cargo test -p tapestry-canvas-app --offline space::edit`; `... space::tests::typing_in_a_card_saves_the_body_end_to_end` | ⬜ |
| 03-06 T2 | CANV-04 | `cargo test -p tapestry-canvas-app --offline space::` | ⬜ |
| 03-06 T3 | CANV-05 (`[[`) | `cargo test -p tapestry-canvas-app --offline space::edit`; `... space::describe` | ⬜ |
| 03-07 T1 (tracer) | CANV-05 | `cargo test -p tapestry-canvas-app --offline space::interact`; `... space::tests::link_drag_across_folders_writes_a_described_block_link_end_to_end` | ⬜ |
| 03-07 T2 | CANV-06 | `cargo test -p tapestry-canvas-app --offline space::edges` | ⬜ |
| 03-07 T3 | CANV-06, CANV-09 | `cargo test -p tapestry-canvas-app --offline space::` | ⬜ |
| 03-08 T1 (tracer) | CANV-07 | `cargo test -p tapestry-canvas-app --offline space::tests::moving_a_folder_region_writes_folder_md_end_to_end` | ⬜ |
| 03-08 T2 | CANV-08, CANV-09 | `cargo test -p tapestry-canvas-app --offline space::` | ⬜ |
| 03-08 T3 | CANV-08 (screenshots), phase gate | depth 1/2/3 `TAPESTRY_VAULT` + `TAPESTRY_GOTO` + `TAPESTRY_SHOT` runs; full suite command | ⬜ |

Wave 0 items land in: nested-vault fixture and new store tests (03-01 T1, 03-03), shared space test helpers (03-02 T1, extended in 03-04 and 03-05), `TAPESTRY_VAULT`/`TAPESTRY_GOTO` (03-04 T2). No three consecutive tasks lack an automated command.

---

## Wave 0 Requirements

- [ ] `apps/canvas/src/space/` test modules (camera, pick, interact, cards, edges, edit, undo) and a shared test helper that builds a nested `VaultView` (reuse `shell.rs` `scanned_text`/`view_of` patterns)
- [ ] `crates/vault/tests/fixtures/nested-vault/` (folders `A`, `A/B`, `A/B/C`, notes with paragraphs and links across folders) for the store tests and screenshots
- [ ] `TAPESTRY_VAULT=<dir>` (open without remembering) and `TAPESTRY_GOTO=<folder-or-note>` (fly with no animation) env vars in `main.rs`, for screenshots
- [ ] New store tests: `write_body_*`, `link_description_*`, `restore_*`, `world_scale_precision`

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| No visible float jitter when zooming into nested folders at depths 1-3 | CANV-08 | Visual smoothness; numeric re-parenting tests cover the math | Run the fixture-vault screenshot commands (TAPESTRY_VAULT/TAPESTRY_GOTO/TAPESTRY_SHOT) and look at the PNGs; native check logged non-blocking to `.context/HUMAN-QUESTIONS.md` |
| Card text crisp at all zoom levels; IME in cards | CANV-01, CANV-04 | Rendering/IME are native | Logged non-blocking to `.context/HUMAN-QUESTIONS.md` |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 60s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
