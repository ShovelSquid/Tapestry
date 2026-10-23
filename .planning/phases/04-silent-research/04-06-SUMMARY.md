---
phase: 04-silent-research
plan: "06"
subsystem: canvas-research-chip
status: complete
tags: [research, canvas, chip, popover, palette, phase-gate, live-smoke]
requires:
  - "04-01: ResearchHost::{status, counters, running, pause, set_cap, tavily, poll, sync, edited}, test_support::{RouteHttp, fake_host, keyless, temp_cache}, Space::research_found"
  - "04-02: the worker answers SetDailyCap with Counters then the resting status, Pause with Paused or the resting status; state.json keeps pause, cap and today"
  - "04-04 / 04-05: SourceCache, CardLook, provider_name, openable_url, Space::source_action, the research fixture, temp_research_vault"
provides:
  - "space::chip::{ResearchUi, ResearchIntent, Dot, FOUND_SECONDS, chip_face, status_label, counter, chip_width, chip_rect, show_chip, status_sentence, usage_line, waiting_line, disclosure, PopoverModel, PopoverOut, show_popover}"
  - "Space::{set_research, take_research_intents, open_research_popover, selected_source}; Show (fly to the newest suggested card); breadcrumb kept 16 short of the chip; Esc closes the popover first"
  - "ResearchHost::ui"
  - "shell::{PaletteAction::{ToggleResearch, ResearchSettings, KeepSource, DismissSource, OpenSourceLink}, research_palette_entries}"
  - "sources::found_ms is pub"
  - "research_host::tests::live_providers_bring_source_cards (ignored, network)"
affects: [phase-4-verification, phase-5-proposals]
tech-stack:
  added: []
  patterns:
    - "Screen-space chrome over the canvas lives in its own foreground egui::Area (as the breadcrumb does), so the canvas gesture machine never sees its presses"
    - "Chrome that must not animate turns off Area::fade_in"
    - "A value sent to a worker shows at once (cap_sent / pause_sent) until the worker's answer matches it"
    - "A press or click on chrome hands the in-card editor its focus back (CardEditor::refocus), because egui surrenders focus on any click elsewhere"
key-files:
  created:
    - apps/canvas/src/space/chip.rs
  modified:
    - apps/canvas/src/space/mod.rs
    - apps/canvas/src/space/sources.rs
    - apps/canvas/src/research_host.rs
    - apps/canvas/src/main.rs
    - apps/canvas/src/shell.rs
key-decisions:
  - "The chip and the popover are foreground Areas with fade_in(false): no animation, no repaint of their own (the app's 500 ms repaint ends the 8 s Found label)"
  - "The chip width is rounded up to whole points, so its right edge sits exactly 16 in"
  - "Popover status sentences return String (not &'static str), because the provider-limit sentence names the provider"
  - "A click outside the popover closes it and still reaches the canvas; Show closes the popover as it flies"
  - "A press or click on the chip, or anywhere in the popover except the cap field, gives the card editor its keyboard back"
  - "The cap field sends SetCap only on drag stop or lost focus, with a value other than the cap shown, and never when Esc ended the edit"
  - "The checkbox and the cap field show a sent pause or cap until the worker's answer matches it"
  - "Cmd-K Keep source, Dismiss source and Open source link are listed whenever a matching source card is selected, research on or off; Pause or Resume research and Research settings… only while a worker runs"
  - "The S-kink on close cards' edges was left as is: it is the Phase 3 MIN_CONTROL_PX = 40 rule that every connection uses and a Phase 3 test pins (HUMAN-QUESTIONS #42(b))"
requirements-completed: [RSRCH-02, RSRCH-03, RSRCH-05, RSRCH-06]
duration: 18 min
completed: 2026-10-23
commits: 3
plan_head_before: 977d512410349742ffd86a8493593932cc700af1
actuals:
  tokens: 18700
  tasks: 3
  commits: 3
coverage:
  - id: D1
    description: "The chip shows each research status with its dot, label and colour, the Found label for 8 s over Idle, and the counter; hidden until the vault has a snapshot and the worker has reported"
    requirement: RSRCH-05
    verification:
      - kind: unit
        ref: "apps/canvas/src/space/chip.rs#tests::status_maps_to_dot_and_label"
        status: pass
      - kind: unit
        ref: "apps/canvas/src/space/chip.rs#tests::longest_label_fits_in_about_230_px"
        status: pass
      - kind: automated_ui
        ref: "apps/canvas/src/space/mod.rs#tests::chip_is_hidden_until_research_reports"
        status: pass
    human_judgment: false
  - id: D2
    description: "Pause from the chip reaches the worker, comes back as Paused with the bars, is saved in state.json and holds for a new worker; the canvas never sees the clicks and the editor keeps the keyboard"
    requirement: RSRCH-05
    verification:
      - kind: integration
        ref: "apps/canvas/src/space/mod.rs#tests::pause_from_the_chip_reaches_the_worker_and_back"
        status: pass
    human_judgment: false
  - id: D3
    description: "The popover: copy for each state, usage line, waiting suggestions with Show, the disclosure naming every provider (Tavily with its key), layout 280 wide 8 below the chip, wrapping at the inner width; the daily cap sent once on release or Enter and clamped; lowering the cap shows Out of searches"
    requirement: RSRCH-05
    verification:
      - kind: unit
        ref: "apps/canvas/src/space/chip.rs#tests::popover_copy_follows_the_state"
        status: pass
      - kind: automated_ui
        ref: "apps/canvas/src/space/mod.rs#tests::popover_rows_sit_below_the_chip_and_wrap_inside"
        status: pass
      - kind: automated_ui
        ref: "apps/canvas/src/space/mod.rs#tests::cap_field_sends_once_on_release"
        status: pass
      - kind: integration
        ref: "apps/canvas/src/space/mod.rs#tests::lowering_the_cap_shows_out_of_searches_in_the_chip"
        status: pass
      - kind: automated_ui
        ref: "apps/canvas/src/space/mod.rs#tests::show_flies_to_the_newest_suggestion"
        status: pass
    human_judgment: false
  - id: D4
    description: "Esc and the breadcrumb make room for the popover and chip; Cmd-K reaches every research action"
    requirement: RSRCH-05
    verification:
      - kind: automated_ui
        ref: "apps/canvas/src/space/mod.rs#tests::breadcrumb_never_overlaps_the_chip"
        status: pass
      - kind: automated_ui
        ref: "apps/canvas/src/space/mod.rs#tests::esc_closes_the_research_popover_first"
        status: pass
      - kind: unit
        ref: "apps/canvas/src/shell.rs#tests::research_palette_entries_follow_the_state"
        status: pass
    human_judgment: false
  - id: D5
    description: "Live providers end to end: a paragraph typed through the card editor brings real source cards (agent-run)"
    requirement: RSRCH-02
    verification:
      - kind: other
        ref: "cargo test -p tapestry-research --offline --test live -- --ignored"
        status: pass
      - kind: integration
        ref: "apps/canvas/src/research_host.rs#tests::live_providers_bring_source_cards (--ignored)"
        status: pass
    human_judgment: false
  - id: D6
    description: "Suggested vs kept vs own note side by side, and the chip, natively (backstop)"
    requirement: RSRCH-03
    verification:
      - kind: automated_ui
        ref: "target/research-cards.png, target/research-card-close.png (agent-viewed)"
        status: pass
      - kind: manual_procedural
        ref: ".context/HUMAN-QUESTIONS.md #42(f)"
        status: unknown
    human_judgment: true
    rationale: "The look and feel of the chip, popover and cards in the real window is a judgment for Kaelen; the agent viewed both screenshots and logged them."
  - id: D7
    description: "Phase gate: every research, vault, source-meta, embed and app suite, the canvas suite and the workspace build"
    requirement: RSRCH-06
    verification:
      - kind: other
        ref: "cargo test -p tapestry-research -p tapestry-vault -p tapestry-source-meta -p tapestry-embed -p tapestry-canvas-app --offline && cargo test -p tapestry-canvas --offline && cargo build --workspace --offline"
        status: pass
    human_judgment: false
---

# Phase 4 Plan 06: Research chip, popover, Cmd-K and the phase gate Summary

**Research now shows on the graph and can be controlled from it.**

- **The chip:** a SHEET pill at the top-right shows the worker's status (`Research idle`, `Searching…`, `Paused`, `Offline`, `{Provider} limit reached`, `Out of searches`, or `Found n sources` for 8 s), with today's count against the cap.
- **The popover:** clicking the chip opens it. It explains the state, pauses research, sets the daily cap (saved in `state.json`), jumps to waiting suggestions, and says exactly which services receive keywords.
- **Cmd-K:** reaches pause and resume, research settings, and Keep, Dismiss and Open link for the selected source card.
- **Live providers:** brought real cards through the card editor.
- **Phase gate:** every suite in the gate passes.

## Performance

- Start: 2026-10-23T03:17:36Z. End: 2026-10-23T03:36Z (about 18 min).
- Tasks: 3 of 3. Files: 1 created, 5 modified. Commits: 3 task commits.

## Accomplishments

### The chip (`space/chip.rs`)

- **Faces:** `chip_face` maps each status to a dot, a label and a label colour, per the UI-SPEC table. `Found n sources` / `Found 1 source` replaces `Research idle` only while the status is Idle and `now − found_at < 8.0`.
- **Geometry:**
  - 28 tall, padding 8, radius 14, 16 in from the canvas's top and right.
  - Dot radius 4, with 8 gaps to the 14 pt label and to the 12 pt FAINT counter.
  - Width rounded up to whole points.
  - The longest face, `Wikipedia limit reached 100/100`, is at most 235 px wide (tested).
- **Outline:** 1.0 RULE_LINE idle, 1.2 MUTED on hover, 1.6 INK while the popover is open. The tooltip is `Research settings`.
- **Layer:** the chip is drawn in its own foreground `Area` with `fade_in(false)`.

### Showing the chip and closing the popover (Space)

- **When the chip shows:** `set_research` takes `ResearchHost::ui()` each frame, before the graph is drawn. The chip shows only when the view has a snapshot and a status has arrived. It never shows while the vault loads, with no vault, with research off, or on hosted tools, because `Space::show` runs only on the graph.
- **Breadcrumb:** while the chip shows, the breadcrumb's slot is `title slot − chip width − 16`.
- **Ways the popover closes:**
  - a press outside both the chip and last frame's popover rect;
  - a second click on the chip;
  - Esc, which `cancel()` handles first, so the selection and edit mode stay.

### Clicks and the editor's focus

- A press on the chip or the popover lands on its foreground layer, so the canvas gesture machine never sees it.
- egui surrenders a text field's focus on any click elsewhere. So a press or a release on the chip, or anywhere in the popover except the cap field, calls `CardEditor::refocus()`, and the caret stays in the card.

### The popover

- **Frame:** an `Area` with `Frame::popup`, SHEET fill and a 16 margin, 280 wide in total. It sits 8 below the chip with its right edge aligned to the chip's. Rows are 8 apart, and text wraps inside the 248 px inner width.
- **Rows, in order:**
  1. The status sentence.
  2. The usage line.
  3. The `Pause research` checkbox.
  4. `Searches per day` with a 56-wide `DragValue` (`.range(1..=100)`).
  5. The waiting line with `Show`, only when a suggested card exists.
  6. A RULE_LINE hairline.
  7. The disclosure: OpenAlex, arXiv, Wikipedia and DuckDuckGo, plus Tavily whenever its key is set.
- **Sends:**
  - `Pause(bool)` once per change.
  - `SetCap(n)` once, on drag stop or lost focus (Enter), clamped to 1..=100. Nothing is sent when the value is unchanged or Esc ended the edit.
- **Shown values:** a sent pause or cap shows until the worker's answer matches it.

### Show

- `Show` flies (Phase 3 fly-to) to the suggested card with the latest `found` time and selects it. That is Graph drawing in the fixture.
- Show closes the popover.

### The App and Cmd-K

- **App (`main.rs`):**
  - It calls `set_research(research.ui())` before the destination branch.
  - After the branch, `take_research_intents()` is forwarded: Pause goes to `research.pause` and SetCap to `research.set_cap`. ShowLatest is handled inside Space.
- **Palette (`research_palette_entries`):**
  - While a worker runs: `Pause research` or `Resume research` (following the status) and `Research settings…`.
  - With a suggested source card selected: `Keep source` and `Dismiss source`.
  - With a source card that has an http(s) link selected: `Open source link`.
  - Every entry routes to the graph. Settings opens the popover, and the three source commands call `Space::source_action` on `selected_source()`.

### Live smoke test

- `research_host::tests::live_providers_bring_source_cards` (ignored, network) uses a temp copy of the research fixture, a real VaultHost and Space, `SystemClock`, `UreqHttp`, the keyless providers and a fresh cache.
- It opens `Topic/Graphs.md` in the card editor with Enter and types a Voronoi/Delaunay paragraph as text events. It then runs the app's loop of autosave, `edited`, poll, `queue_research` and pump until suggested cards prompted by Graphs appear in Topic.

## Screenshots (agent-viewed)

- **`target/research-cards.png`** (`TAPESTRY_GOTO=Topic`, a copy of the fixture, `TAPESTRY_RESEARCH=1`), at 1 px per local unit:
  - **Graphs** (the user's note): solid, showing its `^g1` line.
  - **Force-directed graph drawing** (kept): a solid outline, the footer `OpenAlex · Oct 22` and `Open link`, and a solid blue edge that leaves a filled dot on Graphs' `^g1` row.
  - **Graph drawing and Spring embedder** (suggested): dashed outlines, `Suggested` with `Keep` and `Dismiss`, and dashed blue edges fanning from Graphs' right side at its vertical centre.
  - **The chip:** at the top-right it reads `○ Research idle 0/30`, with a hollow ring and a RULE_LINE outline. It sits over the Topic frame's top border.
  - **Breadcrumb and explorer:** the breadcrumb `research-vault › Topic` is far left of the chip. The explorer shows the two suggested cards in FAINT.
  - **Differences from the UI-SPEC:** only the S-kink below. The chip covering the frame border is expected, because chrome sits over the canvas.
- **`target/research-card-close.png`** (`TAPESTRY_GOTO="Topic/Spring embedder.md"`):
  - The root is in focus (the breadcrumb is `research-vault`), and the whole Topic frame is smaller.
  - Spring embedder is selected: a heavier dashed INK outline and the resize grip.
  - At this size the footers show only their left text (`Suggested`, `OpenAlex · Oct 22`), because the buttons need a 9 px footer, as specified.
  - The chip again reads `Research idle 0/30`.
- **S-kink (#41(e)), checked:**
  - **Cause:** the solid kept edge leaves the `^g1` dot, runs right, and loops back into the kept card's left side. That card is only about 50 px away (about 30 px in the close-up), and Phase 3's `MIN_CONTROL_PX = 40` puts each control point at least 40 px out. So the curve overshoots.
  - **Not fixed:** the geometry is shared by every connection, and `edges.rs`'s Phase 3 test pins it (`edge_points((0,0),(30,50))` has control x −10). Changing it is not a small, clearly scoped fix.
  - **Logged:** the rule and an option for changing it are in HUMAN-QUESTIONS #42(b).

## Live Smoke Results

- **Core:** `cargo test -p tapestry-research --offline --test live -- --ignored` passed. OpenAlex, arXiv, Wikipedia and DuckDuckGo each returned 5 hits.
- **App:** `cargo test -p tapestry-canvas-app --offline research_host::tests::live_providers_bring_source_cards -- --ignored` passed in 19.3 s.
  - Three OpenAlex cards arrived, all suggested and prompted by `Topic/Graphs.md`:
    - "A Multilevel Algorithm for Force-Directed Graph Drawing"
    - "Force‐Directed Edge Bundling for Graph Visualization"
    - "Visualization of Clustered Directed Acyclic Graphs without Node Overlapping"
  - The first is at `Topic/A Multilevel Algorithm for Force-Directed Graph Drawing.md`.
  - Afterwards: status Idle, counter 1/30.
- **Finding:** the query was "graph nodes spring graphs force directed". The core derives it from the whole note's keywords, so a new topic typed into an established note still searched the old topic. This is logged as HUMAN-QUESTIONS #42(d). It is not a defect against this plan.

## Phase Gate

| Command | Result |
|---|---|
| `cargo test -p tapestry-research -p tapestry-vault -p tapestry-source-meta -p tapestry-embed -p tapestry-canvas-app --offline` | all ok, 0 failed. canvas-app 262 passed, 4 ignored (network or model); research worker 17, providers 17, place 8, derive 11, cache 4, pace 6, state 4, dismissed 4; vault store 42, frontmatter 37, links 18, blocks 18; source-meta 9; embed 3 |
| `cargo test -p tapestry-canvas --offline` | 21 passed, 0 failed |
| `cargo build --workspace --offline` | Finished. 2 warnings, both already present in `vault_host.rs` (`Rescan`, `request_rescan`) |
| `cargo test -p tapestry-canvas-app --offline space::chip` | 3 passed |
| `cargo test -p tapestry-canvas-app --offline space::tests::breadcrumb` | 3 passed (the two Phase 3 breadcrumb tests are still green) |
| `cargo test -p tapestry-canvas-app --offline shell::` | all ok, including `research_palette_entries_follow_the_state` |
| two screenshot commands | exit 0, each closed by itself; PNGs are 332,589 and 217,146 bytes; no panic |
| `git status --short -- apps/canvas/tests/fixtures/research-vault` | empty (the screenshots ran on copies) |

## Task Commits

1. **Task 1 (tracer): the chip shows the worker's status on the graph, and its Pause reaches the worker and comes back.** `84a7d1b` (feat)
2. **Task 2: the popover sets the daily cap and shows waiting suggestions, Esc and the breadcrumb make room, and Cmd-K reaches every research action.** `63c485d` (feat)
3. **Task 3: live providers bring real source cards (the ignored smoke test).** `15c0067` (test)

**Tracer gate (auto mode):** after Task 1, the tracer `<verify>` list was re-run and passed before Task 2 started. That covered the three behaviour tests and the whole canvas-app suite (255 passed).

## TDD Gate Compliance

Each task wrote its tests with the code and was committed once, following the plan's per-task pathspec commit instructions, as in 04-01 to 04-05. Before each commit, I ran its tests against temporary stubs, saw them go RED, then restored the code from a backup copy.

- **Task 1:** `set_research` was a no-op and `chip_face` always returned Research idle. `status_maps_to_dot_and_label`, `chip_is_hidden_until_research_reports` and `pause_from_the_chip_reaches_the_worker_and_back` all failed.
- **Task 2:** the stubs were:
  - no breadcrumb room for the chip;
  - no popover branch in `cancel`;
  - Show as a no-op;
  - SetCap never pushed;
  - the disclosure ignoring Tavily;
  - no running entries in the palette.

  With those, `popover_copy_follows_the_state`, `cap_field_sends_once_on_release`, `show_flies_to_the_newest_suggestion`, `breadcrumb_never_overlaps_the_chip`, `esc_closes_the_research_popover_first` and `research_palette_entries_follow_the_state` failed. `lowering_the_cap_shows_out_of_searches_in_the_chip` passed against the stubs, because the worker's resting status (04-02) and Task 1's chip already give it. It pins that behaviour at the app level.
- **Task 3:** the live test is ignored network coverage, so there is no RED step. It was run and passed.

## Decisions Made

See key-decisions in the frontmatter.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] The chip faded in**
- **Found during:** Task 1.
- **Issue:** egui `Area`s fade in by default. The first test frames saw the chip's fill at partial alpha, and the UI-SPEC says the chip never animates.
- **Fix:** `fade_in(false)` on the chip and popover Areas.
- **Commit:** `84a7d1b`

**2. [Rule 1 - Bug] Clicking the chip took the editor's keyboard**
- **Found during:** Task 1.
- **Issue:** egui surrenders a focused TextEdit's focus on a click elsewhere, and that happens on the release frame.
- **Fix:** Space hands the focus back with `CardEditor::refocus()` on a press or a release in the chip or popover, except in the cap field. The pause test asserts the editor still has focus.
- **Commit:** `84a7d1b`

**3. [Rule 3 - Signature] `status_sentence` returns `String`**
- The plan sketched `-> &'static str`, but the provider-limit sentence names the provider. `status_label` is a separate helper, so `chip_face` and the tests share one copy table.

**4. [Rule 3 - Scope] `sources::found_ms` made pub**
- Show and the waiting count need each card's found time, and `found_ms` is that parser. `sources.rs` is not in the plan's file list; the change is one word. It was committed with Task 1.

**5. Task split**
- `chip.rs` is one new file, so the full popover and the breadcrumb width went into Task 1's commit. Task 2 added the palette, the App dispatch and the seven Task 2 behaviour tests. Every test named in the plan exists and passes.

**6. Extra coverage**
- `longest_label_fits_in_about_230_px` covers the long-text chip.
- `popover_rows_sit_below_the_chip_and_wrap_inside` covers the popover's geometry, each row's copy, wrapping within 248 px, the hairline, Tavily in the disclosure, and no waiting row when no suggestion exists.
- The Esc test also covers Esc while editing, a click outside, and a second click on the chip.
- The cap test checks that the sent cap shows before the worker answers.

**Impact:** none on scope. Every truth and prohibition has a passing test, apart from the two backstops, which are logged.

## Coordination

- **Claims:** I ran `tools/claims/claim check`, then `tools/claims/claim add apps/canvas/src/space apps/canvas/src/research_host.rs apps/canvas/src/main.rs apps/canvas/src/shell.rs --lock whole -m "04-06 research chip, popover, palette, phase gate"`.
  - The only other claims were the ended, dormant core-1e claims on `main.rs`, `shell.rs` and `space/mod.rs`. None of those files held foreign uncommitted hunks, so `git add` and each commit used `# claims-ok`. `git show --stat HEAD` listed only my files every time.
  - I released my claims after Task 3, and they now check free.
- **Human questions:** I appended **#42** to `.context/HUMAN-QUESTIONS.md` (untracked, not committed). It covers:
  - (a) both screenshot paths and what they show;
  - (b) the S-kink;
  - (c) the live smoke results;
  - (d) queries follow the whole note;
  - (e) choices made unattended;
  - (f) the native checks to try.
- **Peer files left alone:** `.gsd/dispatch-isolation-sentinel.json`, `.planning/state.json`, `.planning/milestone.lock`, `world/vault/`.

## Known Stubs

None.

## Threat Flags

None new.
- **T-04-26:** `popover_copy_follows_the_state` checks every name `providers_from_env` can return against the disclosure, with and without Tavily.
- **T-04-27:** the cap is clamped by the `DragValue` range and in `show_popover`, and floored by the worker (`cap_field_sends_once_on_release`).
- **T-04-28:** the screenshots ran on copies, and the fixture's git status is empty.
- **T-04-29:** accepted, as planned. The live smoke ran with keyless providers only.

## Next Phase Readiness

- All six Phase 4 plans are complete. Phase verification is next (`/gsd-verify-work 4`).
- Open native backstops: #39(g), #40(b), #41(d) and #42(f).
- The S-kink rule (#42(b)) and the whole-note query finding (#42(d)) are open for Kaelen.

## Self-Check: PASSED

- `apps/canvas/src/space/chip.rs` exists. The 5 modified files exist.
- Commits `84a7d1b`, `63c485d` and `15c0067` are on `ws/core`. `git rev-list --count 977d512..HEAD` = 3 before this docs commit.
- Acceptance greps found:
  - `pub const FOUND_SECONDS: f64 = 8.0` in `chip.rs`;
  - `take_research_intents()` and `set_research(` in `main.rs`;
  - `Nothing is ever paid for.` and `.range(1..=100)` in `chip.rs`;
  - `pub fn research_palette_entries` in `shell.rs`.
- `target/research-cards.png` and `target/research-card-close.png` are non-empty.
