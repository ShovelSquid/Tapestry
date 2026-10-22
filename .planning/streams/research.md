# S1 Research core (Phase 4) — contract (draft)

**Requirements:** RSRCH-01, RSRCH-02, RSRCH-04 (core parts), RSRCH-05 (state
and counters), RSRCH-06. RSRCH-03 placement logic is core; drawing the cards
is the slot-in. Stack and provider facts: `.planning/research/STACK.md`
(verified 2026-10-22); read it first.

## Owns
- `crates/research/**` (new crate `tapestry-research`)
- `.planning/streams/research/**` (this stream's plans, STATE, summaries)
- `~/Tree/Core Streams/research.md` (status note)

## Uses (frozen)
- `tapestry-embed` (S0): `Embed`, `cosine`, `HashEmbed` for tests.
- `tapestry-source-meta` (S0): `SourceMeta`, `render`, `source_key`, `file_name`.
- `tapestry-vault` at `ab5d16a`, read-only API: `VaultIndex`, `NoteMeta`
  (`text`, `body_start`, `placed`), `layout::{Rect, place_free, CARD_W, CARD_H, GAP}`,
  `frontmatter::split`, `store::VaultCmd` (as an output type only; the core
  never opens a `Store`).
- `ureq` 3 (workspace already has it), `serde`, `serde_json`. Parsers for
  arXiv Atom and DDG HTML per STACK.md (`feed-rs` or `atom_syndication`,
  `scraper`); new dependencies are allowed in this crate only.
- No `tokio`, no `reqwest`, no egui.

## Exposes (target API; names may be refined, shapes may not)

```rust
// Query derivation (RSRCH-01): keywords + embeddings, no LLM.
pub struct QueryConfig { pub idle_ms: u64, pub shift_threshold: f32, pub max_terms: usize }
pub struct Query { pub text: String, pub prompting_rel: String, pub topic: Option<Vec<f32>> }
pub struct Deriver { /* per-note topic memory */ }
impl Deriver {
    pub fn new(cfg: QueryConfig, embed: Arc<dyn Embed>) -> Self;
    /// Feed every edit; returns a query only after `idle_ms` with no edit
    /// AND a topic shift (cosine to the last searched topic below
    /// `shift_threshold`, or no previous topic).
    pub fn observe(&mut self, rel: &str, body: &str, now_ms: i64) -> Option<Query>;
    pub fn tick(&mut self, now_ms: i64) -> Option<Query>;
}

// Providers (RSRCH-02).
pub struct Hit { pub provider: &'static str, pub title: String, pub url: String,
                 pub abstract_text: String, pub doi: Option<String>,
                 pub openalex: Option<String>, pub arxiv: Option<String>,
                 pub referenced_works: Vec<String> }
pub enum ProviderError { RateLimited { retry_after_s: u64 }, Exhausted, Blocked, Network(String), Parse(String) }
pub trait Provider: Send {
    fn name(&self) -> &'static str;
    fn min_spacing(&self) -> Duration;          // arXiv 3 s, DDG 3 s, Wikipedia 1 s, OpenAlex 0.2 s, Tavily 1 s
    fn search(&self, q: &str, http: &dyn Http) -> Result<Vec<Hit>, ProviderError>;
}
/// HTTP seam so tests replay fixtures; the real impl wraps one `ureq::Agent`
/// (15 s global timeout, `TapestryCanvas/0.1 (+mailto:...)` User-Agent,
/// `http_status_as_error(false)`).
pub trait Http: Send + Sync { fn send(&self, req: HttpReq) -> Result<HttpResp, String>; }
pub fn openalex(key: Option<String>) -> impl Provider;  // reads x-ratelimit-* headers
pub fn arxiv() -> impl Provider;
pub fn wikipedia() -> impl Provider;
pub fn tavily(key: String) -> impl Provider;            // only when TAVILY_API_KEY is set
pub fn duckduckgo() -> impl Provider;                   // last resort, block detection

// Worker (RSRCH-05, RSRCH-06): one std::thread, mpsc in and out.
pub enum ResearchIn { Edited { rel: String, body: String, now_ms: i64 },
                      Snapshot(Arc<VaultIndex>), Pause(bool), SetDailyCap(u32), Shutdown }
pub enum ResearchStatus { Idle, Searching, Offline, ProviderExhausted(&'static str), OutOfSearches, Paused }
pub enum ResearchOut { Status(ResearchStatus),
                       /// Ready to send to the host's write queue as one batch.
                       Write { prompting_rel: String, cmds: Vec<VaultCmd> },
                       Counters { today: u32, cap: u32 } }
pub struct Research { pub tx: Sender<ResearchIn>, pub rx: Receiver<ResearchOut> }
pub fn start(cfg: ResearchConfig, embed: Arc<dyn Embed>, http: Arc<dyn Http>,
             providers: Vec<Box<dyn Provider>>, vault_root: PathBuf,
             cache_dir: PathBuf, wake: Box<dyn Fn() + Send>) -> Research;

// Placement and dedupe (RSRCH-03, RSRCH-04): pure.
pub fn plan_sources(index: &VaultIndex, prompting_rel: &str, hits: &[Hit],
                    query: &str, now_iso: &str, dismissed: &HashSet<String>) -> Vec<VaultCmd>;
```

- `wake` is called after every `ResearchOut` (the app passes
  `ctx.request_repaint`).
- Fallback order per D-09: OpenAlex + arXiv + Wikipedia every trigger;
  Tavily added when keyed and not exhausted; DDG only when everything else
  returned nothing or is exhausted.
- `plan_sources` never emits a command touching `prompting_rel` (research
  never edits the note being typed), skips sources whose `source_key` is
  already in the vault or in `dismissed`, never researches a source card
  (`source-meta::read(text).is_some()` notes are ignored by `Deriver`),
  places cards with `place_free` near the prompting card in its folder,
  and caps cards per trigger (default 3).

## State it keeps
- `.tapestry/research/state.json` (vault): daily counter, day, cap, paused,
  OpenAlex `x-ratelimit-reset`, per-provider exhausted-until. Survives
  restarts (RSRCH-05).
- `.tapestry/research/dismissed.jsonl` (vault): source keys the user turned
  down, appended at integration when a `CardDismissed` is journaled; the
  core reads it on start and on `Snapshot`.
- `~/.cache/tapestry/research/` (disposable): responses keyed by
  `sha256(provider + normalized query)`, 24 h TTL.

## Definition of done (this stream's milestone)
Fixture and fake-clock tests, no network, all in `cargo test -p tapestry-research --offline`:
1. A topic change after an idle pause yields exactly one query; continued
   writing on the same topic yields none (RSRCH-01, phase 4 criterion 1).
2. One recorded response per provider parses (OpenAlex with null
   abstracts and `abstract_inverted_index` inversion, arXiv Atom,
   Wikipedia, Tavily, DDG direct and `uddg=` hrefs); DDG 202 or zero
   results reads as `Blocked`; Tavily 432/433 and OpenAlex low credits read
   as `Exhausted` (criterion 2).
3. Spacing: a fake clock shows arXiv never gets two requests within 3 s,
   and so on per provider.
4. A stalled fake `Http` never blocks the caller's thread; `start` returns
   at once and `Edited` sends never block (criterion 5, headless half).
5. A repeated query within 24 h is served from cache with zero `Http`
   calls; the cache survives a restart of the worker.
6. Daily cap and pause persist across a worker restart; the counter resets
   at local midnight; `OutOfSearches` shows when the cap is hit.
7. `plan_sources`: never touches the prompting note, never re-adds a
   present or dismissed source, never places over an existing card, output
   is identical for identical inputs.
8. A live smoke test behind `#[ignore]` hits each keyless provider once.

## Slot-in (Phase 4 integration plan, after Phase 3; not this stream)
- `apps/canvas`: adapt `embed::Embedder` to `Embed`; feed `Edited` from the
  03-06 in-card editor; send `ResearchOut::Write` batches through
  `VaultHost::write`; draw `prompted-by` lines and the suggested style
  from `source-meta::read`; status chip, pause and cap controls in the shell.
- **Contract change requests for `crates/vault`** (decided by the
  orchestrator, implemented on `ws/core` at integration):
  - CR-1: `VaultCmd::CardKept` should also remove `suggested` from the
    note's frontmatter (today it only journals; the Store only edits
    `APP_KEYS`). Alternative: treat "suggested" as journal state only.
  - CR-2: `VaultCmd::CardDismissed` should trash the note (like Restore's
    trash) and the host should append its `source_key` to
    `dismissed.jsonl`.

## Open decisions (defaults chosen; logged for Kaelen)
- Idle pause 2.5 s, topic-shift threshold cosine 0.75, 3 cards per trigger,
  default daily cap 30 triggers (STACK.md guidance), 6 keyword terms.
- Source cards go in the prompting note's folder rather than a `Sources/`
  subfolder.

## Out of scope
Any UI, editing notes, citations-as-proposals (S2), fetching full pages.
