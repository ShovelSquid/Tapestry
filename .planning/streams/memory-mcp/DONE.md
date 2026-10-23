# Stream memory-mcp — done (2026-10-22)

Contract: `.planning/streams/memory-mcp.md`. Crate: `apps/vault-mcp`
(`tapestry-vault-mcp`). Final check at `cc8fb5b`:
`cargo test -p tapestry-vault-mcp --offline` (21 passed, 0 failed) and
`cargo build --workspace --offline` (ok).

| # | Definition of done | Test(s) |
|---|---|---|
| 1 | Scripted JSON-RPC session over in-memory stdio: `initialize`, `tools/list` (all six with JSON schemas), one call of each | `tests/session.rs::scripted_session_calls_every_tool`; schemas and errors in `tests/rpc.rs::initialize_then_list_tools`, `errors`, `unknown_protocol_gets_latest` |
| 2 | `remember` + `link` produce notes the vault index resolves; `link` with an empty description is refused with no write | `tests/write.rs::remember_and_link_resolve_in_the_index`, `link_without_description_writes_nothing` |
| 3 | `recall` returns summaries before bodies and respects `depth`; on a seed-vault copy it surfaces the isolation-guard gotcha for "dispatch isolation phase id" | `tests/recall.rs::depth_one_is_summaries_only`, `depth_two_surfaces_the_isolation_gotcha_without_bodies`, `depth_three_adds_the_best_bodies`, `depth_is_clamped` |
| 4 | `archive` then a `Restore` from the trash brings the note back byte-identical | `tests/write.rs::archive_then_restore_is_byte_identical` |
| 5 | `update` with a stale hash returns a conflict and writes nothing | `tests/write.rs::update_with_stale_hash_conflicts_and_writes_nothing` |

Also covered: config precedence (`vault_dir_precedence`), path safety
(`paths_outside_the_vault_are_refused`), archive hash guard, folder
summaries, recall scope / `open` / read-only.

## Slot-in
None in the app. Register with
`claude mcp add tapestry-vault -- <path>/tapestry-vault-mcp --vault "$HOME/Tapestry Memory"`
(HUMAN-QUESTIONS #1 in this worktree), then run the 999.1 success test for
about a week.

## Merge notes
- `Cargo.lock`: one new package entry (`tapestry-vault-mcp`), no new
  external dependencies.
- Uses only the frozen `tapestry-vault` API; no contract change requests.
