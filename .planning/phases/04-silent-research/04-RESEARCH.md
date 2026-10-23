# Phase 4: Silent research - Research

**Researched:** 2026-10-22
**Domain:** Integrating a finished headless research core (`crates/research`) into the egui canvas app: worker lifecycle, write routing, source-card rendering, keep and dismiss (CR-1 and CR-2 in `crates/vault`), status chip
**Confidence:** HIGH for the code seams (every one was read this session). MEDIUM for the design of the new pieces (they are recommendations, not yet compiled).

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions

#### Headless core already exists
Stream S1 (merged in 19a4500) built `crates/research` (`tapestry-research`): query derivation, the providers (OpenAlex, arXiv, Wikipedia, DuckDuckGo, Tavily), pacing, the 24 h cache, cap/pause state, dismissed list, `plan_sources` placement and the background worker. 56 tests pass. Read `.planning/streams/research/DONE.md`, `.planning/streams/research.md` (the contract) and `.planning/streams/research/STATE.md` (decisions D-R1..D-R10) before planning.

**What this phase plans is the integration into `apps/canvas`, not rebuilding the core.** Reuse the crate's API, and change it only for a concrete integration need.

#### Integration points to plan
- Host wiring: start the worker, feed it note edits and vault snapshots, pass `tavily(key)` only when `TAVILY_API_KEY` is set and `openalex(Some(key))` when `OPENALEX_API_KEY` is set.
- Source cards as real `.md` notes (`source: auto`, `status: suggested`, `found_from`) in a sources subfolder per graph, placed via `plan_sources`, drawn linked to the prompting note.
- Keep/dismiss: open contract change requests CR-1 (CardKept clears `suggested`) and CR-2 (CardDismissed trashes the note and appends to `.tapestry/research/dismissed.jsonl`, then a Snapshot).
- `^id` goes on the prompting line only on keep or idle, never mid-keystroke.
- Status chip (searching / idle / offline / provider exhausted / out of searches), pause toggle and daily cap UI (~30/day default).
- `Embedder` needs `Clone` and a `raw()` 256-d accessor if not already done by S1.
- No UI frame stall from a stalled provider (the worker already guarantees non-blocking sends; verify at the app level).

### Claude's Discretion
All other implementation choices are at Claude's discretion. Use the ROADMAP goal, success criteria and codebase conventions.

### Deferred Ideas (OUT OF SCOPE)
None. Discuss was skipped.

### Superseded by the approved UI-SPEC (`04-UI-SPEC.md`, status: approved)
- **Placement:** source cards go in the **prompting note's own folder**, not a `Sources/` subfolder. The UI-SPEC says: "The ROADMAP's 'sources subfolder' note is superseded for this phase" (HUMAN-QUESTIONS #29(b), #35(f)). The built core already does this.
- **Frontmatter keys:** the real keys are the `tapestry-source-meta` ones (`source`, `url`, `doi`, `openalex`, `arxiv`, `referenced-works`, `query`, `found`, `prompted-by`, `suggested`), not the ROADMAP's sketch (`source: auto`, `status: suggested`, `found_from`). [VERIFIED: crates/source-meta/src/lib.rs:82-96, quoted below]
- **`^id` timing:** "The `^id` is written only on Keep, never on idle." The CONTEXT's "keep or idle" is narrowed to Keep only.
- **Card size:** source cards are 230 × 240. This needs `SOURCE_H = 240` in `plan_sources` (a small `crates/research` change, with tests).
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|------------------|
| RSRCH-01 | While the user writes, the app derives search queries from the text (keywords + Model2Vec embeddings, no LLM) and searches only when the topic shifts after an idle pause | Already in the core (`Deriver`, tests in `tests/derive.rs`). Integration: an `Embed` impl on the app's `Embedder` (`raw()` 256-d, `Clone`), and `Edited` fed from the in-card editor's save results (§ Pattern 3) |
| RSRCH-02 | Pluggable provider trait with OpenAlex, arXiv, Wikipedia and DuckDuckGo built in, plus Tavily when `TAVILY_API_KEY` is set; never costs money; respects rate limits and User-Agent | Already in the core (17 provider tests and a live smoke). Integration: an env-driven provider list (§ Pattern 1). Provider facts were verified live on 2026-10-22 (STACK.md), so no re-check is needed |
| RSRCH-03 | Results arrive as source note cards (title, URL, abstract, provenance) placed near the prompting note, drawn linked to it, marked suggested until kept | `plan_sources` already emits `CreateNote`s. New: route `ResearchOut::Write` through the Space outbox (§ Pattern 2), `SOURCE_H = 240`, a source-card style, provenance edges, footer, and Keep (CR-1) (§ Patterns 5-7) |
| RSRCH-04 | Never edits the note being typed in, never researches its own source cards, never re-adds a dismissed or already-present source | Core guarantees for `plan_sources` and `Deriver`. New: CR-2 (Dismiss trashes, the host appends to `dismissed.jsonl` before the snapshot publishes), a host-side duplicate filter for racing batches, and deferring the Keep `^id` write while the prompting note is open (§ Patterns 6, 8 and Pitfalls 2, 3) |
| RSRCH-05 | Status (searching / idle / offline / provider exhausted / out of searches), pause, daily cap; cap and counters persist | `ResearchStatus` and `Counters`, and state persisted in `.tapestry/research/state.json`, are done in the core. New: chip, popover, Cmd-K commands, and a small worker fix so `OutOfSearches` shows at once when the cap is lowered (§ Pattern 9, Pitfall 5) |
| RSRCH-06 | Network on background threads with a disk cache; UI never blocks | The core worker is done (`never_blocks_the_caller`). New: an app-level stalled-`Http` test that drives frames through `ResearchHost` + `Space` (§ Validation) |
</phase_requirements>

## Project Constraints (from CLAUDE.md)

- Read `.planning/STATE.md`, the phase plan and context before GSD work. Read `AGENTS.md` and the matching `.claude/skills/*/SKILL.md` (only `orchestrate` and `tree-rules` exist; neither applies to this phase).
- **No blocking-human or human-verification checkpoints.** Record anything for Kaelen in `.context/HUMAN-QUESTIONS.md` (the next number after #35) and continue. This overrides the package-legitimacy "checkpoint:human-verify" default. It does not matter here anyway, because no new external packages are installed.
- If an operation is blocked, record the blocker and do independent work. Do not touch protected files or route around approvals.
- Follow plan dependencies and claims. A shared `Cargo.lock`, or `apps/canvas/src/space/mod.rs` touched by every UI plan, means **sequential plans**. `config.json` has `"parallelization": false`.
- Run `git status --short` before editing and preserve other sessions' changes. Use `tools/claims/claim`; never release another session's claim. Session core-b5 currently claims `.planning/phases/04-silent-research`, `.planning/STATE.md` and `.planning/ROADMAP.md`.
- Follow each plan's explicit staging and commit instructions, commit only your own paths (check with `git show --stat HEAD`), and **never push**.
- From auto-memory: **never `cargo fmt` a crate** (format only the lines you touch), and fix your own stray changes yourself.

## Summary

The research core is finished and tested. `cargo test -p tapestry-research --offline` passed again this session: derive 10, providers 17, worker 11, state 4, and the rest [VERIFIED: local run 2026-10-22]. `apps/canvas` does not depend on `tapestry-research`, `tapestry-embed` or `tapestry-source-meta` yet [VERIFIED: apps/canvas/Cargo.toml]. The phase is therefore glue code plus four small changes in the crates:

1. **`crates/vault`: CR-1 and CR-2.** Today `CardKept` and `CardDismissed` only write a journal line and return an empty `Outcome` [VERIFIED: crates/vault/src/store.rs:956-966].
2. **`crates/research`:** `SOURCE_H = 240`, ledger append and remove helpers, and status-on-cap-change.
3. **`crates/source-meta`:** a `prompted-by` `#^id` helper, plus escaping `[[` in provider text.
4. **`apps/canvas/src/embed.rs`:** `Clone`, `raw()` and an `Embed` impl.

Three integration facts shape the plan, and none of them is in the contract:

- **`Space::pump` drops any report whose ticket it did not send** [VERIFIED: apps/canvas/src/space/mod.rs:927-933]. Research batches must therefore go through the Space outbox as a new `WriteKind`, not straight to `VaultHost::write`.
- **`pump` only runs while the graph destination shows** [VERIFIED: apps/canvas/src/main.rs:1636-1695, `self.space.pump(&self.vault_host)` at 1689 inside the non-hosted `else`]. Research is meant to keep running while a tool is full-window, so the research drain and the pump must move out of that branch.
- **Undo is whole-file restore** [VERIFIED: apps/canvas/src/space/undo.rs:1-6]. Keep and Dismiss get undo for free, but only if their Store commands return `Outcome::files`. That is why CR-1 and CR-2 must return `FileChange`s.

**Primary recommendation:** build one new app module, `apps/canvas/src/research_host.rs` (`ResearchHost`). It owns the worker per vault root, feeds snapshots by generation and edits from saves, drains `rx` with `try_recv` every frame, and holds the chip state. All writes go through `Space` as `WriteKind::Research`. Extend `VaultCmd::CardKept` so a single Store command flips `suggested`, reuses or inserts the prompting line's `^id`, and records `prompted-by: "{rel}#^{id}"`, returning both files for undo. Plan five sequential plans: crates → host and wiring → card look and edges → keep, dismiss and undo → chip, popover and smoke.

## Architectural Responsibility Map

| Capability | Primary Tier | Secondary Tier | Rationale |
|------------|-------------|----------------|-----------|
| Query derivation, provider calls, pacing, cache, cap and pause state | Research worker thread (`crates/research`) | — | Already built; owns all network I/O and `.tapestry/research/state.json` |
| Embedding text for topic shift | `apps/canvas::embed::Embedder` (model thread), called on the research thread | `tapestry-embed::Embed` trait | The model is loaded off the UI thread; `encode_single` runs on the research thread |
| Worker lifecycle, feeding `Snapshot` and `Edited`, draining `ResearchOut` | `apps/canvas` UI thread (`ResearchHost`) | — | Only non-blocking `send` and `try_recv` |
| Applying research `CreateNote` batches | Vault worker thread (`VaultHost` → `Store`) | Space outbox (ticket tracking, error notice) | One serialized writer; reports must come back to whoever sent them |
| Dismissed ledger append and remove | Vault worker thread (after the batch applies, before the snapshot publishes) | `tapestry_research::dismissed` (file format) | Ordering: research reloads the ledger on the next `Snapshot`, so the append must land first |
| Keep (`suggested` flip, `^id`, `prompted-by`) | `Store` (`crates/vault`) | Space (deferral while editing, undo entry) | Every note byte goes through the Store |
| Source-card look, footer, provenance edges | Space painter (UI thread) | `tapestry_source_meta::read` cache per snapshot | Pure drawing from the snapshot |
| Status chip, popover, Cmd-K commands | Space (screen-space widgets) and the shell palette | `ResearchHost` state | Same tier as the breadcrumb |

## Standard Stack

### Core (all in-workspace; no new crates.io dependencies)
| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| `tapestry-research` (path `crates/research`) | 0.1.0 | Worker, `Deriver`, providers, `plan_sources`, state, cache, dismissed | The finished S1 core; the contract says reuse it [VERIFIED: crates/research/src/lib.rs:19-33] |
| `tapestry-embed` (path `crates/embed`) | 0.1.0 | `Embed` trait (`embed(&str) -> Option<Vec<f32>>`, `dims()`), `cosine`, `HashEmbed` for tests | Seam between the app's model and the core [VERIFIED: crates/embed/src/lib.rs:10-16] |
| `tapestry-source-meta` (path `crates/source-meta`) | 0.1.0 | `read`, `render`, `source_key`, `file_name` | The one source-card format [VERIFIED: crates/source-meta/src/lib.rs] |
| `tapestry-vault` | 0.1.0 | `Store`, `VaultCmd`, `frontmatter`, `blocks` | Existing |
| `eframe`/`egui`/`epaint` | 0.36.2 | `Shape::dashed_line`, `epaint::tessellator::path::rounded_rectangle`, `CubicBezierShape::flatten`, `Context::open_url(OpenUrl::new_tab)` | All present in the registry sources [VERIFIED: ~/.cargo/registry epaint-0.36.2 src/shapes/shape.rs:170, src/tessellator.rs:537-543, src/shapes/bezier_shape.rs:299; egui-0.36.2 src/context.rs:1677, src/data/output.rs:281] |
| `model2vec-rs` | 0.3.0 | `StaticModel::encode_single(&str) -> Vec<f32>` | Already the app's embedder [VERIFIED: model2vec-rs-0.3.0/src/model.rs:422] |

### Supporting
| Library | Version | Purpose | When to Use |
|---------|---------|---------|-------------|
| `ureq` (via `tapestry_research::UreqHttp`) | 3.4.2 in the manifests | Real HTTP with a 15 s global timeout and the project User-Agent | Only through the core's `UreqHttp`; never call `ureq` from the app for research [VERIFIED: crates/research/src/http.rs:87-103] |

### Alternatives Considered
| Instead of | Could Use | Tradeoff |
|------------|-----------|----------|
| Research writes through the Space outbox | Calling `VaultHost::write` from `ResearchHost` directly | `Space::pump` drains **all** reports and silently drops unknown tickets, so a direct write's failure would never be seen. Rejected |
| One extended `CardKept` command (flip + anchor + `prompted-by`) | `InsertAnchor` batch, then a second command after its `Outcome.id` arrives | Two round trips, and an undo entry spread over two writes. Rejected |
| Flipping `suggested: true` → `false` | Deleting the `suggested:` line (CR-1's literal wording) | A value-bytes edit fits the existing `find_value` + `verify` splice discipline. Line deletion needs new verify logic. `source_meta::read` treats both as kept. **Recommend the flip** and log the deviation in HUMAN-QUESTIONS |

**Installation:** add path dependencies to `apps/canvas/Cargo.toml`. Nothing is downloaded.
```toml
tapestry-research = { version = "0.1.0", path = "../../crates/research" }
tapestry-embed = { version = "0.1.0", path = "../../crates/embed" }
tapestry-source-meta = { version = "0.1.0", path = "../../crates/source-meta" }
```
This rewrites `Cargo.lock` (shared file: claim it, and keep the plan sequential).

## Package Legitimacy Audit

No external packages are installed in this phase. The only new dependencies are three workspace path crates. Their own crates.io dependencies (`atom_syndication` 0.12.10, `scraper` 0.29.0, `sha2` 0.10, `libc` 0.2.190, `ureq` 3.4.2) were vetted in stream S1 and are already in `Cargo.lock` [VERIFIED: crates/research/Cargo.toml].

| Package | Registry | Age | Downloads | Source Repo | Verdict | Disposition |
|---------|----------|-----|-----------|-------------|---------|-------------|
| (none new) | — | — | — | — | — | — |

**Packages removed due to [SLOP] verdict:** none
**Packages flagged as suspicious [SUS]:** none

## Architecture Patterns

### System Architecture Diagram

```
 user types in card ──► CardEditor (0.4 s autosave) ──► Space outbox: WriteKind::SaveBody
                                                              │
                                                    VaultHost::write ──► vault thread: Store.apply
                                                              │                    │
                                       WriteReport(after text) ◄───────────────────┘ publish snapshot (gen N)
                                                              │
     Space.settle_save ── take_saved() ──► ResearchHost.edited(rel, text, now_ms)
                                                              │  (Sender::send, unbounded, never blocks)
 App::ui every frame:  ResearchHost.sync(view) ── gen changed? ──► ResearchIn::Snapshot(Arc<VaultIndex>)
                       root changed? ──► Shutdown old worker, start new(root)
                                                              ▼
                                   research thread: Deriver(idle 2.5 s + topic shift)
                                       │ cap/pause check (state.json)
                                       ▼
                       OpenAlex + arXiv + Wikipedia (+Tavily if keyed) ──► DuckDuckGo only if none hit
                       (cache 24 h → Pacer spacing → UreqHttp 15 s timeout)
                                       ▼
                       plan_sources(index, prompting_rel, hits, dismissed) ──► ResearchOut::Write{cmds}
                       ResearchOut::Status / Counters ──► wake() = ctx.request_repaint()
                                       ▼
 App::ui: ResearchHost.poll() (try_recv loop) ──► chip state / Found n (8 s)
                                       │ Write ──► duplicate filter vs current snapshot + in-flight
                                       ▼
                       Space outbox: WriteKind::Research ──► VaultHost ──► Store CreateNote × ≤3
                                       │                                  └─ new snapshot ─► research (Snapshot)
                                       ▼ failure ──► 6 s error notice, once per batch
 Space paint: source_meta cache per snapshot ──► dashed suggested card + footer + dashed provenance edge
 Keep  ──► VaultCmd::CardKept{anchor?} ──► Store: suggested=false, ^id on prompting line, prompted-by=rel#^id ──► undo entry
 Dismiss ─► VaultCmd::CardDismissed ──► Store: trash note ──► vault thread: dismissed.jsonl += key ──► snapshot ──► research reloads ledger
```

### Recommended Project Structure (new and changed files)
```
crates/vault/src/store.rs          # CR-1/CR-2: CardKept / CardDismissed write and return FileChanges
crates/vault/src/frontmatter.rs    # splice_source_keep(text, prompted_by) : value-bytes edit of `suggested` (+ `prompted-by`)
crates/research/src/place.rs       # SOURCE_H = 240
crates/research/src/dismissed.rs   # + append(root, key), remove(root, key)
crates/research/src/worker.rs      # status after SetDailyCap / Pause(false) / start honours out_of_searches
crates/source-meta/src/lib.rs      # + prompted_target(&str) -> (&str, Option<&str>); escape "[[" in render
apps/canvas/Cargo.toml             # 3 path deps
apps/canvas/src/embed.rs           # #[derive(Clone)], raw(), impl tapestry_embed::Embed
apps/canvas/src/research_host.rs   # NEW: ResearchHost (lifecycle, feed, drain, chip state, providers from env)
apps/canvas/src/vault_host.rs      # ledger effects after applied batches (dismiss append / restore remove)
apps/canvas/src/main.rs            # own ResearchHost; poll + pump every frame (not only on Graph)
apps/canvas/src/space/sources.rs   # NEW: per-snapshot SourceMeta cache, provenance geometry, footer layout
apps/canvas/src/space/{mod,cards,edges,pick,interact,undo,notice}.rs  # style, hits, menu, ops, notices
apps/canvas/src/shell.rs           # palette entries (Pause/Resume, Research settings…, Keep/Dismiss/Open source link); FAINT explorer rows
```

### Pattern 1: `ResearchHost`, one worker per vault root
**What:** an app-side owner that is testable without `eframe::App`.
**When to use:** always; `App` only calls `sync`, `edited`, `poll`, `pause` and `set_cap`.

```rust
// Shape only; the API calls are verbatim from crates/research/src/worker.rs:24-29, 41-49, 86-94
pub struct ResearchHost {
    root: Option<PathBuf>,
    research: Option<tapestry_research::Research>,   // { tx: Sender<ResearchIn>, rx: Receiver<ResearchOut> }
    sent_generation: u64,
    clock: Arc<dyn tapestry_research::Clock>,         // SystemClock in the app, FakeClock in tests
    pub status: Option<ResearchStatus>,               // None until the first Status: chip hidden
    pub counters: (u32, u32),                         // (today, cap); default (0, 30) until Counters arrives
    pub found: Option<(usize, f64)>,                  // "Found {n} sources" + time, shown 8 s over Idle
    // + factory: Box<dyn Fn(&Path) -> Research> so tests inject a mock Http and providers
}
// start, per root:
tapestry_research::start(
    ResearchConfig { query: QueryConfig::default(), default_cap: state::DEFAULT_CAP, clock: clock.clone() },
    Arc::new(embedder.clone()) as Arc<dyn Embed>,
    Arc::new(UreqHttp::new()),
    providers_from_env(),               // see below
    root.clone(),
    cache_dir(),                        // $XDG_CACHE_HOME or ~/.cache, + "tapestry/research"
    Box::new(move || ctx.request_repaint()),
)
```
Provider list (the order matters only for naming `ProviderExhausted`; the worker partitions out `"duckduckgo"` as the last resort, per worker.rs:81, 214-215):
```rust
let mut p: Vec<Box<dyn Provider>> = vec![
    Box::new(openalex(std::env::var("OPENALEX_API_KEY").ok().filter(|k| !k.is_empty()))),
    Box::new(arxiv()), Box::new(wikipedia()),
];
if let Ok(k) = std::env::var("TAVILY_API_KEY") && !k.is_empty() { p.push(Box::new(tavily(k))); }
p.push(Box::new(duckduckgo()));
```
- `sync(view)`: when `snapshot.root != self.root`, send `Shutdown` to the old worker, drop it and start a new one. When `snapshot.index.generation != sent_generation`, send `Snapshot(Arc::clone(&snapshot.index))` (an `Arc` clone only, cheap). `VaultIndex.generation` strictly increases [VERIFIED: apps/canvas/src/vault_host.rs:494-496, 640-650].
- `poll()`: `while let Ok(out) = rx.try_recv()`. Apply `Status` and `Counters` to the chip state, and return `Write` batches to the caller.
- **Run gating** [ASSUMED, log for Kaelen]: no worker when `TAPESTRY_RESEARCH=0`, and none for `TAPESTRY_SHOT` runs unless `TAPESTRY_RESEARCH=1`. Screenshot and fixture runs must not hit the network or add cards to fixtures.
- Start the embedder (`embedder.start(ctx)`) when research starts. Today it starts only when simulation notes are read [VERIFIED: apps/canvas/src/main.rs:672-675].

### Pattern 2: research batches go through the Space outbox
```rust
// interact.rs: WriteKind gains a variant (today: Edit(Op), Undo(Op), Redo(Op), SaveBody{rel}) [VERIFIED: interact.rs:57-63]
WriteKind::Research { prompting_rel: String }
// Space:
pub fn queue_research(&mut self, prompting_rel: String, cmds: Vec<VaultCmd>) { /* filter dupes, push Sent */ }
// settle(): Research { .. } + None    => count CreateNote outcomes → host.found = n (via a returned value)
//           Research { .. } + Some(Exists) => silent (a name was taken meanwhile)
//           Research { .. } + Some(_)  => Notice::error(COPY_RESEARCH_FAILED) once, no undo entry
```
- Research-created cards are **not** undo entries (UI-SPEC "Undo / redo").
- `App::ui` must call `research.poll()` and `space.pump(&vault_host)` every frame, outside the `if self.destination.is_hosted()` branch. Today `pump` runs only in the graph branch [VERIFIED: main.rs:1689].

### Pattern 3: feed `Edited` from save results, not keystrokes
- `CardEditor::due_save` fires after `AUTOSAVE_SECONDS = 0.4` idle [VERIFIED: space/edit.rs:26, 154-160]. On a successful `SaveBody`, `settle_save` has the full file text in `FileChange.after` [VERIFIED: space/mod.rs:818-861].
- Add `Space.saved: Vec<(String, String)>` filled in `settle_save` on success, and `pub fn take_saved()`. `App` forwards each as `ResearchIn::Edited { rel, body: after, now_ms: clock.now_ms() }`.
- `now_ms` **must** come from the same `Clock` the worker uses. `Deriver::tick` compares it with `clock.now_ms()` [VERIFIED: worker.rs:192-194].
- The `Deriver` strips frontmatter itself and ignores source cards (`source_meta::read(body).is_some()`) [VERIFIED: query.rs:81-91, 160-171].
- Also record the editor's cursor line at save time per rel (session memory, for the Keep line choice).

### Pattern 4: `Embed` for the app's `Embedder`
```rust
#[derive(Clone)]                       // Embedder { status: Arc<Mutex<Status>> } [VERIFIED: embed.rs:34-36]
pub struct Embedder { status: Arc<Mutex<Status>> }
impl Embedder {
    /// The model's own 256 numbers (not the swarm projection), once ready.
    pub fn raw(&self, text: &str) -> Option<Vec<f32>> {
        let model = match &*self.status.lock().unwrap() { Status::Ready(m) => m.clone(), _ => return None };
        Some(model.encode_single(text))   // lock released before encoding
    }
}
impl tapestry_embed::Embed for Embedder {
    fn embed(&self, text: &str) -> Option<Vec<f32>> { self.raw(text) }
    fn dims(&self) -> usize { 256 }
}
```
- The existing `vector()` is the lossy projection to the swarm's `N`. Module doc: "The model's 256 numbers are turned into the swarm's [`N`] by a fixed random projection" [VERIFIED: embed.rs:12-13, 102-108].
- `Embed: Send + Sync` [VERIFIED: crates/embed/src/lib.rs:10]. Whether `StaticModel` is `Send + Sync` is [ASSUMED]; the compiler will confirm.
- While the model loads, `raw` returns `None` and the core falls back to keyword Jaccard < 0.5 (D-R1) [VERIFIED: query.rs:46-48, 137-144].

### Pattern 5: per-snapshot source cache (never parse YAML per frame)
- In `Space::sync`, when the `Arc<VaultIndex>` pointer changes, rebuild `sources: BTreeMap<String, SourceMeta>`. To keep this cheap, prefilter notes with `text.contains("source:")` before `tapestry_source_meta::read(&note.text)`.
- From that cache:
  - card style (suggested or kept),
  - provenance edges (`prompted_by` → resolve `rel`, plus the optional `#^id` through `NoteMeta.blocks` → `BlockInfo { id, line }` [VERIFIED: crates/vault/src/index.rs:44-48]),
  - the waiting-suggestions count, the "Show" target (largest `found`), the palette entries and FAINT explorer rows.
- Add `tapestry_source_meta::prompted_target(prompted_by) -> (&str, Option<&str>)`, which splits on `#^`. Phase 5 reads the same field.

### Pattern 6: CR-1, an extended `CardKept` (one Store command)
Today it only journals [VERIFIED: crates/vault/src/store.rs:54-59, 956-966]:
```rust
CardKept {
    rel: String,
},
CardDismissed {
    rel: String,
},
```
Recommended shape (only `tests/store.rs:946-965` and `tests/watch.rs:29` construct these today):
```rust
CardKept { rel: String, base_hash: Option<u64>, anchor: Option<KeptAnchor> }
pub struct KeptAnchor { pub prompting_rel: String, pub line: usize, pub base_hash: Option<u64> }
```
Store behavior:
1. Read the card and check `base_hash` (→ `Conflict`).
2. If `anchor` is set, run `blocks::insert_anchor` on the prompting text. It reuses an existing id, in which case `edit: None` [VERIFIED: blocks.rs:526-552, store.rs:758-786].
3. Splice the card's frontmatter: `suggested` → `false`, and when anchored, `prompted-by` → `"{prompting_rel}#^{id}"`, JSON-quoted as `source_meta::render` writes it.
4. Compute both new texts **before** writing either. Write the prompting note, then the card. Journal `CardKept { path }`.
5. Return `Outcome { files: [prompting? , card], id }`.

Undo then follows the UI-SPEC by itself: whole-file restore puts `suggested: true` back, and it removes the `^id` **only if this keep created it**, because a reused id never wrote the prompting file.

- New splice function in `frontmatter.rs` (not `APP_KEYS`; the module doc says the app edits only its own keys, so document `suggested` and `prompted-by` as the second app-owned set, written only by `CardKept`). Reuse `find_value` + `verify`, adding `Want::Bool(false)`. Refuse `KeyNotSpliceable` forms exactly as `splice_layout` does [VERIFIED: frontmatter.rs:279-345, 347-384].
- On a non-source note (no `suggested: true`), `CardKept` stays journal-only with no file write, so `tests/watch.rs` keeps passing.
- **Which line:** choose it at send time from the current prompting text:
  1. the session-remembered cursor line, if the prompting note's hash is unchanged since it was remembered and the line's block is a paragraph or list item;
  2. otherwise the paragraph or list block with the most `meta.query` keywords (ties → first);
  3. otherwise no anchor.

  Skip headings, fences, comments and rules, which `insert_anchor` refuses [VERIFIED: blocks.rs:544-549]. `line` is a 0-based line of the whole file, refused inside the frontmatter [VERIFIED: blocks.rs:531-538].
- **Deferral:** if the prompting note is `self.editor` or has a parked editor, send `CardKept { anchor: None }` now. Queue `pending_anchor(card, prompting)`, and when no editor holds the prompting note, send a second `CardKept { anchor: Some }` (idempotent: `suggested` is already false). If the keep entry is still on top of the undo stack, merge the second write's files into it (add `UndoStack::merge_top(rel_match, files)`); otherwise push it as its own `keep source` entry.

### Pattern 7: provenance edges, separate from Phase 3 edges
- `EdgeGeom`s are indexed into `VaultIndex::links` and drive picking [VERIFIED: pick.rs Hit::Edge { link: usize }; edges.rs:159]. Provenance edges come from frontmatter, not links. Build them as a separate `Vec<ProvenanceGeom>`, drawn in the same pass as edges (frames → edges → cards → ports), **never** added to `self.edges` (UI-SPEC: "`pick` ignores them").
- Reuse `edges::edge_points` and the facing-side rule; `MIN_CONTROL_PX = 40.0`, `IDLE_PX = 1.3` [VERIFIED: edges.rs:32, 43, 72].
- For the dash: `CubicBezierShape::from_points_stroke(...).flatten(None)` → `Shape::dashed_line(&pts, Stroke::new(1.3, LINK), 6.0, 4.0)`.
- For the dashed card outline: `epaint::tessellator::path::rounded_rectangle(&mut pts, rect.shrink(w / 2.0), radius.into())`. The path is open, so **push `pts[0]` again to close it**, then `dashed_line` [VERIFIED: tessellator.rs:543-580, which pushes quadrants without a closing point].

### Pattern 8: CR-2, Dismiss trashes, and the vault thread keeps the ledger
- Store `CardDismissed { rel, base_hash: Option<u64> }`:
  - check the hash,
  - call `move_to_trash` (existing [VERIFIED: store.rs:481-511], writes to `.tapestry/trash/<now>-<n>-<escaped rel>`),
  - journal `CardDismissed { path }` and `NoteDeleted { path, trashed_as }` (no journal schema change),
  - return `FileChange { rel, before: Some(text), after: None }`.

  Undo is then the existing `Restore` to `Some(text)`, journaled as `NoteRestored`.
- Ledger edits happen on the **vault thread** in `apply_queued_writes`, after each successful command and before `build_snapshot`/`publish` [VERIFIED: vault_host.rs:424-481]. Use a pure, unit-testable function `ledger_edits(cmd, &outcome) -> Vec<Ledger>`:
  - `CardDismissed` → `Append(source_key(read(before)))`
  - `Restore` file `None → Some(text)` where `read(text)` is a source card → `Remove(key)` (undo of dismiss)
  - `Restore` file `Some(text) → None` where `read(text)` is a source card → `Append(key)` (redo of dismiss)
- Add `tapestry_research::dismissed::{append, remove}`. The format is one `{"key": "..."}` per line, and `load` skips unreadable lines [VERIFIED: crates/research/src/dismissed.rs:1-20]. `remove` rewrites with temp + rename, like `State::save` [VERIFIED: state.rs:50-58].
- The worker reloads the ledger on every `Snapshot` [VERIFIED: worker.rs:173-179]. Because the append happens before the publish, the next snapshot always carries it.

### Pattern 9: the chip is drawn by Space, its state lives in `ResearchHost`
- Each frame `App` calls `space.set_research(ResearchUi { status, counters, found, tavily: bool, visible })` and reads `space.take_research_intents() -> Vec<ResearchIntent { Pause(bool), SetCap(u32), ShowLatest }>`. This avoids changing `Space::show(ui, view)`, which about 200 tests call.
- Chip rect: top-right, 16 in. The breadcrumb's overflow width shrinks by the chip width + 16 (UI-SPEC).
- Popover: `egui::Area` + `Frame::popup`, `checkbox`, and `DragValue::new(&mut cap).range(1..=100)`. Send on `drag_stopped() || lost_focus()`.
- No animation. The worker's `wake` already repaints on every message [VERIFIED: worker.rs:339-342].

### Anti-Patterns to Avoid
- **Blocking on the research channel:** never `recv()` or `recv_timeout` on the UI thread; only `try_recv`. `Sender::send` on the unbounded `std::sync::mpsc` channel never blocks.
- **Writing to the prompting note while its editor is open:** its next autosave would hit `base_hash` `Conflict` and open the conflict strip. Defer the anchor (Pattern 6).
- **Parsing `source_meta::read` for every note every frame:** cache per snapshot pointer.
- **Adding provenance edges to `self.edges`:** they would become pickable and selectable.
- **Calling `ureq` or `Embedder::vector` for research:** use `UreqHttp` (User-Agent + timeout) and `raw()` (256-d).
- **Opening any URL scheme:** only `http`/`https` go to `ctx.open_url`.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Query derivation, idle/topic shift | A new debounce in the app | `Deriver` inside the worker (fed `Edited`) | Tested: one query per shift, none on the same topic |
| Rate limits, fallback, cache, exhausted parking | App-side retry logic | The worker (`Pacer`, `Cache`, `State.exhausted_until`) | D-R6..D-R10 encode the provider rules |
| Placement near the prompting card | App-side layout | `plan_sources` (+ `SOURCE_H`) | Deterministic, no overlap, dedupe, never names `prompting_rel` |
| Note file names | String munging | `source_meta::file_name` (+ Store `check_rel`) | Already strips `/ \ # | ^ : [ ]` and leading dots |
| Trash | `fs::remove_file` | Store `move_to_trash` | Recoverable, journaled, symlink-checked |
| `^id` creation and reuse | Regex insertion | `blocks::insert_anchor` via the Store | Reuses existing ids; refuses headings and fences |
| Frontmatter edits | Re-serializing YAML | Value-bytes splice with `verify` | Keeps user bytes, comments and CRLF |
| Undo of Keep and Dismiss | Custom inverse commands | `undo::entry_from` + `Restore` (whole-file, hash-guarded) | Works once the Store returns `FileChange`s |
| Dashed strokes | Manual segment math | `Shape::dashed_line` | In epaint 0.36.2 |

**Key insight:** almost everything hard already exists. The new risk is all in **routing**: who sends a write, who receives its report, in what order the ledger and the snapshot land, and when the prompting note may be touched.

## Common Pitfalls

### Pitfall 1: research write reports are swallowed
**What goes wrong:** batches sent with `VaultHost::write` from outside `Space` never get their report. `Space::pump` drains every report and `on_report` returns early for unknown tickets.
**How to avoid:** use `WriteKind::Research` through `Space.outbox` (Pattern 2).
**Warning signs:** a failing vault folder shows no "Couldn’t add the sources…" notice.

### Pitfall 2: duplicate cards from racing triggers
**What goes wrong:** `plan_sources` dedupes against the worker's last `Snapshot`. Two triggers before the first batch lands (two notes, or a fast restart) can emit the same `source_key` twice. This breaks "never re-adds an already-present source".
**How to avoid:** in `Space::queue_research`, drop `CreateNote`s whose `source_key(read(body))` is already in the current snapshot's source cache or in an in-flight research batch, and drop `rel`s that already exist. A batch can also fail with `Exists`. Commands before the failed one stay applied [VERIFIED: vault_host.rs:59-60, 448-462], so treat `Exists` as silent.

### Pitfall 3: ledger and snapshot ordering
**What goes wrong:** if the UI thread appends to `dismissed.jsonl` after the report, research may already have reloaded the ledger from the snapshot, and can re-suggest the dismissed source.
**How to avoid:** append on the vault thread before `publish` (Pattern 8).

### Pitfall 4: pump and drain only on the graph
**What goes wrong:** with a tool full-window, `Write` and `Status` pile up and reports wait.
**How to avoid:** call `poll` + `pump` unconditionally each frame in `App::ui`.

### Pitfall 5: the chip lies after a cap change or unpause
**What goes wrong:** the worker's `SetDailyCap` sends only `Counters`. `Pause(false)` and start-up always send `Idle`, even when `today >= cap` [VERIFIED: worker.rs:148-152, 180-189]. The UI-SPEC needs "Out of searches" at once.
**How to avoid:** add `fn resting_status(&self) -> ResearchStatus` in the worker (`Paused` / `OutOfSearches` / `Idle`), used on start, on unpause and after `SetDailyCap`, with a worker test. This is the "concrete integration need" the CONTEXT allows.

### Pitfall 6: `SOURCE_H` without the body-area change
**What goes wrong:** cards placed at 240 but drawn with the Phase 3 `body_area` overlap the footer.
**How to avoid:** for source cards, end `body_area` 33 local units higher (UI-SPEC footer block). Have the editor use the same reduced area so the edit handoff stays pixel-identical. Update `crates/research/tests/place.rs` (fixture rects use `h: 150.0` at line 98) and add an `h: 240` assertion.

### Pitfall 7: untrusted provider text becomes vault structure
**What goes wrong:** an abstract or title containing `[[Note]]`, `![[x]]` or a trailing ` ^abc` is written verbatim by `source_meta::render` [VERIFIED: lib.rs:104-116]. Phase 3 then parses it as a real link, embed or block id.
**How to avoid:** in `render`, neutralize `[[` (for example `[\u{200B}[` or `\[\[`) and a trailing `^id` token in the title and abstract, and cap the abstract length (for example 2,000 chars). Add a `source-meta` test.

### Pitfall 8: computed (unpositioned) prompting cards
**What goes wrong:** `plan_sources` anchors on `index.placed`. The app draws unpositioned notes from its session `memo`, which can differ after research adds cards, so the cards land slightly away from the drawn card [VERIFIED: place.rs:40-46; space/mod.rs memo doc].
**How to avoid:** accept it (notes created in the app always have x/y). Note it in HUMAN-QUESTIONS. Do not write the prompting note's rect from research, because that would break "never edits the note being typed in".

### Pitfall 9: overlapping workers on a vault switch
**What goes wrong:** `Shutdown` is only read between requests, and a stalled request can take up to 15 s. The old worker can briefly overlap the new one: the shared cache is fine (atomic rename), but arXiv spacing could be breached once.
**How to avoid:** acceptable. Optionally delay the new worker's first network search until the old one's `rx` disconnects. Log it.

### Pitfall 10: first edit after restart always searches
**What goes wrong:** the `Deriver` has no persisted topic memory (`searched: false` → shifted), so the first idle edit of each note per session triggers a query.
**How to avoid:** acceptable. The 24 h cache serves repeats with no network, and the cap counts only uncached triggers (D-R7). Document it.

## Code Examples

### Verified discrete values (quoted verbatim)
- `crates/research/src/worker.rs:41-49`:
  ```rust
  pub enum ResearchIn {
      /// A note's whole text after an edit.
      Edited { rel: String, body: String, now_ms: i64 },
      /// The vault as it is now; searches wait for the first one.
      Snapshot(Arc<VaultIndex>),
      Pause(bool),
      SetDailyCap(u32),
      Shutdown,
  }
  ```
- `worker.rs:52-62`: `pub enum ResearchStatus { Idle, Searching, Offline, ProviderExhausted(&'static str), OutOfSearches, Paused, }` (doc comments elided).
- `worker.rs:65-70`: `pub enum ResearchOut { Status(ResearchStatus), Write { prompting_rel: String, cmds: Vec<VaultCmd> }, Counters { today: u32, cap: u32 }, }`
- `worker.rs:81`: `const LAST_RESORT: &str = "duckduckgo";`
- `crates/research/src/place.rs:15`: `pub const CARDS_PER_TRIGGER: usize = 3;` and `place.rs:69`: `let rect = place_free(&occupied, (CARD_W, CARD_H), anchor, GAP);`
- `crates/vault/src/layout.rs:11-13`: `pub const CARD_W: f64 = 230.0;` `pub const CARD_H: f64 = 150.0;` `pub const GAP: f64 = 30.0;`
- `crates/research/src/state.rs:10`: `pub const DEFAULT_CAP: u32 = 30;`; `state.rs:38`: `vault_root.join(".tapestry").join("research").join("state.json")`
- `crates/research/src/dismissed.rs:9`: `vault_root.join(".tapestry").join("research").join("dismissed.jsonl")`
- `crates/research/src/query.rs:25-27`: `idle_ms: 2500,` `shift_threshold: 0.75,` `max_terms: 6,`
- `crates/research/src/http.rs:87`: `pub const USER_AGENT: &str = "TapestryCanvas/0.1 (+mailto:kaelen1cook@gmail.com)";`; `http.rs:97`: `.timeout_global(Some(Duration::from_secs(15)))`
- `crates/source-meta/src/lib.rs:82-96` key order: `put("source", …)`, `put("url", …)`, `("doi"…), ("openalex"…), ("arxiv"…)`, `put("referenced-works", …)`, `put("query", …)`, `put("found", …)`, `put("prompted-by", …)`, `put("suggested", meta.suggested.to_string())`; `lib.rs:58`: `suggested: matches!(get("suggested"), Some(Value::Bool(true))),`
- `crates/vault/src/frontmatter.rs:15`: `pub const APP_KEYS: [&str; 8] = ["x", "y", "w", "h", "created", "world-x", "world-y", "world-scale"];`
- `crates/vault/src/store.rs:80`: `pub const TRASH_DIR: &str = "trash";`; `crates/vault/src/journal.rs:14`: `pub const DIR: &str = ".tapestry";`
- `apps/canvas/src/space/interact.rs:33-41`: `pub enum Op { CreateNote, MoveCard, ResizeCard, Connect, EditDescription, RemoveConnection, MoveFolder, }`. Add `KeepSource` ("keep source") and `DismissSource` ("dismiss source") to `Op` and `Op::label`.
- `apps/canvas/src/space/edit.rs:26`: `pub const AUTOSAVE_SECONDS: f64 = 0.4;`
- `apps/canvas/src/space/notice.rs:19-20`: `pub const INFO_SECONDS: f64 = 3.0;` `pub const ERROR_SECONDS: f64 = 6.0;`
- `apps/canvas/src/space/pick.rs:22,24,30,31`: `LOD_BLOCK_PX: f32 = 8.0`, `LOD_TITLE_PX: f32 = 40.0`, `CARD_PAD: f64 = 12.0`, `TITLE_ROW: f64 = 24.0`
- `apps/canvas/src/space/cards.rs:346-352` stroke ladder: `Idle => Stroke::new(1.2, crate::MUTED)`, `Hover => Stroke::new(1.6, crate::INK)`, `Selected => Stroke::new(2.0, crate::INK)`

### `SOURCE_H` change (crates/research/src/place.rs)
```rust
/// Height of a new source card: tall enough that the abstract shows under
/// the `# {title}` line (04-UI-SPEC).
pub const SOURCE_H: f64 = 240.0;
// …
let rect = place_free(&occupied, (CARD_W, SOURCE_H), anchor, GAP);
```
Export it from `lib.rs` next to `CARDS_PER_TRIGGER`, so the app's footer and LOD code shares it.

### Stalled-provider app test (sketch; the stall mock pattern is in crates/research/tests/worker.rs:29-75)
```rust
#[test]
fn a_stalled_provider_never_stalls_a_frame() {
    // ResearchHost with a RouteHttp whose every host stalls (None), real VaultHost on temp_nested_vault.
    // Feed Edited for "A/Alpha.md", then run ~200 frames of space.show + host.poll + space.pump with
    // a card drag in the middle; assert each frame's wall time < 50 ms and the drag's SetLayout lands.
}
```

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| ROADMAP: `source: auto`, `status: suggested`, `found_from`, `Sources/` subfolder | source-meta keys; cards in the prompting note's folder | S0/S1, 2026-10-22; UI-SPEC #35(f) | Plans use source-meta keys only |
| `CardKept`/`CardDismissed` as journal-only events | CR-1/CR-2: they write files and return `FileChange`s | This phase | Updates `tests/store.rs::card_events_append_without_note_writes` |
| OpenAlex "polite pool" `mailto=` | Per-IP credit budget (search = 10 credits, ~100/day keyless), optional `OPENALEX_API_KEY` | Verified 2026-10-22 (STACK.md) | Default cap 30 stays below the keyless budget |

**Deprecated/outdated:** the CONTEXT's "`^id` on keep or idle" is replaced by "Keep only" (UI-SPEC).

## Assumptions Log

| # | Claim | Section | Risk if Wrong |
|---|-------|---------|---------------|
| A1 | Research is off for `TAPESTRY_SHOT` runs unless `TAPESTRY_RESEARCH=1`, and fully off with `TAPESTRY_RESEARCH=0` | Pattern 1 | Screenshots hit the network or mutate fixture vaults |
| A2 | `model2vec_rs::StaticModel` is `Send + Sync`, so `Embedder: Embed` compiles | Pattern 4 | Needs a wrapper (for example a dedicated embed thread) |
| A3 | Flipping `suggested` to `false` is acceptable instead of deleting the line (CR-1 wording) | Alternatives | Cosmetic. Log in HUMAN-QUESTIONS |
| A4 | Extending `VaultCmd::CardKept`/`CardDismissed` with `base_hash`/`anchor` is acceptable to the orchestrator (CR-1/CR-2 are "decided by the orchestrator") | Pattern 6, 8 | Fall back to two-step writes |
| A5 | The Keep line choice (remembered cursor line, else most query keywords) satisfies "the prompting line" | Pattern 6 | The wrong paragraph gets the `^id`; undo fixes it |
| A6 | Escaping `[[` and trailing `^id` in provider text is in scope (a source-meta change) | Pitfall 7 | Spurious links and block ids from provider text |
| A7 | `ureq` 3 default features give TLS (rustls) for https providers | Security | Live smoke already passed over https, so the risk is low |

## Open Questions (RESOLVED)

1. **Does the orchestrator accept the `CardKept` shape change?** (RESOLVED)
   - Known: only two tests construct these variants; research never emits them.
   - Recommendation: plan it as described and log it in HUMAN-QUESTIONS (non-blocking).
   - **RESOLVED:** yes, adopted as recommended (assumption A4). 04-03 extends `VaultCmd::CardKept` with `base_hash` and `anchor: Option<KeptAnchor>` and `VaultCmd::CardDismissed` with `base_hash`, updating the existing tests that construct them; 04-05 sends them from the app. Logged non-blocking in HUMAN-QUESTIONS #36(a) and the item 04-03 Task 3 appends; no checkpoint (unattended run).
2. **What about a deferred anchor when the user never leaves edit mode on the prompting note before quitting?** (RESOLVED)
   - Recommendation: the card is already kept, and the pending anchor is dropped on exit (`pending_anchor` is session-only). Acceptable, because the edge then leaves from the card centre (UI-SPEC partial state).
   - **RESOLVED:** adopted as recommended. 04-05 keeps the pending anchor in memory only: the card is kept at once, the `^id` waits until no editor holds the prompting note, and it is dropped if Tapestry quits first (the edge then leaves from the card centre) or if the keep is undone (`keep_defers_anchor_while_editing`, `a_pending_anchor_is_dropped_when_the_keep_is_undone`). Logged non-blocking in HUMAN-QUESTIONS #36(b) and the item 04-05 Task 3 appends.
3. **Should Tavily appear in the disclosure when the key is present but exhausted?** (RESOLVED)
   - Recommendation: list it whenever the key is set (UI-SPEC wording).
   - **RESOLVED:** adopted as recommended: Tavily is listed whenever `TAVILY_API_KEY` is set and non-empty, exhausted or not, per the approved UI-SPEC Research popover row 7. 04-01 records `ResearchHost::tavily()` from the same non-empty-key rule `providers_from_env` uses, and 04-06 `disclosure(tavily)` reads it (`popover_copy_follows_the_state`, threat T-04-26). No human question needed, since it follows the approved UI-SPEC copy.

## Environment Availability

| Dependency | Required By | Available | Version | Fallback |
|------------|------------|-----------|---------|----------|
| Rust toolchain | build/test | ✓ | cargo 1.99.0, rustc 1.99.0 | — |
| Offline crate registry (egui 0.36.2, model2vec-rs 0.3.0, research deps) | `--offline` builds | ✓ | in `~/.cargo/registry` | — |
| Model2Vec potion-base-8M files | real embeddings | ✓ | `~/.cache/tapestry/models/potion-base-8M/{config.json,model.safetensors,tokenizer.json}` | Keyword Jaccard fallback (D-R1) |
| Network to OpenAlex, arXiv, Wikipedia, DDG | live smoke only (`--ignored`) | ✓ (S1 live smoke passed 2026-10-22) | — | Fixture tests; the smoke result goes to HUMAN-QUESTIONS |
| `TAVILY_API_KEY` / `OPENALEX_API_KEY` | optional providers | ✗ (unset in this shell) | — | Keyless providers; Tavily tests use a fixture |

**Missing dependencies with no fallback:** none.

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in `#[test]`; headless `egui::Context` for paint and interaction (as in Phase 3) |
| Config file | none |
| Quick run command | `cargo test -p <crate> --offline <filter>` (for example `cargo test -p tapestry-canvas-app --offline research_host::`) |
| Full suite command | `cargo test -p tapestry-research -p tapestry-vault -p tapestry-source-meta -p tapestry-embed -p tapestry-canvas-app --offline && cargo build --workspace --offline` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| RSRCH-01 | Topic change after idle → one query; same topic → none (core) | unit | `cargo test -p tapestry-research --offline --test derive` | ✅ |
| RSRCH-01 | A successful `SaveBody` report yields exactly one `Edited` with the full after-text; no `Edited` per keystroke | unit | `cargo test -p tapestry-canvas-app --offline space::tests::saved_bodies_feed_research` | ❌ Wave 0 |
| RSRCH-01 | `Embedder: Embed` gives 256-d vectors, `None` before ready | unit + ignored model test | `cargo test -p tapestry-canvas-app --offline embed::` (+ `-- --ignored` for the model) | ❌ Wave 0 |
| RSRCH-02 | Provider parsing, spacing, fallback, Tavily only when keyed (core) | unit | `cargo test -p tapestry-research --offline --test providers --test pace --test worker` | ✅ |
| RSRCH-02 | `providers_from_env` includes Tavily only with a non-empty key and OpenAlex with a key when set; DDG last | unit | `cargo test -p tapestry-canvas-app --offline research_host::providers_follow_env` | ❌ Wave 0 |
| RSRCH-02 | Live smoke (agent-run, logged to HUMAN-QUESTIONS) | live, ignored | `cargo test -p tapestry-research --offline --test live -- --ignored` and `cargo test -p tapestry-canvas-app --offline research_host::live -- --ignored` | ✅ / ❌ |
| RSRCH-03 | `plan_sources` places at 230 × 240 with no overlap | unit | `cargo test -p tapestry-research --offline --test place` | ✅ (extend) |
| RSRCH-03 | A `Write` batch through `WriteKind::Research` creates the cards, with no undo entry; failure shows the research notice once | integration (real VaultHost) | `cargo test -p tapestry-canvas-app --offline space::tests::research_batch_` | ❌ Wave 0 |
| RSRCH-03 | Suggested card paints a dashed outline + `Suggested`/`Keep`/`Dismiss` footer; kept paints solid + provider and date; footer buttons only at ≥ 9 px | headless paint | `cargo test -p tapestry-canvas-app --offline space::sources` | ❌ Wave 0 |
| RSRCH-03 | Provenance edge dashed for suggested, solid from the `^id` row with a dot for kept; not pickable | headless paint + pick | `cargo test -p tapestry-canvas-app --offline space::sources::provenance` | ❌ Wave 0 |
| RSRCH-03 | `CardKept` flips `suggested`, reuses or inserts `^id`, writes `prompted-by` `rel#^id`, returns files; undo restores both | vault integration + app e2e | `cargo test -p tapestry-vault --offline --test store card_kept` ; `cargo test -p tapestry-canvas-app --offline space::tests::keep_` | ❌ Wave 0 (replace `card_events_append_without_note_writes`) |
| RSRCH-03 | `splice_source_keep` keeps every other byte; refuses unspliceable forms | unit | `cargo test -p tapestry-vault --offline --test frontmatter source_keep` | ❌ Wave 0 |
| RSRCH-04 | `plan_sources` never touches the prompting note; skips present and dismissed (core) | unit | `cargo test -p tapestry-research --offline --test place --test worker snapshot_rereads_dismissed` | ✅ |
| RSRCH-04 | `CardDismissed` trashes the note and journals; the host appends the key before the snapshot; undo removes it; redo re-appends | vault + app integration | `cargo test -p tapestry-vault --offline --test store card_dismissed` ; `cargo test -p tapestry-canvas-app --offline vault_host::tests::dismiss_ledger` | ❌ Wave 0 |
| RSRCH-04 | Duplicate `source_key` across racing batches is dropped | unit | `cargo test -p tapestry-canvas-app --offline space::tests::research_dupes_dropped` | ❌ Wave 0 |
| RSRCH-04 | Keep while the prompting note is being edited defers the anchor until edit exit; no conflict strip | app e2e | `cargo test -p tapestry-canvas-app --offline space::tests::keep_defers_anchor_while_editing` | ❌ Wave 0 |
| RSRCH-04 | Provider text `[[X]]` in an abstract does not create a link | unit | `cargo test -p tapestry-source-meta --offline render_neutralizes_links` | ❌ Wave 0 |
| RSRCH-05 | Cap and pause persist; midnight reset (core) | unit | `cargo test -p tapestry-research --offline --test state --test worker` | ✅ |
| RSRCH-05 | Lowering the cap ≤ today → `OutOfSearches` at once; unpause respects the cap | unit | `cargo test -p tapestry-research --offline --test worker cap_lowered_shows_out_of_searches` | ❌ Wave 0 |
| RSRCH-05 | The chip maps each status to dot, label and colour; hidden until the first status; `Found n` for 8 s over Idle only; popover sends Pause and SetCap | headless UI | `cargo test -p tapestry-canvas-app --offline space::chip` | ❌ Wave 0 |
| RSRCH-05 | `ResearchHost` restarts the worker on a root change and sends `Snapshot` only on a new generation | unit | `cargo test -p tapestry-canvas-app --offline research_host::` | ❌ Wave 0 |
| RSRCH-06 | Stalled `Http` never blocks the caller; repeat served from cache (core) | unit | `cargo test -p tapestry-research --offline --test worker never_blocks_the_caller repeat_after_restart_comes_from_the_cache` | ✅ |
| RSRCH-06 | App-level: frames stay under budget and a card drag lands while the provider stalls | integration | `cargo test -p tapestry-canvas-app --offline research_host::a_stalled_provider_never_stalls_a_frame` | ❌ Wave 0 |
| UI backstop | Fixture screenshot (own note, 2 suggested, 1 kept) with `TAPESTRY_VAULT` + `TAPESTRY_GOTO` + `TAPESTRY_SHOT` | agent-run screenshot, logged | `TAPESTRY_RESEARCH=0 TAPESTRY_VAULT=<fixture> TAPESTRY_GOTO=<folder> TAPESTRY_SHOT=<png>:3 cargo run -p tapestry-canvas-app --offline` | ❌ fixture needed |

Note: `cargo test` takes several name filters only as separate runs. Where a row lists two filters, run them as two commands.

### Sampling Rate
- **Per task commit:** the quick command for the touched module (`--test store <name>`, `research_host::`, `space::sources`, and so on).
- **Per plan:** the full suite command.
- **Phase gate:** full suite green, plus `cargo build --workspace --offline`, before `/gsd-verify-work`. Live smoke and screenshot results go to `.context/HUMAN-QUESTIONS.md`.

### Wave 0 Gaps
- [ ] `apps/canvas/src/research_host.rs` tests module: a mock `Http` (copy `RouteHttp` from `crates/research/tests/worker.rs:29-75`), a `FakeClock`, temp vaults (`space::test_support::temp_nested_vault`)
- [ ] A source-card fixture vault (one own note, two suggested, one kept with `prompted-by: "X.md#^id"`) under `apps/canvas/tests/fixtures/` or generated in `test_support`
- [ ] `crates/vault/tests/store.rs`: replace `card_events_append_without_note_writes` with `card_kept_*` / `card_dismissed_*`
- No framework install needed.

## Security Domain

### Applicable ASVS Categories

| ASVS Category | Applies | Standard Control |
|---------------|---------|-----------------|
| V2 Authentication | no (no accounts; optional API keys come from env) | Keys read from env only; never written to the vault, state, cache or logs |
| V3 Session Management | no | — |
| V4 Access Control | no | — |
| V5 Input Validation | yes | serde with defaults for provider JSON; `source_meta::file_name` + Store `check_rel` for paths; JSON-quoted YAML values; neutralize `[[`/`^id` in provider text (Pitfall 7); only `http`/`https` URLs opened |
| V6 Cryptography | no (sha2 only for cache keys) | — |
| V8 Data Protection | yes | Popover disclosure that keywords go to free services; cache under `~/.cache/tapestry/research/` is disposable |
| V12 Files and Resources | yes | Writes only through `Store` (atomic, symlink-checked); trash instead of delete; ledger under `.tapestry/` (never scanned) |
| V13 API / Web Service (client) | yes | One `UreqHttp` agent with a 15 s timeout and a descriptive User-Agent; per-provider pacing; exhausted and blocked parking |

### Known Threat Patterns for this stack

| Pattern | STRIDE | Standard Mitigation |
|---------|--------|---------------------|
| Malicious title or abstract injecting wikilinks, embeds or block ids into the vault | Tampering | Escape in `source_meta::render`; plain-text layout only |
| Hostile URL scheme (`javascript:`, `file:`) in a source card | Elevation | Open only `http`/`https`; hide `Open link` otherwise |
| Path traversal through a provider title used as a file name | Tampering | `file_name` replaces `/ \` and strips leading dots; Store `check_rel` |
| Huge response or abstract filling the disk or slowing paint | DoS | `PER_QUERY = 5`, `CARDS_PER_TRIGGER = 3`, abstract cap, `BODY_CHAR_CAP` in paint |
| Leaking `TAVILY_API_KEY` | Information disclosure | Never in the cache key or files; not printed |
| Stalled endpoint freezing the UI | DoS | Worker thread + `try_recv` only + 15 s timeout (RSRCH-06 test) |

## Sources

### Primary (HIGH confidence; files opened this session)
- `crates/research/src/{lib,worker,place,query,state,dismissed,http,provider,clock,cache}.rs` and `tests/` (API, constants, behavior); a local test run of `cargo test -p tapestry-research --offline` (all pass)
- `crates/source-meta/src/lib.rs`, `crates/embed/src/lib.rs`
- `crates/vault/src/{store,frontmatter,blocks,index,layout,journal,scan,lib}.rs`, `crates/vault/tests/{store,watch}.rs`
- `apps/canvas/src/{main,embed,vault_host,shell}.rs`, `apps/canvas/src/space/{mod,interact,undo,edit,cards,edges,pick,notice,test_support}.rs`
- epaint 0.36.2, egui 0.36.2 and model2vec-rs 0.3.0 sources in `~/.cargo/registry`
- `.planning/streams/research.md`, `research/DONE.md`, `research/STATE.md`, `04-CONTEXT.md`, `04-UI-SPEC.md`, `REQUIREMENTS.md`, `ROADMAP.md`

### Secondary (MEDIUM)
- `.planning/research/STACK.md` provider limits (verified live by the project on 2026-10-22, the same day; not re-fetched, per the "only if cheap" note)

### Tertiary (LOW)
- none

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH. Everything is in the workspace or the local registry, and was read directly.
- Architecture: MEDIUM-HIGH. The seams are verified; `ResearchHost`, the `CardKept` shape and the ledger hook are designed, not yet compiled.
- Pitfalls: HIGH for 1, 3, 4, 5 and 6 (read in code); MEDIUM for 2, 7, 8, 9 and 10 (reasoned from the code).

**Research date:** 2026-10-22
**Valid until:** 2026-11-21 (in-repo seams; recheck if Phase 3 verification changes `space/mod.rs` or `vault_host.rs`)
