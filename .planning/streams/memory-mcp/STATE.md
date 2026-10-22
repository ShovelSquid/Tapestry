---
stream: memory-mcp
status: in-progress
plans_total: 3
plans_done: 1
updated: 2026-10-22
---

# Stream memory-mcp — state

Contract: `.planning/streams/memory-mcp.md`. Loop: `.planning/streams/STREAM-LOOP.md`.
Base: `ws/shared` (S0 crates `tapestry-embed`, `tapestry-source-meta`).

## Position
01 done (server, schemas, config; 4 tests). Next step: execute
02-PLAN.md (write tools).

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

## Contract change requests
None yet.

## Blockers / parked
None.
