---
stream: memory-mcp
status: in-progress
plans_total: 3
plans_done: 0
updated: 2026-10-22
---

# Stream memory-mcp — state

Contract: `.planning/streams/memory-mcp.md`. Loop: `.planning/streams/STREAM-LOOP.md`.
Base: `ws/shared` (S0 crates `tapestry-embed`, `tapestry-source-meta`).

## Position
Plan set written (01 server + schemas, 02 write tools, 03 recall + seed
smoke + full session). Next step: execute 01-PLAN.md.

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

## Contract change requests
None yet.

## Blockers / parked
None.
