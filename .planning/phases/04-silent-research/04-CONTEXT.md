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
Stream S1 (merged in 19a4500) built `crates/research` (`tapestry-research`): query derivation, the providers (OpenAlex, arXiv, Wikipedia, DuckDuckGo, Tavily), pacing, the 24 h cache, cap/pause state, dismissed list, `plan_sources` placement and the background worker. 56 tests pass. Read `.planning/streams/research/DONE.md`, `.planning/streams/research.md` (the contract) and `.planning/streams/research/STATE.md` (decisions D-R1..D-R10) before planning.

**What this phase plans is the integration into `apps/canvas`, not rebuilding the core.** Reuse the crate's API, and change it only for a concrete integration need.

### Integration points to plan
- Host wiring: start the worker, feed it note edits and vault snapshots, pass `tavily(key)` only when `TAVILY_API_KEY` is set and `openalex(Some(key))` when `OPENALEX_API_KEY` is set.
- Source cards as real `.md` notes (`source: auto`, `status: suggested`, `found_from`) in a sources subfolder per graph, placed via `plan_sources`, drawn linked to the prompting note.
- Keep/dismiss: open contract change requests CR-1 (CardKept clears `suggested`) and CR-2 (CardDismissed trashes the note and appends to `.tapestry/research/dismissed.jsonl`, then a Snapshot).
- `^id` goes on the prompting line only on keep or idle, never mid-keystroke.
- Status chip (searching / idle / offline / provider exhausted / out of searches), pause toggle and daily cap UI (~30/day default).
- `Embedder` needs `Clone` and a `raw()` 256-d accessor if not already done by S1.
- No UI frame stall from a stalled provider (the worker already guarantees non-blocking sends; verify at the app level).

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
