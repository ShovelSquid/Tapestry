# S2 Proposals core (Phase 5) — contract (draft)

**Requirements:** PROP-01, PROP-03 fully; PROP-02's write rules (the keep
flow's commands and its refusal of empty descriptions). The proposals panel
and the description prompt are the slot-in. Locked: D-06 (`^id` anchors,
`[[Note#^id|description]]`), D-07 (the user writes every description; the
app only proposes).

## Owns
- `crates/proposals/**` (new crate `tapestry-proposals`)
- `.planning/streams/proposals/**`
- `~/Tree/Core Streams/proposals.md`

## Uses (frozen)
- `tapestry-embed` (S0), `tapestry-source-meta` (S0: `read`, `SourceMeta.openalex`,
  `referenced_works`, `source_key`).
- `tapestry-vault` at `ab5d16a`, read-only: `VaultIndex` (`notes`, `outlinks`,
  `backlinks`, `link_path`, `build_link`, `resolve`), `NoteMeta`
  (`text`, `body_start`, `blocks`, `hash`), `links::validate_description`,
  `blocks` (line helpers), `store::VaultCmd::{InsertAnchor, AddLink}` as
  output types.
- No egui, no network (citations come from fields S1 already stored).

## Exposes (target API)

```rust
pub enum Kind { Similar { score: f32 }, Cites }
pub struct Proposal {
    /// Stable across runs: hash of (min(a,b), max(a,b), kind tag) over
    /// normalized rels, so a declined pair stays declined after renames
    /// only if both keys still match (documented limitation).
    pub key: String,
    pub source_rel: String,          // where the link would be written
    pub target_rel: String,
    pub source_line: Option<usize>,  // best-matching body line, if any
    pub kind: Kind,
}
pub struct ProposeConfig { pub k: usize, pub threshold: f32, pub max_live: usize }

/// Embedding vectors per note, recomputed only when `NoteMeta.hash` changes.
pub struct VectorCache { /* rel -> (hash, Vec<f32>) */ }
impl VectorCache {
    pub fn new(embed: Arc<dyn Embed>) -> Self;
    pub fn update(&mut self, index: &VaultIndex);
}

/// Mutual top-k above `threshold` over note bodies (frontmatter excluded,
/// source cards included), plus citation pairs where a source's
/// `referenced_works` contains another source's `openalex` id. Excludes
/// pairs already linked in either direction, declined keys, and
/// Folder/Folder.md notes; sorted by kind then score; truncated to
/// `max_live`. Pure and deterministic for a fixed input.
pub fn propose(index: &VaultIndex, vectors: &VectorCache, declined: &Ledger,
               cfg: &ProposeConfig) -> Vec<Proposal>;

pub enum KeepError { EmptyDescription, Description(LinkError), Stale, TargetMissing }
/// The batch that keeping writes: an `InsertAnchor` on the target when the
/// link should point at a line, then one `AddLink` with the user's
/// description. Refuses an empty or invalid description; refuses when
/// either note's hash differs from `index` (stale).
pub fn keep(index: &VaultIndex, p: &Proposal, target_line: Option<usize>,
            description: &str) -> Result<Vec<VaultCmd>, KeepError>;

/// `.tapestry/proposals/declined.jsonl`: one `{key, a, b, kind, t}` per line.
pub struct Ledger { /* ... */ }
impl Ledger {
    pub fn load(vault_root: &Path) -> std::io::Result<Ledger>;
    pub fn contains(&self, key: &str) -> bool;
    pub fn decline(&mut self, vault_root: &Path, p: &Proposal, t_ms: i64) -> std::io::Result<()>;
}

/// Picks `threshold` from a labelled fixture vault (pairs that should and
/// should not be proposed); used by a test and by the calibration note.
pub fn calibrate(index: &VaultIndex, vectors: &VectorCache,
                 positives: &[(&str, &str)], negatives: &[(&str, &str)]) -> f32;
```

## Definition of done
`cargo test -p tapestry-proposals --offline`, using `HashEmbed` and fixture vaults:
1. On a fixture vault, `propose` returns the expected similarity pairs
   (mutual top-k above threshold) and the expected citation pairs; output
   is identical across runs (phase 5 criterion 1).
2. Already-linked pairs, declined keys and Folder notes never appear.
3. `keep` with an empty or whitespace description returns
   `EmptyDescription` and no commands; with a description it returns
   `InsertAnchor` (when a line is chosen) followed by one `AddLink` whose
   description is exactly the user's text (criterion 2). Applying that
   batch to a temp vault with a real `Store` produces a link the index
   resolves to the target.
4. A declined proposal is absent after the ledger is reloaded from disk
   (restart) (criterion 3).
5. `max_live` caps the list (criterion 3).
6. `calibrate` on the fixture picks a threshold that separates the
   labelled pairs; the calibration and the chosen default are written to
   this stream's SUMMARY.
7. Performance: `propose` on a 2,000-note synthetic vault finishes in
   under 200 ms in release mode (no pairwise disk work).

## Slot-in (Phase 5 integration plan; not this stream)
- `apps/canvas`: run `VectorCache::update` + `propose` on the vault worker
  after each snapshot; proposals panel; keeping opens the description
  prompt (03-06's describe UI), then sends `keep(...)` through
  `VaultHost::write`; decline writes the ledger.
- The real `Embed` adapter is shared with S1's integration.

## Open decisions (defaults chosen)
- k = 3, `max_live` = 12, threshold from `calibrate` (expected about 0.6
  with potion-base-8M; to be re-calibrated with the real model at
  integration because `HashEmbed` scores differ).
- Similarity runs over whole bodies; per-line matching only picks
  `source_line` for a better link anchor.

## Out of scope
UI, network, writing anything without a user-typed description,
re-proposing declined pairs.
