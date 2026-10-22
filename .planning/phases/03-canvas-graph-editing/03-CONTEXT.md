# Phase 3: Canvas & graph editing - Context

**Gathered:** 2026-10-22
**Status:** Ready for planning
**Mode:** Auto-generated (discuss skipped via workflow.skip_discuss)

<domain>
## Phase Boundary

Users can build a graph on the infinite canvas: create, move, resize and edit note cards, draw described connections from a line to any note in any folder, and zoom into nested folders that fill the screen as full canvases.

Requirements: CANV-01..CANV-09. Success criteria and planning notes: ROADMAP.md Phase 3.

</domain>

<decisions>
## Implementation Decisions

### Claude's Discretion
All implementation choices are at Claude's discretion — discuss phase was skipped per user setting. Use ROADMAP phase goal, success criteria, planning notes, and codebase conventions to guide decisions.

### Carried-forward decisions (already locked elsewhere)
- PROJECT.md Key Decisions D-01..D-11 stay locked.
- Folder world position uses `world-x`, `world-y`, `world-scale` in `Folder/Folder.md` (HUMAN-QUESTIONS #2); cards use `x/y/w/h`.
- Moving notes between folders is deferred past this milestone (HUMAN-QUESTIONS #9); cards move freely within their own graph.
- Vault reads/writes go through the egui-free `crates/vault` Store (single writer, hash classification); the app consumes immutable snapshots from the vault_host worker (Phase 2 decisions in STATE.md).
- Phase 2's `GraphCamera` / `workspace()` in `apps/canvas/src/shell.rs` is a read-only stub; Phase 3 replaces it with the spike-designed camera and must keep explorer/palette selection (SHELL-06, `NavigationTarget`) driving the new camera.
- Unattended run: no blocking-human checkpoints; native visual checks go to `.context/HUMAN-QUESTIONS.md`.

</decisions>

<code_context>
## Existing Code Insights

Codebase context will be gathered during plan-phase research. Start points: `apps/canvas/src/shell.rs`, `apps/canvas/src/main.rs`, `apps/canvas/src/vault_host.rs`, `crates/vault/`, `crates/canvas/`.

</code_context>

<specifics>
## Specific Ideas

No specific requirements beyond ROADMAP Phase 3 — discuss phase skipped. Product vision: `.context/canvas-research-brief.md`.

</specifics>

<deferred>
## Deferred Ideas

None — discuss phase skipped.

</deferred>
