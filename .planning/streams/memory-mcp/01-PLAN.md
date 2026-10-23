---
plan: 01
stream: memory-mcp
title: Crate, stdio JSON-RPC server, tool schemas, config
depends_on: []
---

# 01: Crate, stdio JSON-RPC server, tool schemas, config

## Goal
A `tapestry-vault-mcp` binary that speaks the MCP subset (JSON-RPC 2.0 over
newline-delimited stdio: `initialize`, `notifications/initialized`,
`tools/list`, `tools/call`, `ping`) and lists all six tools with JSON
schemas. Tool calls dispatch to a `Tools` struct whose handlers return
"not implemented" errors until plans 02-03 fill them in. Covers the
`initialize` + `tools/list` half of Definition of done item 1.

## Files (all inside Owns)
- `apps/vault-mcp/Cargo.toml` — package `tapestry-vault-mcp`, bin
  `tapestry-vault-mcp`; deps `tapestry-vault = { path = "../../crates/vault" }`,
  `serde`, `serde_json` (versions as already in `Cargo.lock`). No other deps.
- `apps/vault-mcp/src/main.rs` — arg/env parsing, opens the vault, runs the
  server on real stdin/stdout.
- `apps/vault-mcp/src/lib.rs` — `pub mod rpc; pub mod tools; pub mod config;`
- `apps/vault-mcp/src/rpc.rs` — `Server<R: BufRead, W: Write>` loop:
  read a line, parse, dispatch, write one response line; notifications get
  no response; parse errors → `-32700`, unknown method → `-32601`, bad
  params → `-32602`. Tool failures are MCP tool results with
  `isError: true` (not JSON-RPC errors), text content JSON.
- `apps/vault-mcp/src/tools.rs` — `Tools { store: Store, root }`,
  `fn list() -> Value` (six tool descriptors with `inputSchema`),
  `fn call(&mut self, name, args) -> Result<Value, ToolError>`.
- `apps/vault-mcp/src/config.rs` — `vault_dir(args, env) -> PathBuf`:
  `--vault <dir>` > `TAPESTRY_MEMORY_VAULT` > `~/Tapestry Memory`; `~`
  expanded.
- `apps/vault-mcp/tests/rpc.rs`, `apps/vault-mcp/tests/support/mod.rs`
  (temp vault dir helper: unique dir under `std::env::temp_dir()`, removed
  on drop; no `tempfile` dep).

## Tasks
1. **Tests first** (`tests/rpc.rs`): a scripted session over
   `Cursor<Vec<u8>>` input / `Vec<u8>` output:
   - `initialize` returns `protocolVersion` (echo the client's when it is
     `2025-06-18`/`2025-03-26`/`2024-11-05`, else `2025-06-18`),
     `capabilities.tools`, `serverInfo.name == "tapestry-vault"`.
   - `notifications/initialized` produces no output line.
   - `tools/list` returns exactly `recall, remember, link, update, archive,
     summarize_folder`, each with an object `inputSchema` whose `required`
     matches the contract (`recall: [query]`, `remember: [folder, title,
     description, body]`, `link: [from, to, description]`,
     `update: [rel, body, base_hash]`, `archive: [rel, base_hash]`,
     `summarize_folder: [folder, summary]`).
   - malformed JSON → `-32700`; unknown method → `-32601`; `tools/call` with
     an unknown tool name → `isError: true`.
   - config: `--vault` beats env beats default.
2. Crate skeleton and `config.rs`.
3. `rpc.rs` framing and dispatch.
4. `tools.rs` schemas and stub `call`.
5. `main.rs`: open `Store`, `scan` + `seed_known`, run on stdio; log to
   stderr only.

`base_hash` travels as a decimal string in JSON (u64 does not fit a JSON
number safely); schemas say `"type": "string"`.

## Verify
```
cargo test -p tapestry-vault-mcp --offline
cargo build --workspace --offline
```
