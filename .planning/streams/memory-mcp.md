# S4 Agent memory MCP (backlog 999.1) — contract (draft)

**Source:** `.planning/phases/999.1-agent-memory-on-the-tapestry-vault/999.1-CONTEXT.md`
(idea, conventions, seed vault, success test). This stream needs nothing
from Phase 3 and is usable as soon as it is built.

## Owns
- `apps/vault-mcp/**` (new binary crate `tapestry-vault-mcp`)
- `.planning/streams/memory-mcp/**`
- `~/Tree/Core Streams/memory-mcp.md`
- Read-only use of the seed vault `~/Tapestry Memory/` in a smoke test
  (copy it to a temp dir; never write the real one from tests).

## Uses (frozen)
- `tapestry-vault` at `ab5d16a`: `Store` (the single writer: `open`,
  `seed_known`, `apply`), `VaultCmd::{CreateNote, AddLink, InsertAnchor,
  WriteBody, Restore}`, `scan`, `VaultIndex`, `links::validate_description`,
  `frontmatter::split`.
- `serde`, `serde_json`. MCP over stdio is JSON-RPC 2.0 with
  `initialize`, `tools/list`, `tools/call`; implement that small subset by
  hand unless an MCP crate is already in `Cargo.lock` (fewer lock
  conflicts at merge).

## Exposes
A stdio MCP server, registered as **`tapestry-vault`**: not `tapestry`,
which is already the Electron app's server in `~/.claude.json`.

| Tool | Input | Effect |
|---|---|---|
| `recall` | `query`, optional `folder`, `depth` (1-3) | Summary-first: root/folder `Folder.md` summaries → titles + `description:` + link labels → full text only for the notes asked for |
| `remember` | `folder`, `title`, `description`, `body` | `CreateNote` with `description:` frontmatter and `created` |
| `link` | `from`, `to`, optional `line`, `description` (required) | `InsertAnchor` + `AddLink`; refuses an empty description |
| `update` | `rel`, `body`, `base_hash` | `WriteBody`; returns `Conflict` on a stale hash |
| `archive` | `rel`, `base_hash` | `Restore { files: [{ rel, expect: Some(base_hash), text: None }] }`: the Store moves it to `.tapestry/trash` (reversible) and journals `NoteDeleted` |
| `summarize_folder` | `folder`, `summary` | Writes the folder's `Folder/Folder.md` body |

- Config: vault from `--vault <dir>`, else `TAPESTRY_MEMORY_VAULT`, else
  `~/Tapestry Memory`.
- Every write goes through `Store`, so the app (when open on the same vault)
  sees it through its watcher; hash guards turn races into `Conflict`
  results instead of lost writes.

## Definition of done
`cargo test -p tapestry-vault-mcp --offline`:
1. A scripted JSON-RPC session over in-memory stdio: `initialize`,
   `tools/list` (all six tools with JSON schemas), one call of each.
2. `remember` + `link` produce notes the vault index resolves; `link`
   with an empty description is refused with no write.
3. `recall` returns summaries before bodies and respects `depth`; on a
   copy of the seed vault it surfaces the isolation-guard gotcha note for
   the query "dispatch isolation phase id".
4. `archive` then a `Restore` from the trash brings the note back
   byte-identical.
5. `update` with a stale hash returns a conflict and writes nothing.

## Slot-in
None in the app. Kaelen registers the server (`claude mcp add
tapestry-vault -- <path to binary> --vault "~/Tapestry Memory"`), then the
999.1 success test runs for about a week.

## Open decisions (defaults chosen)
- Hand-rolled JSON-RPC, no MCP SDK dependency.
- `archive` is `Restore` with `text: None`, which already trashes rather than deletes; no vault change is needed.

## Out of scope
Embedding search (later: reuse S0 `Embed`), UI, editing `.planning` or the
Claude memory directory.
