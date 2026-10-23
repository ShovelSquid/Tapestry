---
plan: 01
stream: memory-mcp
status: complete
completed: 2026-10-22
---

# 01 summary: crate, stdio JSON-RPC server, tool schemas, config

## Commits
- `9d9927d` feat(memory-mcp-01): tapestry-vault-mcp crate: stdio JSON-RPC server, six tool schemas, vault dir config, rpc tests

## Built
- `apps/vault-mcp` (`tapestry-vault-mcp`, bin of the same name), deps
  `tapestry-vault`, `serde`, `serde_json` only; `Cargo.lock` gains one
  package entry.
- `rpc::Server`: newline-delimited JSON-RPC 2.0; `initialize` (echoes a
  known protocol version, else `2025-06-18`; `serverInfo.name =
  tapestry-vault`; short `instructions` telling agents to recall first),
  `ping`, `tools/list`, `tools/call`; notifications get no reply;
  `-32700` / `-32600` / `-32601` / `-32602`. Tool results carry the JSON
  both as text content and as `structuredContent`, with `isError`.
- `tools::Tools`: six descriptors with `inputSchema` (required lists as
  in the contract, `additionalProperties: false`); `call` validates the
  name and returns `not_implemented` until plans 02-03.
- `config::vault_dir`: `--vault <dir>` / `--vault=<dir>` >
  `TAPESTRY_MEMORY_VAULT` (non-empty) > `~/Tapestry Memory`, `~` expanded.
- `main.rs`: opens the `Store`, `seed_known` from a scan, serves stdio,
  logs to stderr.
- `tests/support`: `TempVault` (unique temp dir, removed on drop, fixed
  clock) and `session()` helper.

## Tests
`cargo test -p tapestry-vault-mcp --offline`: 4 passed
(`initialize_then_list_tools`, `unknown_protocol_gets_latest`, `errors`,
`vault_dir_precedence`). `cargo build --workspace --offline`: ok (two
pre-existing warnings in `tapestry-canvas-app`). Manual smoke: the built
binary answered `initialize` and `tools/list` against a scratch vault.

## Deviations
- One commit instead of one per task: the skeleton alone does not compile
  without `rpc`/`tools`, and every commit must build.
- Added `ping` and the `structuredContent` field (cheap, MCP-standard).

## Decisions
- Tool failures are MCP tool results with `isError: true` and a JSON
  `{error, message}` body, not JSON-RPC errors.
