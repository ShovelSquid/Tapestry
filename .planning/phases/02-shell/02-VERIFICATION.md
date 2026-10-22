---
phase: 02-shell
verified: 2026-10-22T17:13:21Z
status: human_needed
human_verification_deferred: "Native checks are logged non-blocking in .context/HUMAN-QUESTIONS.md #13-#21 under the unattended-run rule in .claude/CLAUDE.md. No code gaps remain. The status is human_needed only because the human list is not empty."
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
covered_digest: "v1:sha256:89060aa0fe92ebda5e411c1c82d2e468025f088f81a4fb3dd0223d653eee8415"
behavior_unverified: 1
overrides_applied: 0
re_verification:
  previous_status: passed
  previous_score: 10/11
  previous_verified: 2026-10-22T17:06:32Z
  reason: "Fix commits f8debbb (WR-01) and 255ab5d (IN-03) landed after the previous verification. The previous frontmatter said 'passed' although its human list was not empty. It is corrected to human_needed here."
  gaps_closed:
    - "02-05-REVIEW WR-01: the camera focus went stale on a snapshot refresh. It is now re-resolved against the snapshot being drawn."
  gaps_remaining: []
  regressions: []
behavior_unverified_items:
  - truth: "Terminals stay alive while hidden (ROADMAP SC4; plan 02-03 truth 'Existing App and Ide owners remain alive across view changes')"
    test: "Open Terminals from Cmd-K, start a long-running command (e.g. `ping localhost`), switch to the graph or Rules for 10+ s, then reopen Terminals."
    expected: "The same session is there, with output that kept arriving while it was hidden; no respawn."
    why_human: "The structure is sound: App.ide is never rebuilt, and each PTY's reader thread (term.rs) runs independently of drawing. But the only test (ide_handoffs_hidden_terminals_keep_session_owner) checks a local Arc that routing never touches. Liveness across hide and show needs a real PTY."
human_verification:
  - test: "HUMAN-QUESTIONS #20: open a vault with notes in at least two folders; select different notes and folders in the explorer and in Cmd-K; press Esc on the graph"
    expected: "The selected note is a dark dot (folder: dark ring) at the workspace centre, and every faint mark shifts by the same amount. Esc clears the selection and puts the vault origin back at the centre."
    why_human: "The transform, marker placement, live re-resolve and a headless egui paint of workspace() are tested. Native rendering on a populated vault was not seen, because the default world/vault is empty (non-blocking)."
  - test: "HUMAN-QUESTIONS #21: with a note selected on the graph, edit its x/y frontmatter outside Tapestry, then delete it, then switch vaults"
    expected: "A moved note stays centred, a deleted target clears the focus (and stays cleared if the note comes back), and a vault switch clears the focus. Confirm that the clear-on-switch policy is what you want."
    why_human: "WR-01 behaviour is covered by four headless tests. The native watcher path and the policy choice are for Kaelen (non-blocking)."
  - test: "HUMAN-QUESTIONS #15 / #19a: drag the docked Explorer header slowly off the left edge; then resize it, close it (x), and reopen it with Cmd-K 'Open explorer' and with Cmd-\\"
    expected: "It floats once the total drag passes ~28 px. The floating window can be moved, resized and closed, and it reopens docked."
    why_human: "drag_floats_explorer and the state transitions are unit-tested. Native egui drag is not rendered (non-blocking)."
  - test: "HUMAN-QUESTIONS #16: focus a terminal, press Cmd-K, type a query, then press Cmd-Shift-W from Terminals; check the Esc order"
    expected: "No k/w or query text reaches the PTY, and Esc follows the locked precedence."
    why_human: "The filter and router are pure functions with passing tests. Real winit key and IME events are not exercised (non-blocking)."
  - test: "HUMAN-QUESTIONS #18: restart round trip of shell.json, and the sim playhead holding while Simulation is hidden"
    expected: "The shell comes back as you left it, and the playhead holds while Simulation is hidden."
    why_human: "The serde round trip and clock_step are tested. A real quit and relaunch is not (non-blocking)."
  - test: "HUMAN-QUESTIONS #19b-e: palette scroll-to-selection, palette clicks over a terminal or marks, Enter in the vault field, and a bad path keeping the old vault refreshing"
    expected: "As described in #19"
    why_human: "The logic is covered by tests. Native rendering and focus are not exercised (non-blocking)."
  - test: "HUMAN-QUESTIONS #13 / #14: real Obsidian render check, and native FSEvents watcher delivery (Phase 1 carry-over that Phase 2's live refresh relies on)"
    expected: "As described in #13 and #14"
    why_human: "These need Obsidian and native FSEvents delivery on the host (non-blocking)."
  - test: "Terminal liveness while hidden (see behavior_unverified_items)"
    expected: "The session persists and keeps its output."
    why_human: "Needs a real PTY across view changes."
---

# Phase 2: Shell Verification Report

**Phase Goal:** The app opens on one infinite canvas showing the vault with an Obsidian-style explorer and a Cmd-K palette, every existing tool still works full-window, and egui_dock is gone.
**Verified:** 2026-10-22T17:13:21Z
**Status:** human_needed. There are no code gaps. Every human item is non-blocking and already logged in `.context/HUMAN-QUESTIONS.md` #13-#21.
**Re-verification:** Yes. This is the second re-verification, run after the 02-05 review fixes `f8debbb` (WR-01) and `255ab5d` (IN-03).

## Re-verification Summary

The previous report (17:06:32Z) is stale because two fix commits landed after it. `git log 41a0e10..HEAD -- apps/` lists only `f8debbb` and `255ab5d`. `git show --stat` shows that they touch only:
- `apps/canvas/src/shell.rs`: +140 for WR-01, then +9/-1 for IN-03, which is test-only
- `apps/canvas/src/main.rs`: +2, one comment and one call

There is no other change to `apps/`, `crates/`, `Cargo.toml` or `Cargo.lock`, and the working tree is clean for those paths.

Results:
- I re-read the camera code and the new tests.
- I ran the phase test suite once and the build once.
- I relaunched the app with a self-closing screenshot.

**WR-01 is fixed. SHELL-06 still holds and nothing regressed.**

One correction to the record: the previous frontmatter said `status: passed` while it listed human items. The decision tree rules that out, so this report uses `human_needed`. Under the project's unattended rule, none of these items blocks progress.

### WR-01 fix, checked against the code

| Concern from 02-05-REVIEW WR-01 | Code now | Test (run, ok) |
|---|---|---|
| The focus centre and scale were copied at selection time | `GraphCamera::refresh` (shell.rs:309) re-runs `resolve_navigation(view, &focus.target)` against the current snapshot. `live` (shell.rs:325) returns a refreshed copy | `camera_focus_follows_a_note_moved_in_a_new_snapshot`: Alpha gets `x: 900, y: -400`. Without a refresh, the focused marker and the INK r=5 paint still sit at `canvas.center()`. After `refresh`, `center()` equals the moved point |
| A folder centroid shift | Same path: `resolve_navigation` calls `folder_world_centers` on the new index | `camera_focus_follows_a_folder_centroid_that_shifts` (Gamma at 3000,2000 moves the centroid, and the focused ring stays centred) |
| A deleted target leaves a ghost point | `resolve_navigation` returns None, so `focus = None` | `camera_focus_clears_when_the_target_is_deleted`: no focused marker and no INK paint. The focus stays cleared when the note returns, and a view with no snapshot also clears it |
| A vault switch carries the focus and a matching key across | `ResolvedNavigation.root` is recorded, and `refresh` clears the focus when `snapshot.root != focus.root` | `camera_focus_does_not_carry_into_another_vault_with_the_same_key` (the camera returns to `default()`, zoom 1, centre origin) |
| The consumer must use the live camera | `workspace_markers` (shell.rs:446) and `workspace()` (shell.rs:2657) both start with `camera.live(view)`, so the markers, centre and title share one snapshot. main.rs:1649 calls `self.graph_camera.refresh(&view)` immediately before `shell::workspace(ui, &view, &self.graph_camera)` (main.rs:1650), and `view` is the same value the explorer Navigate used | All 10 `camera_*` tests and both `navigation_*` tests are `ok` in the saved run |

The fix cannot clear the focus by accident during loading. `vault_host::publish` only replaces `snapshot` when the new value is `Some` (vault_host.rs:548), and errors keep the old snapshot (`publish_error_keep_snapshot`). After the first publish, `view.snapshot` is never None again, so `refresh` cannot drop the focus on a transient load. IN-03 is test-only: `world_to_screen` on `[1e300,0]`, `[0,NaN]` and Far.md's centre now asserts non-finite output directly. The test passes.

## Goal Achievement

### Observable Truths

| # | Truth | Status | Evidence |
|---|-------|--------|----------|
| 1 | SC1: Launching shows a single canvas of the vault with no dock panes, and `egui_dock` is absent. The vault defaults to `world/vault/` (created if missing), any folder can be opened, and the last one is reopened. | ✓ VERIFIED (regression check) | `grep -rn 'egui_dock\|DockState\|DockArea\|egui-dock'` over apps, crates, Cargo.toml and Cargo.lock finds nothing. A new launch (`TAPESTRY_SHOT=<scratch>/reverify2-graph.png:0.5 target/debug/tapestry-canvas`) exited 0 by itself and wrote an 87 KB PNG. It shows the top bar, the docked Explorer with "This vault is empty", a blank workspace, and no dock panes. `ls -lT ~/.local/state/tapestry/` is identical before and after. The vault_host startup, remembered and fallback tests pass. |
| 2 | SC2a: The explorer lists folders and notes, can be resized, closed and reopened, and floats on drag. | ✓ VERIFIED (regression check; native drag is in human verification) | The explorer code is untouched by these commits. The explorer tests pass. |
| 3 | SC2b / SHELL-06: Selecting a note or folder in the explorer or palette moves the camera to it. | ✓ VERIFIED (strengthened by WR-01) | Transform: `world_to_screen` (shell.rs:356). Consumer: `workspace()` paints `workspace_markers` through the live camera. Wiring: explorer Navigate at main.rs:1644, then refresh and workspace at 1649-1650; palette Navigate at main.rs:1724. Esc graph cancel clears the focus (main.rs:529). The selected item now stays centred across watcher refreshes, not only in the frame where it was selected. Behavioural tests: the original 6 `camera_*` tests (numeric two-target, explorer and palette selection, headless egui paint, folder targets, clamps, off-canvas) plus the 4 WR-01 tests all pass. |
| 4 | SC3: Cmd-K opens a fuzzy palette of every tool, note, folder and command, and opens while a terminal has focus. | ✓ VERIFIED (regression check) | shell_input.rs is unchanged. The palette and router tests pass. |
| 5 | SC4: Every tool opens full-window from the palette. Highlights, tab notes and marks work. Screenshots can be taken from any view. | ✓ VERIFIED (regression check) | The routing code is unchanged. The `tool_routing_*` and `screenshot_routing_*` tests pass, and the screenshot fired from the graph view. |
| 6 | SC4 / 02-03: Terminals stay alive while hidden, and the App and Ide owners persist across views. | ⚠️ PRESENT_BEHAVIOR_UNVERIFIED | Unchanged. The structure is sound, but the only test is tautological. Routed to human verification. |
| 7 | SC5: Esc router precedence holds, the exit chord never reaches the PTY, and sim keys fire only in the sim. | ✓ VERIFIED (regression check) | The `input_router_*` tests pass. shell_input.rs is unchanged. The main.rs change sits in the workspace draw path, not in the input path. |
| 8 | 02-01: The single vault worker publishes snapshots, and the UI never waits. | ✓ VERIFIED (regression check) | vault_host.rs is unchanged, and its worker tests pass. `refresh` is pure CPU over the already-cloned view, with no lock and no I/O. |
| 9 | 02-04: The sim clock runs only while Simulation is visible, and screenshots don't wait for sim ticks. | ✓ VERIFIED (regression check) | The `screenshot_routing_*` tests pass. |
| 10 | 02-04: No dock state remains, and the legacy layout and Tab-derived mark keys stay safe. | ✓ VERIFIED (regression check) | The `shell_legacy_layout_*` and `tool_routing_keeps_tab_debug_identities_for_marks_and_fill` tests pass. |
| 11 | All 16 earlier code-review fixes remain in place. | ✓ VERIFIED (regression check) | The new commits only add code (the WR-01 diff is +142/-0, and IN-03 is a test). Every earlier regression test passes. |

**Score:** 10/11 truths verified (1 present, behavior-unverified)

### Required Artifacts

| Artifact | Expected | Status | Details |
|----------|----------|--------|---------|
| `apps/canvas/src/shell.rs` | Camera transform, shared world-point helpers, `workspace_markers`, `workspace()` painting through the camera, and now `refresh`/`live` | ✓ VERIFIED | Substantive and wired. `refresh` is called from main.rs, and `live` is called from `workspace_markers` and `workspace()` |
| `apps/canvas/src/main.rs` | Startup wiring, hosted views, input hook, clock and screenshot | ✓ VERIFIED | One added call at 1649. Everything else is unchanged |
| `apps/canvas/src/vault_host.rs` | Vault worker | ✓ VERIFIED | Unchanged |
| `apps/canvas/src/shell_input.rs` | Chord filter, Esc router, sim key gate | ✓ VERIFIED | Unchanged |
| `apps/canvas/Cargo.toml` | No egui_dock | ✓ VERIFIED | Absent |

### Key Link Verification

| From | To | Via | Status | Details |
|------|----|-----|--------|---------|
| main.rs graph branch | `GraphCamera::refresh`, then `shell::workspace` | `self.graph_camera` with the same `view` | ✓ WIRED | main.rs:1649-1650 |
| shell.rs `workspace()` / `workspace_markers` | `GraphCamera::live` → `resolve_navigation` → `world_to_screen` | live camera | ✓ WIRED | shell.rs:2657, 446 |
| shell.rs `resolve_navigation` | marker world points | `note_world_center`, `folder_world_centers` | ✓ WIRED | Both are used in both places |
| Explorer and palette Navigate | `GraphCamera::navigate` | `NavigationTarget` | ✓ WIRED | main.rs:1644, 1724 |
| main.rs | vault_host.rs / shell_input.rs / marks.rs | as before | ✓ WIRED | Unchanged |

### Data-Flow Trace (Level 4)

| Artifact | Data Variable | Source | Produces Real Data | Status |
|----------|---------------|--------|--------------------|--------|
| Workspace markers | `snapshot.index.notes[].placed`, `folders[].world` | Worker `scan` and `VaultIndex::build` | Yes | ✓ FLOWING |
| Workspace camera | `focus.center/scale/title` | `resolve_navigation`, re-run every frame against the current snapshot | Yes | ✓ FLOWING (no longer a stale copy) |
| Explorer rows / palette entries / vault status | as before | as before | Yes | ✓ FLOWING |

### Behavioral Spot-Checks

| Behavior | Command | Result | Status |
|----------|---------|--------|--------|
| Phase test suite (run once, output saved) | `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline` | Exit 0. canvas: 21 passed. canvas-app: **91 passed, 2 ignored** (87 before, plus the 4 WR-01 tests). vault: 9+18+33+2+4+18+5+20+1+3. 225 passed in total, 0 failed | ✓ PASS |
| The 10 camera and 2 navigation tests | grep of the saved run | All 12 `... ok` | ✓ PASS |
| Build | `cargo build -p tapestry-canvas -p tapestry-canvas-app --offline` | Finished. Only the 2 known vault_host.rs dead-code warnings (`Rescan`, `request_rescan`, IN-01). None from shell.rs or main.rs | ✓ PASS |
| App launches and closes itself | `TAPESTRY_SHOT=<scratch>/reverify2-graph.png:0.5 target/debug/tapestry-canvas` | Exit 0, 87 KB PNG, no panic, state folder unchanged | ✓ PASS |

### Probe Execution

No probes are declared, and this phase has no `scripts/*/tests/probe-*.sh`. SKIPPED.

### Requirements Coverage

| Requirement | Source Plan | Description | Status | Evidence |
|-------------|-------------|-------------|--------|----------|
| VAULT-01 | 02-01, 02-02 | Open any folder as a vault; remember the last; default `world/vault/` | ✓ SATISFIED | Truth 1 |
| SHELL-01 | 02-01, 02-04 | One infinite 2D canvas showing the vault; egui_dock removed | ✓ SATISFIED | Truth 1. Read-only marker stub per D-02. Pan and zoom belong to Phase 3 CANV-01 |
| SHELL-02 | 02-02 | Explorer: list, resize, close and reopen, float | ✓ SATISFIED | Truth 2 |
| SHELL-03 | 02-02, 02-03 | Cmd-K fuzzy palette | ✓ SATISFIED | Truth 4 |
| SHELL-04 | 02-03, 02-04 | Every tool full-window; overlays still work | ✓ SATISFIED | Truth 5 (terminal liveness is truth 6, behavior-unverified) |
| SHELL-05 | 02-03, 02-04 | Esc router, exit chord, sim keys | ✓ SATISFIED | Truth 7 |
| SHELL-06 | 02-02, 02-05 | Selecting a note or folder moves the camera to it | ✓ SATISFIED | Truth 3, now stable across snapshot refreshes. It centres without animation, which was accepted earlier |

No requirements are orphaned. Phase 2 maps exactly VAULT-01 and SHELL-01 through SHELL-06.

### Anti-Patterns Found

| File | Line | Pattern | Severity | Impact |
|------|------|---------|----------|--------|
| crates/vault/src/index.rs (Phase 1) | 222-240 | Each folder's unpositioned notes are laid out from the same (0,0) anchor, so items from different folders can share a world point | ⚠️ Warning | Carried. The camera still moves to each item's world point. Phase 3 SC4 owns this. Logged in HUMAN-QUESTIONS #20 |
| apps/canvas/src/vault_host.rs | 494-498, 535-541 | `clear_error` also clears the WR-03 startup fallback notice on the first successful rescan | ⚠️ Warning | Carried, unchanged |
| apps/canvas/src/shell.rs | `ide_handoffs_hidden_terminals_keep_session_owner` | Tautological Arc assertion | ⚠️ Warning | Leaves truth 6 without evidence (carried) |
| apps/canvas/src/shell.rs | 309-322 | Once a focus is cleared it stays cleared. If an editor saves by deleting and then writing, the 100 ms poll can catch the gap, publish a snapshot without the note, and drop the selection | ℹ️ Info | New with WR-01. This is the policy the reviewer recommended. The worst case is a lost selection, never a wrong mark. The policy is surfaced to Kaelen in #21 |
| apps/canvas/src/shell.rs | `workspace()` + `workspace_markers` | `live()` re-resolves twice per frame, and each folder resolve recomputes `folder_world_centers` | ℹ️ Info | O(notes) per frame on top of the existing per-frame marker pass. Accepted for the stub (T-02-13). The Phase 3 LOD camera replaces it |
| apps/canvas/src/shell.rs | 02-05-REVIEW IN-01, IN-02, IN-04, IN-05 | Case-variant duplicate focus, non-finite centre falls back to the origin, duplicated fixture, rustfmt drift | ℹ️ Info | Deliberately left alone per 02-05-REVIEW-FIX. None of them affects the goal |
| apps/canvas/src/vault_host.rs | 42, 251 | Dead `Command::Rescan` / `request_rescan` | ℹ️ Info | 2 compiler warnings (carried) |

There are no TBD, FIXME, XXX, TODO, HACK, `todo!` or `unimplemented!` markers in shell.rs or main.rs. Earlier IN-04 (the camera focus survived a vault switch) is now closed by the root check in `refresh`.

### Human Verification Required (non-blocking, end-of-phase)

All of these are logged for Kaelen in `.context/HUMAN-QUESTIONS.md` #13-#21. Except for terminal liveness, each one is backed by passing logic or paint tests.

1. **Graph camera on a real vault** (#20). On a multi-folder vault, select notes and folders from the explorer and from Cmd-K, then press Esc. Expected: the dark dot or ring is at the centre, the faint marks shift by the same amount, and Esc returns the origin to the centre.
2. **WR-01 focus policy** (#21). Move a selected note on disk and it stays centred. Delete it and the focus clears. Switch vaults and the focus clears. Confirm that the clear-on-switch policy is what you want.
3. **Explorer drag-to-float, resize, close, reopen** (#15, #19a).
4. **Terminal focus and chords, Esc order** (#16).
5. **Restart round trip and sim playhead hold** (#18).
6. **Review-fix interactions** (#19b-e).
7. **Obsidian render and native FSEvents checks** (#13, #14; Phase 1 carry-over).
8. **Terminal liveness while hidden** (truth 6). Run `ping localhost`, hide Terminals for 10 s, then reopen. Expected: the same session, with output that kept arriving.

### Gaps Summary

There are no gaps. The WR-01 fix is real:
- The camera re-resolves its focus against the snapshot being drawn, in both `workspace_markers` and `workspace()`.
- The stored focus is refreshed every frame in main.rs before drawing.
- It clears when the target disappears or the vault root changes.
- Four new behavioural tests cover a moved note, a shifted folder centroid, a deleted target and a vault switch. They exercise the real `workspace_markers` and a headless paint of the real `workspace()`.

SHELL-06 therefore holds across live vault refreshes, not only in the frame where the selection was made. All 225 tests in the three packages pass, the build has only the 2 known warnings, and the app still launches into the single-canvas shell.

The status is `human_needed`, not `passed`, only because of the native checks and the one behavior-unverified truth (terminal liveness). All of them are already logged in HUMAN-QUESTIONS, and under the project's unattended rules none of them blocks progress.

---

_Verified: 2026-10-22T17:13:21Z_
_Verifier: Claude (gsd-verifier)_
