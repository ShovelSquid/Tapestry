---
stream: memory-mcp
status: done
plans_total: 3
plans_done: 3
updated: 2026-10-22
---

# Stream memory-mcp — state

Contract: `.planning/streams/memory-mcp.md`. Loop: `.planning/streams/STREAM-LOOP.md`.
Base: `ws/shared` (S0 crates `tapestry-embed`, `tapestry-source-meta`).

## Position
Done. Plans 01-03 complete; final check passed (21 tests, workspace
build). See DONE.md. Waiting for the orchestrator's merge (S4 merges first
after Phase 3) and for Kaelen to register the server (HUMAN-QUESTIONS #1).

## Decisions
- D-1: Hand-rolled JSON-RPC over newline-delimited stdio (no MCP crate in
  `Cargo.lock`), as the contract defaults.
- D-2: `base_hash` crosses JSON as a decimal string (u64 exceeds JSON's
  safe integer range).
- D-3: `link` is one `AddLink` (the Store anchors `to_line` itself); no
  separate `InsertAnchor` call.
- D-4: `recall` ranks by word overlap only (embeddings are out of scope);
  tests use a frozen copy of the seed vault in `tests/fixtures/seed/`.
- D-5: Temp-dir test helper written by hand; no `tempfile` dependency.
- D-6: Tool failures are tool results with `isError: true` and a JSON
  `{error, message}` body, not JSON-RPC errors.
- D-7: `archive` reports the trash path from the journal's `NoteDeleted`.
- D-8: Hashes in results are FNV-1a 64 of the full file, as decimal strings.
- D-9: `update` leaves `last-used` alone (WriteBody keeps frontmatter bytes).
- D-10: `recall` scores title 3 > description 2 > link label/folder 1 >
  body 0.25 per query word; summary notes are entry points, never ranked.
- D-11: depth-3 bodies carry the note hash for a following update/archive.

## Contract change requests
None yet.

## Blockers / parked
None.
