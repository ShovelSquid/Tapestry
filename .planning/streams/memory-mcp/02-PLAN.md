---
plan: 02
stream: memory-mcp
title: Write tools (remember, link, update, archive, summarize_folder)
depends_on: [01]
---

# 02: Write tools

## Goal
The five write tools, each one `Store::apply` call (or two for `link`),
with hash guards so a race is a `Conflict` result, never a lost write.
Covers Definition of done items 2, 4 and 5.

## Files
- `apps/vault-mcp/src/tools.rs` (handlers)
- `apps/vault-mcp/src/note.rs` (new: frontmatter rendering for new notes,
  path helpers: `folder` + `title` → `rel`, folder summary rel
  `F/F.md`, root summary `Home.md`)
- `apps/vault-mcp/tests/write.rs`

## Tool semantics
- `remember {folder, title, description, body}` → `CreateNote` with
  frontmatter `description: "<one line>"`, `created: <ISO>`,
  `last-used: <ISO>`, then `# <title>` and the body. Rel is
  `<folder>/<title>.md` (title sanitized: no `/`, `\`, `:`, leading `.`;
  `Exists` → suffix ` 2`, ` 3`, ...). Empty description refused. Returns
  `{rel, hash}`.
- `link {from, to, line?, to_line?, description}` →
  `links::validate_description` first (empty → `isError`, nothing
  written). One `AddLink` with `link_path = index.link_path(to)`,
  `target_line = to_line` (the Store anchors the target line itself, so no
  separate `InsertAnchor` call), and `base_hash` of `from`. Default `line`
  is the last paragraph/list/quote line of `from`'s body (`AddLink` refuses
  headings and fences); when `from` has none, `isError` telling the caller
  to `update` it with a sentence first. Returns `{rel, hash, link}`.
  (Deviation from the contract's "InsertAnchor + AddLink" wording, same
  effect.)
- `update {rel, body, base_hash}` → `WriteBody`; `Conflict` →
  `isError` with `{"conflict": rel, "hash": <current>}`.
- `archive {rel, base_hash}` → `Restore { files: [{rel, expect:
  Some(base_hash), text: None}] }`; returns the trash path and the
  archived text's hash so the caller (or a test) can restore it.
- `summarize_folder {folder, summary}` → `WriteBody` of `F/F.md` when it
  exists (its frontmatter kept), else `CreateNote` with a
  `description:` taken from the summary's first line.
- After every write, rescan/rebuild the index (cheap at seed-vault size)
  so later calls in the same session resolve new notes.

## Tasks
1. **Tests first** (`tests/write.rs`, temp vault, fixed clock via
   `Store::with_clock`):
   - remember two notes, link A → B with "why"; `VaultIndex::build(scan)`
     resolves A's outlink to B with description "why" (DoD 2).
   - `link` with `description: "  "` → `isError`, A's bytes unchanged,
     journal has no new entry (DoD 2).
   - archive a note, then `VaultCmd::Restore { rel, expect: None,
     text: Some(original) }` (via the trash file's text) → file
     byte-identical to before (DoD 4).
   - `update` with a stale hash → conflict result, file unchanged (DoD 5);
     with the fresh hash → body replaced, frontmatter untouched.
   - `summarize_folder` on an existing and a missing folder summary.
2. `note.rs` helpers.
3. Handlers in `tools.rs`.

## Verify
```
cargo test -p tapestry-vault-mcp --offline
cargo build --workspace --offline
```
