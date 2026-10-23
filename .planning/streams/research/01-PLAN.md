---
stream: research
plan: 01
title: Crate skeleton, query derivation, source placement
done_items: [1, 7]
depends_on: []
---

# 01 — Crate skeleton, `Deriver`, `plan_sources`

## Goal
Create `tapestry-research` with the two pure parts of the contract: query
derivation from typing (RSRCH-01, done item 1) and source-card placement and
dedupe (RSRCH-03/04, done item 7). No network code, no new external crates.

## Files (all inside Owns)
- `crates/research/Cargo.toml` — deps: `tapestry-embed`, `tapestry-source-meta`,
  `tapestry-vault` (path deps), `serde`, `serde_json` (versions as already in
  `Cargo.lock`).
- `crates/research/src/lib.rs` — module list and re-exports.
- `crates/research/src/hit.rs` — `Hit` (contract shape).
- `crates/research/src/query.rs` — `QueryConfig`, `Query`, `Deriver`, keyword
  extraction.
- `crates/research/src/place.rs` — `plan_sources`.
- `crates/research/tests/derive.rs`, `crates/research/tests/place.rs`.
- `Cargo.lock` (additive entry for the new crate only).

## Tasks
1. **Skeleton.** Cargo.toml, `lib.rs`, `Hit` struct. `cargo build -p
   tapestry-research --offline`. Commit.
2. **Tests for `Deriver` first** (`tests/derive.rs`, `HashEmbed { dims: 64 }`,
   times passed in as `now_ms`):
   - typing on topic A, then idle ≥ `idle_ms` → `tick` yields exactly one
     `Query` with `prompting_rel` set and non-empty `text`;
   - continued typing on topic A after that, idle again → no query;
   - switching the body to topic B (disjoint words), idle → exactly one query;
   - a tick before `idle_ms` elapses → none; edits keep pushing the deadline;
   - a body that `tapestry_source_meta::read` accepts (a source card) → never
     a query;
   - frontmatter is ignored (use `frontmatter::split`), empty or very short
     bodies (< 3 keywords) → none;
   - two notes tracked independently (topic memory is per `rel`).
3. **Implement `Deriver`.** Defaults from the contract: `idle_ms` 2500,
   `shift_threshold` 0.75, `max_terms` 6. Keywords: lowercase words of ≥ 3
   letters, a small built-in English stopword list, wikilink/markdown syntax
   stripped, ranked by count then first position, top `max_terms` joined by
   spaces. Topic vector = `embed(keywords)`; when `embed` returns `None`, the
   shift test uses keyword-set Jaccard < 0.5 instead. The topic remembered
   is the last *emitted* one. Commit.
4. **Tests for `plan_sources` first** (`tests/place.rs`; build a
   `VaultIndex` from an in-memory `Scan` or a temp dir via the vault's public
   scan API, whichever the API at `ab5d16a` exposes):
   - no command names `prompting_rel`;
   - a hit whose `source_key` matches an existing source card in the vault,
     or is in `dismissed`, is skipped; duplicate hits within one batch
     collapse to one;
   - placed rects don't intersect any existing note's `placed` rect in the
     folder, or each other;
   - at most 3 `CreateNote` per call (default cap const `CARDS_PER_TRIGGER`);
   - every body round-trips through `source_meta::read` with `query`,
     `found`, `prompted-by`, `suggested: true`;
   - file names are unique against the folder and against each other;
   - identical inputs → identical `Vec<VaultCmd>` (compare `Debug` strings
     if `VaultCmd` lacks `PartialEq`).
5. **Implement `plan_sources`.** Folder = prompting note's folder; anchor =
   prompting card's `placed` right edge + `GAP`; occupied = `placed` of every
   note in that folder plus rects chosen so far; size `(CARD_W, CARD_H)`;
   emit `VaultCmd::CreateNote { rel, body }` with `rect` written into the
   frontmatter by `source_meta::render`. Commit.

## Verify
`cargo test -p tapestry-research --offline && cargo build --workspace --offline`
