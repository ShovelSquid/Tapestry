---
plan: 03
stream: memory-mcp
status: complete
completed: 2026-10-22
---

# 03 summary: recall, seed-vault fixture, full session

## Commits
- `d23d80b` feat(memory-mcp-03): recall (summary-first, depth 1-3, open), seed-vault fixture, full scripted session test

## Built
- `src/recall.rs`: `recall(index, Query { query, folder, depth, open })`.
  - Always `summaries`: the scope's entry note (`Home.md` at the root,
    else `F/F.md`) and the summary note of each direct subfolder, each with
    rel, title, description, hash and body.
  - depth ≥ 2: `notes`, top 10 by score > 0, each with rel, title,
    description, outlinks `{to, description}` and score; summary notes are
    never ranked. Score per query word: title 3, description 2, link label
    or folder name 1, body 0.25 (tie-break only; bodies are not returned).
    Words are lowercased, stopwords dropped, a trailing plural `s` folded.
  - depth 3: `bodies` (full text + hash) for the top 3; `open` rels get
    their bodies at any depth; unknown `open` rels are listed in `missing`.
  - depth clamped to 1-3; read-only (a fresh scan per call, no writes).
- `tests/fixtures/seed/`: frozen copy of `~/Tapestry Memory/` on 2026-10-22
  (18 notes, `.obsidian/` excluded). `TempVault::fixture` copies it to a
  temp dir; tests never touch the real vault or the fixture.

## Tests (crate total 21, all pass)
- `tests/recall.rs` (7): DoD 3 via `depth_one_is_summaries_only`,
  `depth_two_surfaces_the_isolation_gotcha_without_bodies` (the gotcha note
  ranks first for "dispatch isolation phase id"; score 8.25 vs 3.0 next),
  `depth_three_adds_the_best_bodies`; plus `depth_is_clamped`,
  `folder_limits_the_scope`, `open_returns_named_bodies_at_any_depth`,
  `recall_never_writes`.
- `tests/session.rs` (1): DoD 1, `scripted_session_calls_every_tool`:
  initialize, initialized notification, tools/list (6), then remember →
  link → recall → update (with the hash from link's result) →
  summarize_folder → archive, each a non-error result whose text content
  equals `structuredContent`; the fixture is checked untouched afterwards.
- `cargo build --workspace --offline`: ok.

## Deviations
- "Summaries before bodies" is shown by what each depth returns, not by
  JSON key order: `serde_json` without `preserve_order` sorts keys, and
  enabling that feature would change key order workspace-wide.
- The fixture is the seed as it was today; if Kaelen edits the real vault,
  the test still runs against the frozen copy (by design).

## Decisions
- D-10: recall ranks by weighted word overlap (title > description > link
  labels/folder > body tie-break); no embeddings.
- D-11: depth 3 returns the full note text with its hash, so a following
  `update` or `archive` can pass `base_hash` without another read.
