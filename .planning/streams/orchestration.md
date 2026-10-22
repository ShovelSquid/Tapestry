# S5 Orchestration core (backlog 999.2) — contract (draft)

**Source:** `.planning/phases/999.2-agent-orchestration-on-the-tapestry-vault/999.2-CONTEXT.md`.
Kaelen asked for 999.2 to be planned properly once Phase 3 is done; this
stream builds only the **observe-and-record** core now (the dev-state
vault). Dispatching agents from it is decided in that later planning.

## Owns
- `crates/devstate/**` (new crate `tapestry-devstate`)
- `apps/devstate/**` (new binary `tapestry-devstate`)
- `.planning/streams/orchestration/**`
- `~/Tree/Core Streams/orchestration.md`
- The dev-state vault it writes (default `~/Tree/Dev State/`, see below)

## Uses (frozen)
- `tapestry-vault` at `ab5d16a`: `Store` (single writer), `VaultCmd`,
  `scan`, `VaultIndex`, `frontmatter`, `links::build_link`.
- Read-only inputs (never written by this stream):
  - Claims: `~/.local/state/tapestry/claims/<session-id>.json` (`session`,
    `name`, `cwd`, `task`, `claims[{rel, lock, note, at, root, repo}]`) and
    `inbox.jsonl` (every prompt, appended by the claims hook).
  - Liveness: `~/.claude/sessions/` (a session is live while listed).
  - GSD state per worktree: `.planning/STATE.md` frontmatter,
    `.planning/phases/*/*-SUMMARY.md` frontmatter, `.planning/streams/*/`,
    `.context/PARKED.md`, `.context/HUMAN-QUESTIONS.md`.
  - Git per worktree: `git worktree list --porcelain`, branch, HEAD,
    `git status --porcelain` (shelled out read-only).
  - Optional hook events (see "Hook seam").
- `serde`, `serde_json`, `yaml_serde` (already in the workspace).

## Exposes

```rust
/// Everything observed in one pass; pure data, built from the inputs above.
pub struct Observed { pub sessions: Vec<Session>, pub worktrees: Vec<Worktree>,
                      pub tasks: Vec<Task>, pub inbox: Vec<Question>,
                      pub parked: Vec<Parked>, pub t_ms: i64 }
pub fn observe(cfg: &Sources) -> std::io::Result<Observed>;

/// The notes the dev-state vault should contain for `obs`, as whole-note
/// texts keyed by vault-relative path. Pure and deterministic.
pub fn render(obs: &Observed) -> BTreeMap<String, String>;

/// Writes the difference through `Store`: creates, rewrites (WriteBody with
/// the current hash), and archives (Restore to trash) notes that no longer
/// correspond to anything. Never touches notes it did not create
/// (frontmatter `devstate: true`).
pub fn sync(store: &mut Store, index: &VaultIndex, want: &BTreeMap<String, String>)
    -> Result<SyncReport, WriteError>;
```

Binary: `tapestry-devstate sync [--vault <dir>]` (one pass) and
`tapestry-devstate watch [--vault <dir>] [--every 10s]` (poll loop; no
daemon, no network).

## Dev-state vault layout (machine-written notes)

| Note | Frontmatter | Body and links |
|---|---|---|
| `Agents/<name>.md` | `devstate: true`, `session`, `live`, `cwd`, `branch`, `task`, `updated` | Current task; claimed files as links; last prompt from `inbox.jsonl` (first 200 chars) |
| `Tasks/<id>.md` (one per GSD plan or stream plan) | `devstate: true`, `status`, `owner`, `phase`, `commits` | One-line summary from the SUMMARY frontmatter; links to `depends_on` tasks and the owner agent |
| `Files/<repo-rel path>.md` (only claimed or dirty files) | `devstate: true`, `lock`, `dirty` | Link to each agent claiming it, described by the claim note |
| `Inbox/HQ-<n>.md` | `devstate: true`, `answered` | The question text; link to the task it blocks |
| `Parked/<item>.md` | `devstate: true` | Blocker, date, HQ link |
| `Worktrees/<name>.md` | `devstate: true`, `branch`, `head`, `dirty` | Agents in it, its stream contract |
| `Board.md` | `devstate: true` | A generated overview: live agents, running tasks, parked, waiting on Kaelen |

- Link descriptions here are machine-written (claim notes, "depends on",
  "owned by"). D-07 ("the user writes every description") governs the
  user's research vault; this is a separate, machine-owned vault. Logged
  for Kaelen to confirm.

## Hook seam (optional input, built here, installed later by Kaelen)
A tiny script `apps/devstate/hooks/record.sh` that a Claude Code
`PostToolUse`/`SessionStart`/`Stop` hook can call to append one JSON line
to `~/.local/state/tapestry/devstate/events.jsonl` (`t`, `session`, `tool`,
`path`). `observe` reads it when present for "editing right now" detail
finer than claims. Installing the hook in settings is Kaelen's step.

## Definition of done
`cargo test -p tapestry-devstate --offline` with fixture directories (fake
claims dir, fake sessions dir, fixture `.planning` trees, a temp git repo):
1. `observe` on fixtures returns the expected sessions (live and dormant),
   claims, tasks with status and owner, inbox items, parked items.
2. `render` is deterministic and produces the table's notes with the
   expected links; a file claimed by two agents links to both.
3. `sync` into a temp vault creates everything on the first pass, changes
   nothing on a second identical pass, rewrites only changed notes after a
   claim changes, and archives an agent's note when its session file goes.
4. Notes without `devstate: true` are never modified.
5. The binary's `sync` against a fixture runs end to end and exits 0.

## Slot-in (999.2 planning, after Phase 3; not this stream)
- Open `~/Tree/Dev State/` in the Tapestry app as a vault (TAPESTRY_VAULT or
  the vault picker); the canvas shows it live through the watcher.
- Decide the dispatch layer (Agent SDK process vs Workflow vs the
  `run-gsd-loop.sh` driver) and whether it reads `Tasks/*.md` as its queue.

## Open decisions (defaults chosen)
- Vault location `~/Tree/Dev State/` (inside the Obsidian vault, so it is
  readable in Obsidian before Tapestry's canvas is ready).
- Poll every 10 s rather than a file watcher on the inputs.

## Out of scope
Dispatching or messaging agents, editing any input file, network.
