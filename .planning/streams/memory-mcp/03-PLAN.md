---
plan: 03
stream: memory-mcp
title: recall (summary-first), seed-vault smoke test, full scripted session
depends_on: [02]
---

# 03: recall, seed-vault smoke test, full session

## Goal
`recall` with progressive disclosure, a smoke test on a copy of the seed
vault, and the end-to-end JSON-RPC session that calls every tool once.
Covers Definition of done items 1 (complete) and 3.

## Files
- `apps/vault-mcp/src/recall.rs` (new)
- `apps/vault-mcp/src/tools.rs` (wire `recall`)
- `apps/vault-mcp/tests/recall.rs`, `apps/vault-mcp/tests/session.rs`
- `apps/vault-mcp/tests/fixtures/seed/**` — a frozen copy of
  `~/Tapestry Memory/` (minus `.obsidian/`), so tests never read or write
  the real vault and stay deterministic.

## recall semantics
Input `{query, folder?, depth = 1, open?: [rel]}`. Scoring: lowercase word
overlap of the query with title, `description:`, link labels and folder
name (no embeddings; out of scope). Output sections, always in this order:
1. `summaries`: `Home.md` (when no folder given) and the `F/F.md`
   description + body of every folder in scope (the given folder, or all
   top-level folders).
2. depth ≥ 2: `notes`: ranked `{rel, title, description, links: [{to,
   description}], score}` for notes with score > 0, top 10.
3. depth 3: `bodies`: full body text of the top 3 ranked notes, plus any
   `open` rels.
Depth 1 returns only `summaries`. Out-of-range depth is clamped to 1-3.
`open` with no depth set implies depth 3 for those rels only.

## Tasks
1. Copy the seed vault into `tests/fixtures/seed/` (excluding
   `.obsidian/`).
2. **Tests first** (`tests/recall.rs`, fixture copied to a temp dir):
   - depth 1 returns summaries and no `notes`/`bodies`; depth 2 adds notes
     without bodies; depth 3 adds bodies; summaries come first (DoD 3).
   - query "dispatch isolation phase id" ranks
     `Process/Executor dispatch and isolation.md` first at depth 2 (DoD 3).
   - `folder: "Process"` limits notes to that folder.
3. `recall.rs` and wiring.
4. `tests/session.rs`: one scripted stdio session on a temp copy of the
   fixture: `initialize`, `tools/list`, then one `tools/call` of each
   tool in order remember → link → recall → update → summarize_folder →
   archive, each result non-error and checked (DoD 1).

## Verify
```
cargo test -p tapestry-vault-mcp --offline
cargo build --workspace --offline
```
