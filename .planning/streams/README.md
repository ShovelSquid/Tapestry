# Parallel core streams (draft, 2026-10-22)

Phases 4, 5, 6 and backlog items 999.1, 999.2 all sit behind Phase 3 in the
roadmap, but each has a headless core that needs nothing from the canvas.
These contracts let separate Claude instances build those cores now, in
their own worktrees, so they slot in after Phase 3 with one short
integration plan each.

**Status:** DRAFT for Kaelen's review. No worktrees exist yet.

## Streams

| Stream | Contract | Branch / worktree | Core (built now) | Slot-in (after Phase 3) |
|---|---|---|---|---|
| S0 shared | this file, "Shared contract" | `ws/core` (orchestrator, before any stream starts) | `crates/embed`, `crates/source-meta` | none |
| S1 research | [research.md](research.md) | `ws/research`, `~/Tapestrees/research` | `crates/research` | source cards, status chip, typing hook |
| S2 proposals | [proposals.md](proposals.md) | `ws/proposals`, `~/Tapestrees/proposals` | `crates/proposals` | proposals panel, keep/decline flow |
| S3 tree | [tree.md](tree.md) | `ws/tree`, `~/Tapestrees/tree` | `crates/tree` | graph view, scrubber, fly-to |
| S4 memory | [memory-mcp.md](memory-mcp.md) | `ws/memory-mcp`, `~/Tapestrees/memory-mcp` | `apps/vault-mcp` | none needed (usable on its own) |
| S5 orchestration | [orchestration.md](orchestration.md) | `ws/orchestration`, `~/Tapestrees/orchestration` | `crates/devstate` + `apps/devstate` | orchestration vault on the canvas |

Concurrency: at most 2-3 stream loops at a time next to the Phase 3 loop
(each worktree builds its own `target/`, and an executor costs about
250-340K tokens per plan). Suggested order: S0, then S1 + S4, then S2 + S3,
then S5.

## Rules every stream follows

1. **Base.** Branch from `ws/shared` (S0 built on top of `ws/core`), or from
   `ws/core` once S0 is merged there. Rebase onto `ws/core` only when the
   orchestrator says so on `Board.md` (never mid-plan).
   The loop each stream session runs is `.planning/streams/STREAM-LOOP.md`.
2. **Owned paths only.** A stream writes only the paths its contract lists
   under "Owns". Everything else is read-only, and in particular:
   `crates/vault/**`, `apps/canvas/**`, the root `Cargo.toml`,
   `.planning/ROADMAP.md`, `.planning/REQUIREMENTS.md`, and other streams'
   paths. New crates are picked up by the workspace glob
   (`members = ["crates/*", "apps/*"]`), so no root manifest edit is needed.
   `Cargo.lock` changes are expected and get resolved at merge.
3. **Frozen interfaces.** A stream may depend only on the "Uses" list in its
   contract: the `crates/vault` API as of `ab5d16a` (unchanged on `ws/shared`)
   and the S0 shared crates.
   If it needs something else from `crates/vault` or the app, it records a
   **contract change request** in its status note and builds against a
   local adapter trait meanwhile; the orchestrator decides.
4. **Headless and tested.** Cores have no egui, no `eframe`, and no network in
   tests: recorded fixtures under the crate's `tests/fixtures/`, a fake
   clock and fake embedder where needed. `cargo test -p <crate> --offline`
   and `cargo build --workspace --offline` pass on every commit.
5. **Planning.** Each stream keeps its plans and state under
   `.planning/streams/<stream>/` on its own branch (its own STATE.md, plans,
   summaries), never in `.planning/phases/` or the root STATE.md. Each
   stream's "Definition of done" is its milestone. The integration plan is
   written later, in the real phase directory, by the Phase N planner.
6. **Shared-tree hygiene** (as in core): claim files, commit with
   pathspecs, never push, never run `cargo fmt`/`rustfmt` on a crate.
7. **Status note.** Each stream keeps `~/Tree/Core Streams/<stream>.md`
   current: what it is doing now, last commit, decisions, contract change
   requests, blockers. Only that stream writes its note; only the
   orchestrator writes `Board.md` and the contracts.
8. **Parking.** Blockers go to `.context/PARKED.md` in the stream's
   worktree and to HUMAN-QUESTIONS, as in rule 6 of the loop prompt; the
   stream then continues with other unparked work in its own contract.

## Merge order (after Phase 3 is complete and verified)

1. S0 is already in `ws/core`.
2. S4 memory (no app code), then S1 research, then S2 proposals (uses S1's
   source format and citation fields), then S3 tree (reads S1 and S2
   ledgers for its filters), then S5 orchestration.
3. Each merge: rebase the stream onto `ws/core`, resolve `Cargo.lock`, run
   the full suite, merge with `--no-ff`, then the matching phase's
   integration plan does the UI slot-in.

## Shared contract (S0)

The orchestrator lands these on `ws/core` before any stream starts. They are
the only code shared between streams.

### `crates/embed` (`tapestry-embed`)

A tiny dependency-free crate, so the research and proposals cores can use
embeddings without depending on the app or loading a model in tests.

```rust
/// A text embedder. The app adapts its Model2Vec `Embedder`
/// (apps/canvas/src/embed.rs, potion-base-8M, 256 dims before projection)
/// to this trait at integration; tests use `HashEmbed`.
pub trait Embed: Send + Sync {
    /// `None` while the model is loading or unavailable; callers fall back
    /// to keywords only.
    fn embed(&self, text: &str) -> Option<Vec<f32>>;
    fn dims(&self) -> usize;
}

/// Cosine similarity; 0.0 when either vector is zero or the lengths differ.
pub fn cosine(a: &[f32], b: &[f32]) -> f32;

/// Deterministic test embedder: hashed bag of lowercase words, unit length.
/// Texts that share words score higher; same input, same vector, always.
pub struct HashEmbed { pub dims: usize }
impl Embed for HashEmbed { /* ... */ }
```

### `crates/source-meta` (`tapestry-source-meta`)

Parsing and rendering of the source-note format below, so S1 writes it and
S2/S3 read it from one implementation while they are built in parallel.
Depends only on `tapestry-vault` (for `frontmatter::split`).

```rust
pub struct SourceMeta {
    pub provider: String,          // `source`
    pub url: String,
    pub doi: Option<String>,
    pub openalex: Option<String>,
    pub arxiv: Option<String>,
    pub referenced_works: Vec<String>,
    pub query: String,
    pub found: String,             // ISO 8601 UTC
    pub prompted_by: String,       // vault-relative path
    pub suggested: bool,
}
/// `None` when the note has no `source` key (not a source card).
pub fn read(note_text: &str) -> Option<SourceMeta>;
/// Frontmatter block (with `x`/`y`/`w`/`h` when given) plus body, ready for
/// `VaultCmd::CreateNote`.
pub fn render(meta: &SourceMeta, title: &str, abstract_text: &str,
              rect: Option<tapestry_vault::layout::Rect>) -> String;
/// `doi:..` > `openalex:..` > `arxiv:..` > `url:..` (normalized: lowercase
/// scheme and host, no fragment, no trailing slash, tracking params dropped).
pub fn source_key(meta: &SourceMeta) -> String;
pub fn normalize_url(url: &str) -> String;
/// Title to `<slug>.md`, unique in `folder` given the taken names.
pub fn file_name(title: &str, folder: &str, taken: &dyn Fn(&str) -> bool) -> String;
```

Golden tests: render → read round-trips every field; keys and slugs are
stable for fixed inputs.

### Source-note format (written by S1, read by S2, S3, the app)

A source card is an ordinary note. Frontmatter keys (in addition to the
app's own `x`, `y`, `w`, `h`, `created`):

| Key | Type | Meaning |
|---|---|---|
| `source` | string | Provider: `openalex`, `arxiv`, `wikipedia`, `tavily`, `duckduckgo` |
| `url` | string | Canonical URL |
| `doi` | string, optional | Lowercased DOI without the `https://doi.org/` prefix |
| `openalex` | string, optional | OpenAlex work id, e.g. `W2741809807` |
| `arxiv` | string, optional | arXiv id without version, e.g. `2310.01234` |
| `referenced-works` | list of strings, optional | OpenAlex ids this work cites (from the same search response, no extra request) |
| `query` | string | The query that found it |
| `found` | string | ISO 8601 UTC time it was found |
| `prompted-by` | string | Vault-relative path of the note that prompted the search |
| `suggested` | bool | `true` until kept; keeping removes the key (journal `CardKept`) |

- **Body:** the title as `# Title` line, then the abstract or extract, then
  `Source: <url>`. No wikilinks are written into either note (D-07: the
  user writes every description); the source-to-prompting-note line is drawn
  from `prompted-by`.
- **Location:** the prompting note's folder; filename is a slug of the
  title (`<slug>.md`, `<slug> 2.md`, ...), created through
  `VaultCmd::CreateNote` (one write, one journal event).
- **Identity:** a source's canonical key is the first present of
  `doi:<doi>`, `openalex:<id>`, `arxiv:<id>`, `url:<normalized url>`.
- **Vault-local state** lives under `.tapestry/` (never scanned):
  `.tapestry/research/` (S1) and `.tapestry/proposals/` (S2). Caches that
  can be thrown away live outside the vault in
  `~/.cache/tapestry/research/`.

Decisions in this section that Kaelen may want to change are listed in
HUMAN-QUESTIONS under "Parallel streams".
