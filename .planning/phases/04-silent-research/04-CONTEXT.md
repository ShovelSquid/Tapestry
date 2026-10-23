# Phase 4: Silent research - Context

**Gathered:** 2026-10-22
**Status:** Ready for planning
**Mode:** Auto-generated (discuss skipped via workflow.skip_discuss)

<domain>
## Phase Boundary

While the user writes, the app quietly finds sources on free providers and brings them in as suggested, linked source cards, without ever blocking the UI, spending money or flooding the canvas (RSRCH-01..06; see ROADMAP Phase 4 success criteria and planning notes).

</domain>

<decisions>
## Implementation Decisions

### Headless core already exists
- **D-01:** Reuse `crates/research` (`tapestry-research`, stream S1, merged in 19a4500) for query derivation, providers, pacing, cache, cap/pause state, dismissed list, `plan_sources` and the worker. This phase integrates it into `apps/canvas`; change the crate only for a concrete integration need. Read `.planning/streams/research/DONE.md`, `.planning/streams/research.md` and `.planning/streams/research/STATE.md` (D-R1..D-R10).

### Integration points
- **D-02:** Host wiring starts the research worker, feeds it note edits and vault snapshots, and passes `tavily(key)` only when `TAVILY_API_KEY` is set and `openalex(Some(key))` only when `OPENALEX_API_KEY` is set.
- **D-03:** Source cards are real `.md` notes with source-meta frontmatter (suggested flag and prompting-note provenance), placed via `plan_sources` and drawn linked to the prompting note. (Folder and key names follow the approved UI-SPEC.)
- **D-04:** Keep and dismiss implement contract change requests CR-1 (CardKept clears `suggested`) and CR-2 (CardDismissed trashes the note, appends to `.tapestry/research/dismissed.jsonl`, then a Snapshot).
- **D-05:** The `^id` goes on the prompting line only on keep, never mid-keystroke.
- **D-06:** A status chip shows searching / idle / offline / provider exhausted / out of searches, with a pause toggle and a daily cap (default about 30/day).
- **D-07:** `Embedder` gets `Clone` and a `raw()` 256-d accessor if not already present.
- **D-08:** A stalled provider causes no UI frame stall; verify at the app level, not only in the worker.

### Claude's Discretion
All other implementation choices are at Claude's discretion. Use the ROADMAP goal, success criteria and codebase conventions.

</decisions>

<code_context>
## Existing Code Insights

- `crates/research`: the finished headless core (see above).
- `apps/canvas`: Phase 3 canvas (space/cards, folder regions, links), `vault_host.rs` serialized vault commands, `shell.rs`.
- `crates/embed`: Model2Vec embedder.

</code_context>

<specifics>
## Specific Ideas

Live-provider smoke runs are done by the agent and logged to `.context/HUMAN-QUESTIONS.md`, not gated on a person.

</specifics>

<deferred>
## Deferred Ideas

None. Discuss was skipped.

</deferred>
