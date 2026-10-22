# S3 Knowledge tree core (Phase 6) — contract (draft)

**Requirements:** TREE-01 (graph model, deterministic layout, live
update), TREE-02 (replay model), TREE-03 (filters, local graph). Drawing,
the scrubber widget and fly-to are the slot-in. Locked: D-10 (live vault
graph plus growth replay).

## Owns
- `crates/tree/**` (new crate `tapestry-tree`)
- `.planning/streams/tree/**`
- `~/Tree/Core Streams/tree.md`

## Uses (frozen)
- `tapestry-vault` at `ab5d16a`, read-only: `VaultIndex` (`notes`, `folders`,
  `links`, `outlinks`, `backlinks`), `NoteMeta` (`rel`, `folder`, `title`,
  `created`, `birth_ms`, `mtime_ms`, `hash`), `journal::{read, Entry, Event}`
  (including `NoteEstimated` and `NoteDeleted`/`NoteRestored`),
  `time::parse_created`, `layout::fnv1a64` for seeding.
- `tapestry-source-meta` (S0): `read` to classify source cards.
- No egui. Positions are plain `f64` pairs; the app maps them to screen.

## Exposes (target API)

```rust
pub enum NodeKind { Note, Source, Folder }
pub struct Node { pub id: String /* rel, or folder rel */, pub kind: NodeKind,
                  pub folder: String, pub title: String, pub born_ms: Option<i64>,
                  pub born_estimated: bool }
pub struct Edge { pub from: String, pub to: String, pub description: Option<String>,
                  pub born_ms: Option<i64> }
pub struct Graph { pub nodes: Vec<Node>, pub edges: Vec<Edge> }

/// Notes as nodes, resolved links as edges (ambiguous links use their
/// pick), folders as cluster nodes; Folder/Folder.md folds into its folder
/// node.
pub fn graph(index: &VaultIndex) -> Graph;

/// Deterministic force layout: positions seeded from `fnv1a64(id)`, a fixed
/// number of steps per `step` call, clusters kept apart by folder. Same
/// graph in, same positions out, on every machine.
pub struct Layout { /* id -> (x, y), velocity */ }
impl Layout {
    pub fn new(graph: &Graph) -> Self;
    /// Advances the simulation; returns `false` once settled (max movement
    /// below epsilon), so the app stops repainting (TREE-01).
    pub fn step(&mut self, graph: &Graph, iterations: usize) -> bool;
    /// A new snapshot: existing nodes keep their positions, new ones are
    /// seeded next to a linked neighbour (or their folder), removed ones go.
    pub fn update(&mut self, graph: &Graph);
    pub fn position(&self, id: &str) -> Option<(f64, f64)>;
    pub fn settled(&self) -> bool;
}

/// Growth replay (TREE-02).
pub struct Timeline { /* ordered birth/death events */ }
impl Timeline {
    /// Births from journal `NoteCreated`, then `created:`, then
    /// `NoteEstimated` (flagged estimated), then file birth time (flagged
    /// estimated); link births from `LinkAdded`/`LinkRemoved`.
    pub fn build(index: &VaultIndex, journal: &[Entry]) -> Timeline;
    pub fn span(&self) -> Option<(i64, i64)>;
    /// The graph as it was at `t`: a pure function of (self, t).
    pub fn at(&self, t_ms: i64) -> Graph;
}

/// Filters and local graph (TREE-03).
pub struct Filter { pub folders: Option<BTreeSet<String>>, pub sources: bool,
                    pub proposals: bool, pub orphans_only: bool }
/// `proposal_pairs` comes from the host (S2's live list) so this crate
/// does not depend on S2.
pub fn filter(g: &Graph, f: &Filter, proposal_pairs: &[(String, String)]) -> Graph;
pub fn local(g: &Graph, center: &str, depth: usize) -> Graph;
```

## Definition of done
`cargo test -p tapestry-tree --offline` with fixture vaults and journals:
1. `graph` on the nested fixture vault has the expected nodes, edges and
   clusters; Folder notes fold into folders.
2. Determinism: two `Layout`s stepped to settled on the same graph give
   bit-identical positions; `step` returns `false` once settled
   (phase 6 criterion 1).
3. `update` after adding one note and one link moves no existing node by
   more than one step's worth and places the new node near its neighbour
   (live update without a jump).
4. `Timeline::at(t)` for a fixed `t` always returns the same graph;
   scrubbing forward adds nodes and edges in journal order; estimated
   births are flagged (criterion 2).
5. `filter` and `local` return the expected subgraphs for folders,
   sources, proposals and orphans (criterion 3).
6. Performance: `graph` + settle on a 5,000-note synthetic vault in
   under 2 s release, `Timeline::at` under 20 ms.

## Slot-in (Phase 6 integration plan; not this stream)
- `apps/canvas`: a Graph destination (Cmd-K entry) that paints `Layout`
  positions with the 03-04 card/edge style; a scrubber bound to
  `Timeline::span`/`at`; filter chips; clicking a node calls
  `Space::navigate` (fly-to, SHELL-06 path); run `update` per snapshot on
  the vault worker.

## Open decisions (defaults chosen)
- Force layout (seeded, fixed steps) rather than a hierarchical tree; the
  "tree" is the growth over time, not a hierarchy.
- Deleted notes disappear at their `NoteDeleted` time in replay and come
  back at `NoteRestored`.

## Out of scope
Painting, input handling, editing anything.
