---
plan: 02
stream: memory-mcp
status: complete
completed: 2026-10-22
---

# 02 summary: write tools

## Commits
- `3e25e9b` feat(memory-mcp-02): write tools remember, link, update, archive, summarize_folder with hash guards

## Built
- `src/note.rs`: title → safe file stem (`/ \ :` → `-`, no leading dots),
  `folder/stem[ n].md`, folder summary rel (`F/F.md`, root `Home.md`),
  new-note rendering (`description` JSON-quoted, `created`, `last-used`,
  `# title`, body).
- `tools.rs` handlers, each one `Store::apply`:
  - `remember` → `CreateNote`; existing name → ` 2`, ` 3`, ...; empty
    description refused. Returns `{rel, hash}`.
  - `link` → `validate_description` first, then one `AddLink` with
    `base_hash` of `from`, `link_path` from a fresh index, `target_line =
    to_line`. Default source line: last paragraph/list/quote/callout/table
    line in the body; none → `no_line` refusal.
  - `update` → `WriteBody`; returns new hash and `changed`.
  - `archive` → `Restore { expect: Some(base_hash), text: None }`;
    returns the trash path read back from the journal's `NoteDeleted`.
  - `summarize_folder` → `WriteBody` on an existing summary (keeps its
    frontmatter and `# heading`), else `CreateNote` with the first summary
    line as description.
  - Errors: `Conflict { rel, hash }` carries the current hash (as a string
    in JSON) so the caller can re-read and retry; other refusals are
    `{error: kind, message}` (`bad_path`, `not_found`, `exists`,
    `bad_description`, `no_line`, ...).
- `Tools::with_clock` for deterministic `created`/`last-used` in tests.

## Tests (`tests/write.rs`, 9; crate total 13, all pass)
- DoD 2: `remember_and_link_resolve_in_the_index` (index resolves the
  outlink with its description, backlink present, `to_line` adds a block
  anchor), `link_without_description_writes_nothing` (file bytes and
  journal length unchanged, no links indexed).
- DoD 4: `archive_then_restore_is_byte_identical` (CRLF and trailing
  spaces survive the trash and `Restore`).
- DoD 5: `update_with_stale_hash_conflicts_and_writes_nothing`.
- Also: `remember_writes_description_frontmatter`,
  `link_needs_a_line_to_attach_to`, `archive_with_stale_hash_keeps_the_note`,
  `summarize_existing_and_missing_folder`, `paths_outside_the_vault_are_refused`.
- `cargo build --workspace --offline`: ok.

## Deviations
- One code commit (tests and handlers together) rather than tests-first
  commits: a tests-only commit would not compile, and every commit must build.
- `update` does not bump `last-used` (`WriteBody` keeps frontmatter bytes
  as they are; a second `SetLayout`-style write was not worth it). Noted for
  plan 03 / later: `recall` could report `last-used` instead.

## Decisions
- D-7: `archive` reports the trash path from the journal; the test restores
  from that file's text.
- D-8: A note's hash in results is always FNV-1a 64 of its full bytes, the
  same value `base_hash` guards check.
