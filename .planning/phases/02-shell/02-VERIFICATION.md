---
phase: 02-shell
verified: 2026-10-22T17:06:32Z
status: passed
human_verification_deferred: "Human checks deferred non-blocking to .context/HUMAN-QUESTIONS.md #13-#21 per unattended-run rule (.claude/CLAUDE.md); WR-01 from 02-05-REVIEW fixed in f8debbb"
score: 10/11 must-haves verified
covered_files:
  - .planning/REQUIREMENTS.md
  - .planning/phases/02-shell/02-01-PLAN.md
  - .planning/phases/02-shell/02-01-SUMMARY.md
  - .planning/phases/02-shell/02-02-PLAN.md
  - .planning/phases/02-shell/02-02-SUMMARY.md
  - .planning/phases/02-shell/02-03-PLAN.md
  - .planning/phases/02-shell/02-03-SUMMARY.md
  - .planning/phases/02-shell/02-04-PLAN.md
  - .planning/phases/02-shell/02-04-SUMMARY.md
  - .planning/phases/02-shell/02-05-PLAN.md
  - .planning/phases/02-shell/02-05-SUMMARY.md
  - apps/canvas/Cargo.toml
  - apps/canvas/src/ide.rs
  - apps/canvas/src/main.rs
  - apps/canvas/src/marks.rs
  - apps/canvas/src/notes.rs
  - apps/canvas/src/shell.rs
  - apps/canvas/src/shell_input.rs
  - apps/canvas/src/vault_host.rs
covered_digest: "v1:sha256:179e0b2bba7a7207dd4f071f2767907d7566b4fbdc857d6f65b30791e394cf37"
behavior_unverified: 1
overrides_applied: 0
re_verification:
  previous_status: gaps_found
  previous_score: 9/11
  gaps_closed:
    - "Selecting a note or folder in the explorer or palette moves the camera to it (ROADMAP SC2, second clause; SHELL-06)"
  gaps_remaining: []
  regressions: []
behavior_unverified_items:
  - truth: "Terminals stay alive while hidden (ROADMAP SC4; plan 02-03 truth 'Existing App and Ide owners remain alive across view changes')"
    test: "Open Terminals from Cmd-K, start a long-running command (e.g. `ping localhost`), switch to the graph or Rules for 10+ s, then reopen Terminals."
    expected: "The same session is there, with output that kept arriving while it was hidden; no respawn."
    why_human: "Structurally sound: App.ide is never rebuilt, and each PTY's reader thread (term.rs) runs independently of drawing. But the only test (ide_handoffs_hidden_terminals_keep_session_owner) checks a local Arc that routing never touches. Liveness across hide and show needs a real PTY."
human_verification:
  - test: "HUMAN-QUESTIONS #20: open a vault with notes in at least two folders; select different notes and folders in the explorer and in Cmd-K; press Esc on the graph"
    expected: "The selected note is a dark dot (folder: dark ring) at the workspace centre and every faint mark shifts by the same amount; Esc clears the selection and puts the vault origin back at the centre"
    why_human: "Transform, marker placement and a headless egui paint of workspace() are tested; native rendering on a populated vault was not seen (default world/vault is empty and there is no env hook to pick a vault or a selection without writing state) (non-blocking)"
  - test: "HUMAN-QUESTIONS #15 / #19a: drag the docked Explorer header slowly off the left edge; then resize, close (x), and reopen it via Cmd-K 'Open explorer' and Cmd-\\"
    expected: "It floats once the total drag passes ~28 px, the floating window can be moved, resized, and closed, and it reopens docked"
    why_human: "drag_floats_explorer and the state transitions are unit-tested; native egui drag and Window current_pos handling are not rendered (non-blocking)"
  - test: "HUMAN-QUESTIONS #16: focus a terminal, press Cmd-K, type a query, then Cmd-Shift-W from Terminals; check the Esc order (palette, opened card in Files, hosted view, graph cancel)"
    expected: "No k/w or query text reaches the PTY; Esc follows the locked precedence"
    why_human: "The filter and router are pure functions with passing tests; real winit key or IME event shapes are not exercised (non-blocking)"
  - test: "HUMAN-QUESTIONS #18: restart round trip of shell.json (explorer mode, width, position, selection, files folder, editors) and the sim playhead not moving while hidden"
    expected: "The shell comes back as left; the playhead holds while Simulation is hidden"
    why_human: "Serde round trip and clock_step are tested; a real quit and relaunch is not (non-blocking)"
  - test: "HUMAN-QUESTIONS #19b-e: palette scroll-to-selection, palette clicks over a terminal or marks, Enter in the vault field, a bad path keeps the old vault refreshing"
    expected: "As described in #19"
    why_human: "Logic covered by tests; native rendering and focus not exercised (non-blocking)"
  - test: "Terminal liveness while hidden (see behavior_unverified_items)"
    expected: "Session persists and keeps output"
    why_human: "Needs a real PTY across view changes"
---

# Phase 2: Shell Verification Report

**Phase Goal:** The app opens on one infinite canvas showing the vault with an Obsidian-style explorer and a Cmd-K palette, every existing tool still works full-window, and egui_dock is gone.
**Verified:** 2026-10-22T17:06:32Z
**Status:** passed (human checks deferred to .context/HUMAN-QUESTIONS.md #13-#21; unattended run)
**Re-verification:** Yes (after gap closure by plan 02-05)

## Re-verification Summary

The previous run (2026-10-22T10:30:00Z) found `gaps_found`, 9/11, with one blocker: SHELL-06 / SC2b. `GraphCamera.focus` was computed but nothing read it, and `workspace()` drew a fixed dot at `canvas.center()`. Plan 02-05 (`gap_closure: true`, commits `8c354c6`, `e4373e2`, `6c84c92`, `f52fb8e`) changed only `apps/canvas/src/shell.rs`. `git diff --stat a4f7840 HEAD` shows no change to `main.rs`, `vault_host.rs`, `shell_input.rs` or `Cargo.toml`. I re-checked the gap in full against the code, then ran the full phase suite once as a regression check. **The gap is closed. No regressions.**

## Goal Achievement

### Observable Truths

| # | Truth | Status | Evidence |
|---|-------|--------|----------|
| 1 | SC1: Launching shows a single canvas of the vault with no dock panes. `egui_dock` is absent. The vault defaults to `world/vault/` (created if missing), any folder can be opened, and the last one is reopened. | ✓ VERIFIED (regression check) | `grep -rn 'egui_dock\|DockState\|DockArea\|egui-dock'` over apps, crates, Cargo.toml and Cargo.lock finds nothing. A new screenshot run (`TAPESTRY_SHOT=…/reverify-graph.png:0.5 target/debug/tapestry-canvas`) exited 0 and closed by itself. It shows the top bar, the docked Explorer ("This vault is empty"), a blank workspace, and no dock panes. `~/.local/state/tapestry/*` mtimes and sizes are identical before and after. The vault tests (startup, remembered, fallback) still pass. |
| 2 | SC2a: The explorer lists folders and notes, can be resized, closed and reopened, and floats on drag. | ✓ VERIFIED (regression check; native drag in human verification) | Code unchanged since the last verification outside shell.rs. In shell.rs the diff only adds camera code and `workspace()` marker painting. The explorer tests still pass in the 87-test run. |
| 3 | SC2b / SHELL-06: Selecting a note or folder in the explorer or palette moves the camera to it. | ✓ VERIFIED (previously FAILED) | **Transform:** `GraphCamera::world_to_screen` (shell.rs ~327) computes `canvas.center() + (world - center()) * zoom()`. `center()` and `zoom()` read `focus`, with sanitizing. **Consumer:** `workspace()` (shell.rs 2509+) paints exactly `workspace_markers(view, camera, canvas)`, which places every note and every non-root folder through `world_to_screen`. The old fixed `crate::DOT` dot is gone. **Shared world point:** `resolve_navigation` now reads `note_world_center` and `folder_world_centers`, the same helpers the markers use. **Wiring:** main.rs:1644 `ExplorerAction::Navigate` calls `graph_camera.navigate`, then main.rs:1648 calls `shell::workspace(ui, &view, &self.graph_camera)`. main.rs:1722 handles `PaletteAction::Navigate` the same way. Esc graph cancel (main.rs:529) clears focus, so the origin returns to the centre. **Behavioral tests (run, all ok):** `camera_two_targets_place_the_same_world_point_differently` (the same point lands at different screen positions, the offset equals the world offset, and each target maps to `canvas.center()`). `camera_selecting_a_note_moves_it_to_the_canvas_center_and_moves_the_rest` (it starts from a real explorer row and a real palette entry). `camera_workspace_paints_the_selected_note_at_the_canvas_center`: a headless `egui::Context::run_ui` of the real `workspace()` shows an INK r=5 circle at (400,300) and Beta's FAINT circle at the offset point, and the two swap after re-selection. `camera_folder_targets_center_their_marker_and_match_navigation` (the Folder.md world point and scale, the descendant centroid, and an empty folder). The camera does not animate. That is accepted as before ("centring without animation would be enough"). |
| 4 | SC3: Cmd-K opens a fuzzy palette of every tool, note, folder and command, and opens while a terminal has focus. | ✓ VERIFIED (regression check) | shell_input.rs and main.rs are unchanged. The palette and router tests pass. |
| 5 | SC4: Every tool opens full-window from the palette. Highlights, tab notes and marks work. Screenshots can be taken from any view. | ✓ VERIFIED (regression check) | Routing code is unchanged. The `tool_routing_*` and `screenshot_routing_*` tests pass. The graph screenshot above fired from a non-sim view. |
| 6 | SC4 / 02-03: Terminals stay alive while hidden, and the App and Ide owners persist across views. | ⚠️ PRESENT_BEHAVIOR_UNVERIFIED | Unchanged from the previous run. The structure is sound, but the only test is tautological. Routed to human verification. |
| 7 | SC5: Esc router precedence holds, the exit chord never reaches the PTY, and sim keys fire only in the sim. | ✓ VERIFIED (regression check) | The `input_router_*` tests pass. shell_input.rs is unchanged. |
| 8 | 02-01: The single vault worker publishes snapshots, and the UI never waits. | ✓ VERIFIED (regression check) | vault_host.rs is unchanged. Its worker tests pass. |
| 9 | 02-04: The sim clock runs only while Simulation is visible, and screenshots don't wait for sim ticks. | ✓ VERIFIED (regression check) | The `screenshot_routing_*` tests pass. |
| 10 | 02-04: No dock state remains, and the legacy layout and Tab-derived mark keys stay safe. | ✓ VERIFIED (regression check) | The `shell_legacy_layout_*` and `tool_routing_keeps_tab_debug_identities_for_marks_and_fill` tests pass. |
| 11 | All 16 code-review fixes remain in place. | ✓ VERIFIED (regression check) | No file the fixes touched changed outside shell.rs. The shell.rs diff touches only the camera, `resolve_navigation`'s centre computation (same behaviour, now through shared helpers, and the existing navigation tests pass), and `workspace()` painting. All regression tests pass. |

**Score:** 10/11 truths verified (1 present, behavior-unverified)

Plan 02-05 must-haves (merged into truth 3; each checked):

| 02-05 truth | Status | Evidence |
|---|---|---|
| A selected note's marker is painted at canvas.center(), and the others move by the same offset | ✓ | `camera_selecting_a_note…`, `camera_workspace_paints…` |
| A selected folder's marker (Folder.md point, else centroid) is at the centre | ✓ | `camera_folder_targets…` (Mapped at 500,-200 with zoom 2, and a nested Research/Deep) |
| One transform; with no target the origin is at the centre and zoom is 1 | ✓ | `world_to_screen`; the test asserts `GraphCamera::default().world_to_screen(canvas,[0,0]) == canvas.center()` |
| Numeric two-target test | ✓ | `camera_two_targets…` |
| Shared helpers for the marker and the camera target | ✓ | `resolve_navigation` calls `note_world_center` and `folder_world_centers`, and the test checks that `resolved.center` matches `folder_world_centers` for 4 folders |
| Bad layout values cannot break the painter | ✓ | `camera_zoom_is_clamped…` (0, -3, NaN, inf, 1e9, 1e-9) and `camera_markers_skip_off_canvas…` (x=1e300 dropped, x=5000 dropped) |
| Viewport clips off-canvas content and centres targets | ✓ | Markers are filtered to `canvas.expand(24)`. Painting happens inside a `CentralPanel` ui, whose clip rect is the panel |
| Populated stub, checked via `workspace_markers` and a headless paint (`verification: backstop`) | ✓ | Explicit behavioral evidence, not presence: I ran the headless egui paint of the real `workspace()` and it passes. Native look on a real vault is in human verification (#20) |
| cargo build and test pass | ✓ | See spot-checks |

### Required Artifacts

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `apps/canvas/src/shell.rs` | `fn world_to_screen`, `fn folder_world_centers`, `workspace_markers`, and a `workspace()` that paints through the camera | ✓ VERIFIED | `verify.artifacts` 2/2 passed. Substantive (about 150 lines of logic plus 6 tests) and wired (`workspace()` calls `workspace_markers`, and main.rs calls `workspace`) |
| `apps/canvas/src/vault_host.rs` | Vault worker | ✓ VERIFIED | Unchanged |
| `apps/canvas/src/shell_input.rs` | Chord filter, Esc router, sim key gate | ✓ VERIFIED | Unchanged |
| `apps/canvas/src/main.rs` | Startup wiring, hosted views, raw input hook, clock and screenshot | ✓ VERIFIED | Unchanged. The Navigate call sites feed `workspace` |
| `apps/canvas/Cargo.toml` | No egui_dock | ✓ VERIFIED | Absent |

### Key Link Verification

`gsd query verify.key-links` could not parse the 02-05 `from:` fields because they are prose, not bare paths. I verified each link by hand.

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| shell.rs `workspace()` | `GraphCamera::world_to_screen` | `workspace_markers(view, camera, canvas)` | ✓ WIRED | Line ~2516 loops over `workspace_markers`. `place` closure calls `camera.world_to_screen` |
| shell.rs `resolve_navigation` | `workspace_markers` | `note_world_center`, `folder_world_centers` | ✓ WIRED | Both helpers are called in both places |
| main.rs Explorer/Palette Navigate | `GraphCamera::navigate`, then `shell::workspace` | `self.graph_camera` | ✓ WIRED | main.rs:1644, 1648, 1722 |
| Explorer and palette | Graph workspace camera | Same NavigationTarget | ✓ WIRED (was PARTIAL) | The camera's centre and zoom now reach rendering |
| main.rs | vault_host.rs / shell_input.rs / marks.rs | as before | ✓ WIRED | Unchanged |

### Data-Flow Trace (Level 4)

| Artifact | Data Variable | Source | Produces Real Data | Status |
|----------|---------------|--------|--------------------|--------|
| Workspace markers | `snapshot.index.notes[].placed`, `folders[].world` | Worker `scan` and `VaultIndex::build` | Yes | ✓ FLOWING |
| Workspace camera | `GraphCamera.focus.center/scale` | `resolve_navigation` from the index | Yes, read by `center()` and `zoom()` in `world_to_screen` | ✓ FLOWING (was DISCONNECTED) |
| Explorer rows / palette entries / vault status | as before | as before | Yes | ✓ FLOWING |

### Behavioral Spot-Checks

| Behavior | Command | Result | Status |
|----------|---------|--------|--------|
| Phase test suite (run once) | `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline` | exit 0. canvas 21, canvas-app **87 passed** / 2 ignored (81 baseline + 6 camera), vault 9+18+33+2+4+18+5+20+1+3. 0 failed | ✓ PASS |
| The 6 camera tests and 2 navigation tests | (same saved run, grepped) | all 8 `... ok` | ✓ PASS |
| Build warnings | `cargo build -p tapestry-canvas-app --offline` | Only the 2 known vault_host.rs dead-code warnings (IN-01). None from shell.rs | ✓ PASS |
| App still launches and self-closes | `TAPESTRY_SHOT=<scratch>/reverify-graph.png:0.5 target/debug/tapestry-canvas` | exit 0, an 87 KB PNG, no panic, state files unchanged | ✓ PASS |
| Planning docs | `git diff e5fb82c HEAD -- .planning/REQUIREMENTS.md` | SHELL-06 is `[x]` / Complete, and the code now supports it | ✓ consistent |

### Probe Execution

No probes declared, and this phase has no `scripts/*/tests/probe-*.sh`. SKIPPED.

### Requirements Coverage

| Requirement | Source Plan | Description | Status | Evidence |
|-------------|-------------|-------------|--------|----------|
| VAULT-01 | 02-01, 02-02 | Open any folder as a vault; remember the last; default `world/vault/` | ✓ SATISFIED | Truth 1 |
| SHELL-01 | 02-01, 02-04 | One infinite 2D canvas showing the vault; egui_dock removed | ✓ SATISFIED | Truth 1. The workspace now shows the vault's notes and folders as marks (read-only stub per D-02). Pan and zoom are Phase 3 CANV-01 |
| SHELL-02 | 02-02 | Explorer: list, resize, close and reopen, float | ✓ SATISFIED | Truth 2 |
| SHELL-03 | 02-02, 02-03 | Cmd-K fuzzy palette | ✓ SATISFIED | Truth 4 |
| SHELL-04 | 02-03, 02-04 | Every tool full-window; overlays still work | ✓ SATISFIED | Truth 5 (terminal liveness: truth 6, behavior-unverified) |
| SHELL-05 | 02-03, 02-04 | Esc router, exit chord, sim keys | ✓ SATISFIED | Truth 7 |
| SHELL-06 | 02-02, 02-05 | Selecting a note or folder flies the camera to it | ✓ SATISFIED | Truth 3. Centring with no animation, as accepted in the previous report |

No orphaned requirements. REQUIREMENTS.md maps exactly VAULT-01 and SHELL-01 to SHELL-06 to Phase 2, and every ID appears in plan frontmatter.

### Anti-Patterns Found

| File | Line | Pattern | Severity | Impact |
|------|------|---------|----------|--------|
| crates/vault/src/index.rs (Phase 1, not modified here) | 222-240 | Each folder's unpositioned notes are laid out from the same (0,0) anchor | ⚠️ Warning | `folder_world_centers` and the note markers use the index's placement as it is. Notes (and folder centroids) from different folders can share a world point. Selecting `A/First.md` and then `B/First.md` leaves the camera in the same place, and only which mark is ink changes. The camera does move to each item's world position, so SC2b holds. The overlap comes from the world model, and Phase 3 SC4 ("each top-level folder occupies its own world region") explicitly addresses it. It is acknowledged in the 02-05 SUMMARY and HUMAN-QUESTIONS #20 |
| apps/canvas/src/vault_host.rs | 494-498, 535-541 | WR-01 `clear_error` also clears the WR-03 startup fallback notice on the first successful rescan | ⚠️ Warning | Carried from the previous run, unchanged |
| apps/canvas/src/shell.rs | `ide_handoffs_hidden_terminals_keep_session_owner` | Tautological Arc assertion | ⚠️ Warning | No evidence for truth 6 (carried) |
| apps/canvas/src/shell.rs | `workspace_markers` | Recomputes `folder_world_centers` and iterates all notes every frame | ℹ️ Info | Accepted as T-02-13 for the stub; Phase 3 LOD camera replaces it |
| apps/canvas/src/vault_host.rs | 42, 251 | Dead `Command::Rescan` / `request_rescan` (IN-01) | ℹ️ Info | 2 compiler warnings (carried) |
| apps/canvas/src/main.rs | 529, 1644 | Camera focus survives a vault switch (IN-04) | ℹ️ Info | Carried. With a stale target, `workspace_markers` marks nothing as focused, so no ink mark is wrong, but the stale title and offset centre remain |
| apps/canvas/src/shell_input.rs / main.rs | 33-40 / 318-319 | IN-08 Ctrl off macOS; IN-09 compile-time vault path | ℹ️ Info | Carried |

No TBD, FIXME, XXX, TODO, HACK, `todo!` or `unimplemented!` in shell.rs (the only file modified in this round).

### Human Verification Required (non-blocking, end-of-phase)

All of these are logged for Kaelen in `.context/HUMAN-QUESTIONS.md` (#15, #16, #18, #19, #20). Except for terminal liveness, each is backed by passing logic or paint tests.

1. **Graph camera on a real vault** (#20, harvested from the 02-05 plan's `<human-check>`). Test: on a multi-folder vault, select notes and folders from the explorer and Cmd-K, then press Esc. Expected: the selected dark dot or ring sits at the centre, the faint marks shift by the same amount, and Esc puts the origin back at the centre.
2. **Explorer drag-to-float, resize, close, reopen** (#15, #19a).
3. **Terminal focus and chords, Esc order** (#16).
4. **Restart round trip and sim playhead hold** (#18).
5. **Review-fix interactions** (#19b-e).
6. **Terminal liveness while hidden** (truth 6). Test: run `ping localhost`, hide Terminals for 10 s, then reopen. Expected: the same session, with continued output.

### Gaps Summary

There are no gaps. The SHELL-06 blocker is closed in the terms the previous report set:

- `workspace()` places everything through `screen = canvas.center() + (world - focus.center) * zoom`.
- Every indexed note and non-root folder gets a marker at its world position.
- A numeric test shows that two targets put the same world point in different places and that each target lands on `canvas.center()`.
- A headless paint of the real `workspace()` confirms the ink mark is at the centre after selection from either surface.

The new code is hardened against bad vault layout values, and the 81 previously passing canvas-app tests plus the canvas and vault suites still pass.

The status is `human_needed` rather than `passed` only because of the non-blocking native checks above and the one behavior-unverified truth (terminal liveness), all already logged in HUMAN-QUESTIONS. Under the project's unattended rules, none of these blocks progress. The cross-folder overlap of default note placement is a world-model limitation owned by Phase 3 SC4, not a Phase 2 gap.

---

_Verified: 2026-10-22T17:06:32Z_
_Verifier: Claude (gsd-verifier)_
