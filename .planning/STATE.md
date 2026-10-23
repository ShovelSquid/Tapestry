---
gsd_state_version: "1.0"
current_phase: 4
current_phase_name: Silent research
current_plan: 6
status: verifying
stopped_at: Completed 04-06-PLAN.md; Phase 4 plans are all complete and phase verification is next
last_updated: "2026-10-23T03:37:30.409Z"
last_activity: 2026-10-23
last_activity_desc: "04-06 complete (research chip with every status and the 8 s Found label, popover with pause, daily cap, waiting suggestions and Show, the disclosure, Cmd-K research and source commands, breadcrumb room and Esc order; fixture screenshots viewed, live providers brought real OpenAlex cards, phase gate green; HUMAN-QUESTIONS #42). Phase 4 plans are all complete (04-01 to 04-06); phase verification is next"
state_head: 15c0067afdccb70a022c0541317713b8668e8176
progress:
  total_phases: 6
  completed_phases: 0
  total_plans: 24
  completed_plans: 24
  percent: 0
---

# Project State

## Project Reference

See: .planning/PROJECT.md (updated 2026-10-21)

**Core value:** Write about a subject and watch a connected, spatial map of it build up: notes as cards on an infinite canvas, joined by links you describe, fed by sources the app finds on its own.
**Current focus:** Phase 4 — Silent research

## Current Position

Phase: 4 (Silent research) — VERIFYING
Current Plan: 6
Total Plans in Phase: 6
Status: Phase complete — ready for verification
Last activity: 2026-10-23 — 04-06 complete (research chip with every status and the 8 s Found label, popover with pause, daily cap, waiting suggestions and Show, the disclosure, Cmd-K research and source commands, breadcrumb room and Esc order; fixture screenshots viewed, live providers brought real OpenAlex cards, phase gate green; HUMAN-QUESTIONS #42). Phase 4 plans are all complete (04-01 to 04-06); phase verification is next

Progress: [░░░░░░░░░░] 0% of planned plans (18/18); Phase 3: 8/8

## Performance Metrics

**Velocity:**

- Total plans completed: 5
- Average duration: 18 min
- Total execution time: 1.5 hours

**By Phase:**

| Phase | Plans | Total | Avg/Plan |
|-------|-------|-------|----------|
| Phase 01 | 5 | 91 min | 18 |

**Recent Trend:**

- Last 5 plans: -
- Trend: -

*Updated after each plan completion*
**Per-Plan Metrics:**

| Plan | Duration | Tasks | Files |
|------|----------|-------|-------|
| Phase 01 P01 | 8 min | 2 tasks | 12 files |
| Phase 01 P02 | 20 min | 3 tasks | 8 files |
| Phase 01 P03 | 15 min | 3 tasks | 19 files |
| Phase 01 P04 | 13 min | 2 tasks | 6 files |
| Phase 01 P05 | 35 min | 2 tasks | 8 files |
| Phase 02 P01 | 34 | 2 tasks | 3 files |
| Phase 02 P02 | 12min | 3 tasks | 3 files |
| Phase 02 P03 | 9min | 3 tasks | 3 files |
| Phase 02 P04 | 8min | 2 tasks | 4 files |
| Phase 02 P05 | 5min | 2 tasks | 1 files |
| Phase 03 P01 | 6min | 2 tasks | 16 files |
| Phase 03 P02 | 12min | 3 tasks | 6 files |
| Phase 03 P03 | 7min | 3 tasks | 5 files |
| Phase 03 P04 | 35min | 3 tasks | 10 files |
| Phase 03 P05 | 18min | 3 tasks | 8 files |
| Phase 03 P06 | 15min | 3 tasks | 5 files |
| Phase 03 P07 | 20min | 3 tasks | 6 files |
| Phase 03 P08 | 20min | 3 tasks | 7 files |
| Phase 04 P02 | 6 min | 3 tasks | 11 files |
| Phase 04 P03 | 7min | 3 tasks | 6 files |
| Phase 04 P01 | 11 min | 3 tasks | 8 files |
| Phase 04 P04 | 14 min | 3 tasks | 10 files |
| Phase 04 P05 | 17 min | 3 tasks | 8 files |
| Phase 04-silent-research P06 | 18 min | 3 tasks | 6 files |

## Accumulated Context

### Decisions

Decisions are logged in PROJECT.md Key Decisions table (D-01..D-11 locked).
Recent decisions affecting current work:

- [Roadmap]: Six phases kept (Vault, Shell, Canvas, Research, Proposals, Tree); Phase 3 not split, spike-first ordering lives inside it
- [Roadmap]: VAULT-06 (single writer + watcher) assigned to Phase 1 and tested headless; VAULT-01 (open/remember vault) assigned to Phase 2 with the shell
- [Roadmap]: Journal and `created:` stamping start in Phase 1 so Phase 6 replay has data
- [Roadmap]: Autonomous run — no blocking-human gates; agent visual checks logged to .context/HUMAN-QUESTIONS.md
- [Phase 01]: 01-01: frontmatter splice refuses rather than guesses (KeyNotSpliceable/Conflict); every edit re-parsed by a verify guard before it can be written
- [Phase 01]: 01-01: Store refuses any write whose folder path passes through a symlink (checked before create_dir_all)
- [Phase 01]: 01-02: Link and block parsers use byte ranges over plain text; block segmentation reuses shared fence detection
- [Phase 01]: 01-03: Scans are read-only; placements are computed per folder; ambiguous links retain candidates with a deterministic pick
- [Phase 01]: 01-04: Store writes use fresh reads, atomic replacement, and hash-based classification; journal estimates are recorded before first legacy-note rewrites
- [Phase 01]: 01-05: Watcher events and stat-diff recovery both feed hash classification; native event delivery was unavailable in the sandbox runner and remains pending host validation
- [Phase 2]: 02-01: Keep vault selection independent from the simulation world path.
- [Phase 2]: 02-01: Serialize vault filesystem and index work on one background worker; UI consumes immutable snapshots.
- [Phase 2]: Explorer docked and floating modes share one ExplorerState; selection, width, and path survive close, float, and reopen.
- [Phase 2]: Explorer and palette both emit NavigationTarget keyed by normalized VaultIndex keys; stale targets leave the camera unchanged.
- [Phase 2]: Cmd-K is consumed in raw_input_hook before Terminal::take_input, so the shortcut never reaches the PTY.
- [Phase 2]: 02-03: shell::Destination is separate from Tab; switching views only changes App::destination, so App/Ide owners, buffers, and terminals persist
- [Phase 2]: 02-03: Shell chords (Cmd-K, Cmd-Shift-W) are filtered from raw input as Key and Text before marks and Terminal::take_input, then queued for App::ui
- [Phase 2]: 02-03: Esc precedence palette > focused owner/tool > hosted-view return > graph cancel; simulation keys only while Simulation is hosted and keyboard is free
- [Phase 2]: 02-03: Open palette withholds keyboard events from views drawn under it and restores them before drawing itself
- [Phase 2]: 02-04: TAPESTRY_SHOT fires once by wall-clock delay from App startup from any destination; TAPESTRY_VIEW unchanged
- [Phase 2]: 02-04: Simulation clock and catch-up run only while Simulation is the destination (clock_step returns None when hidden)
- [Phase 2]: 02-04: Shell presentation, files folder, and open editors persist in local shell.json; vault choice stays in vault.json; the synced legacy layout record is read once as fallback and never written
- [Phase 2]: 02-04: egui_dock removed; Tab variants and Debug names kept for marks pane keys; saved editors close from the File view header
- [Phase 2]: 02-05: Workspace draws every indexed note (dot) and non-root folder (ring) through GraphCamera::world_to_screen; the selected item is the only ink mark at canvas.center()
- [Phase 2]: 02-05: ResolvedNavigation.scale keeps the raw Folder.md world-scale; only GraphCamera::zoom sanitizes it (1.0 for bad values, else clamped to [0.05, 20])
- [Phase 2]: 02-05: folder_world_centers is one pass over notes; a folder centroid counts descendant notes, the root counts only root notes
- [Phase 3]: 03-01: Folder.md world-x/world-y are the folder origin in parent-local units; world-scale is scale relative to parent (default 1 top-level, 0.25 per level); one-way door, HUMAN-QUESTIONS #23
- [Phase 3]: 03-01: world-scale is written with up to 6 decimals (format_key_num); other layout keys keep 1
- [Phase 3]: 03-01: unpositioned top-level folders take a 16x16 lattice cell of 6000 units by salted FNV-1a path hash (centre cell reserved); subfolders take an 8x4 slot band starting 2000 below the parent origin; stored level scales clamp to [0.01, 4]
- [Phase 3]: 03-02: REACH_FILL 0.7 enters a child at MAX_ZOOM that cannot reach ENTER_FILL 0.85 (kept above EXIT_FILL 0.55); HUMAN-QUESTIONS #24
- [Phase 3]: 03-02: camera round trip is asserted at 1e-9 on the f64 screen_delta/from_delta path; f32 Pos2 loss is the final cast only (<= 5.1e-4 px)
- [Phase 3]: 03-03: writes go on an unbounded ticketed queue; the worker publishes a new-generation snapshot before each WriteReport; write-to-report latency 110-126 ms (100 ms poll)
- [Phase 3]: 03-03: undo/redo is whole-file VaultCmd::Restore from Outcome.files; all hashes checked first; removed notes go to .tapestry/trash/<ms>-<n>-<rel %2F-escaped>, never unlinked
- [Phase 3]: 03-04: card text is laid out at 2^(round(12·log2 s)/12) pt (6-208 pt, TEXT_CEIL_PT 208 not 128); body wrap width is wrap_local × q / 14 so breaks never change with zoom; bodies cut at 4000 chars
- [Phase 3]: 03-05: pan, card move and resize share one pure gesture machine (CanvasIntent::PanBy); presses count only where the canvas is the top egui layer
- [Phase 3]: 03-05: undo/redo replays Store-reported FileChange text as one hash-guarded Restore; a Conflict drops the entry and writes nothing; UNDO_CAP 100, cleared on vault switch
- [Phase 3]: 03-05: unpositioned cards keep their first computed rect for the session (placement memo); a dragged card selects on release and syncs the explorer row without navigating
- [Phase 3]: 03-06: one job builder for the painted body and the in-card TextEdit layouter; body_area on whole points so edit mode moves nothing; autosave 0.4 s idle via WriteBody with base hash
- [Phase 3]: 03-06: a dirty buffer facing an outside change keeps its text behind the two-click conflict strip; leaving edit mode then parks the buffer for the session (HUMAN-QUESTIONS #31)
- [Phase 3]: 03-06: [[ autocomplete ranks with shell::fuzzy_rank and inserts only VaultIndex::build_link output; DescriptionField in space/describe.rs is shared with 03-07
- [Phase 3]: 03-07: edge curves fill a shape slot reserved under the cards; dots and labels paint above; edges are named by (source rel, link span) across snapshots
- [Phase 3]: 03-07: a source line clipped below the body leaves at the body edge; a target row counts only when visible; an off-canvas card uses its true rect, a size-culled folder its nearest drawn ancestor frame
- [Phase 3]: 03-07: a port press starts the link drag at once; drops snap to the nearest anchorable block; AddLink carries index.link_path and the source hash
- [Phase 3]: 03-08: a header drag re-parents the camera focus out of the dragged folder and pauses update_focus until release
- [Phase 3]: 03-08: the breadcrumb follows the camera focus; fitted tall folders stay unfocused (HUMAN-QUESTIONS #34)
- [Phase 3]: 03-08: test-only items are #[cfg(test)]; no dead-code expectations remain in space/
- [Phase 04]: 04-02: provider text in source-card bodies neutralized with U+200B ([[ and line-final ^ids); ABSTRACT_CAP 2000; SOURCE_H 240
- [Phase 04]: 04-02: worker parks providers at most MAX_PARK_S 24h; cap floor 1; resting_status after start, pause and cap change
- [Phase 4]: 04-03: Keep flips suggested true to false in the value bytes only (A3); CardKept/CardDismissed gained base_hash and anchor (A4)
- [Phase 4]: 04-03: prompted-by is written JSON-quoted as {prompting_rel}#^{id}; both notes verified before either write, prompting note rolled back if the card write fails
- [Phase 4]: 04-03: a source card is a note with a non-empty scalar source key; Dismiss refuses anything else (NotFound) and only moves into .tapestry/trash/
- [Phase 4]: 04-01: research is on by default; off with TAPESTRY_RESEARCH=0 and for TAPESTRY_SHOT runs unless TAPESTRY_RESEARCH=1
- [Phase 4]: 04-01: research batches return through the Space outbox as WriteKind::Research (no undo entry, notice only on non-Exists failure, never retried)
- [Phase 4]: 04-01: one space.pump per frame, on every destination, after the research step
- [Phase 4]: 04-04: source cards read once per snapshot pointer (SourceCache); suggested cards dashed on the full stroke ladder with a Suggested/Keep/Dismiss footer (FOOTER_LOCAL 33, buttons from 9 pt); painter and editor share body_area_with
- [Phase 4]: 04-04: provenance edges reuse the Phase 3 End rules and edge slot but never enter self.edges (not pickable); dashed while suggested, solid from the visible ^id row with the dot once kept
- [Phase 4]: 04-05: Keep anchors on the remembered caret line of the prompting note's last save (hash unchanged, prose line), else the paragraph or list item with most query keywords; none shared means no ^id
- [Phase 4]: 04-05: Keep defers its ^id while any editor (open, parked or saving) holds the prompting note; the anchor goes as WriteKind::Anchor once the keep has settled and merges into the keep's undo entry when on top
- [Phase 4]: 04-05: dismissed.jsonl is edited on the vault thread after each command and before publish (Dismiss and redo append, undo Restore removes)
- [Phase 4]: 04-05: Esc closes an open edge or card context menu first and keeps the selection; a right-click on a source card selects it
- [Phase 4]: 04-06: research chip and popover are foreground Areas with no fade; a sent pause or cap shows until the worker confirms it; chrome clicks hand the card editor its focus back
- [Phase 4]: 04-06: the S-kink on close kept edges is the Phase 3 MIN_CONTROL_PX rule shared by all connections; left for Kaelen (HUMAN-QUESTIONS #42(b))

### Pending Todos

- When Phase 3 is complete (verified or verification_deferred_human): promote backlog 999.2 (agent orchestration on the Tapestry vault) with /gsd-review-backlog, then discuss and plan it before continuing with Phase 4 (Kaelen, 2026-10-22). See .planning/phases/999.2-agent-orchestration-on-the-tapestry-vault/999.2-CONTEXT.md.

### Blockers/Concerns

- [Phase 3]: Camera/coordinate spike done (03-02 numeric, 03-04 text/IME/galley line y)
- [Phase 2]: SHELL-06 gap closed by 02-05 (workspace draws through GraphCamera::world_to_screen; six camera_* tests); awaiting phase re-verification
- [Phase 4]: Re-verify free-provider limits at phase start (OpenAlex keyless ~100 searches/day, DDG challenge behavior)
- Shared worktree: commit only own paths; `cargo build`/`cargo test` for `tapestry-canvas` and `tapestry-canvas-app` must pass after every plan

## Deferred Items

Items acknowledged and deferred at milestone close, most recent first:

| Category | Item | Status | Deferred At | Milestone |
|----------|------|--------|-------------|-----------|
| *(none)* | | | | |

## Deferred Verification

| Phase | State | Resume |
|-------|-------|--------|
| 2 | verification_deferred_human | /gsd-verify-work 2 (human checks: .context/HUMAN-QUESTIONS.md #13-#21) |

## Session Continuity

Last session: 2026-10-23T03:37:30.385Z
Stopped at: Completed 04-06-PLAN.md; Phase 4 plans are all complete and phase verification is next
Resume file: None
