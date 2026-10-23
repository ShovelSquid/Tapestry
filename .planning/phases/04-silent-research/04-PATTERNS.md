# Phase 4: Silent research - Pattern Map

**Mapped:** 2026-10-22
**Files analyzed:** 14
**Analogs found:** 13 / 14

## File Classification

| New/Modified File | Role | Data Flow | Closest Analog | Match Quality |
|---|---|---|---|---|
| `apps/canvas/src/research_host.rs` (NEW) | service/host | event-driven (send + try_recv) | `apps/canvas/src/vault_host.rs` | exact |
| `apps/canvas/src/embed.rs` (MOD: Clone, raw(), Embed impl) | utility | transform | itself, `vector()` lines 101-109; trait `crates/embed/src/lib.rs:10-16` | exact |
| `apps/canvas/Cargo.toml` (MOD: 3 path deps) | config | - | existing path deps in same file | exact |
| `apps/canvas/src/main.rs` (MOD: move pump + research drain out of the non-hosted branch, ~1636-1695) | wiring | request-response per frame | `self.space.pump(&self.vault_host)` at 1689 | exact |
| `apps/canvas/src/space/interact.rs` (MOD: `WriteKind::Research`, keep/dismiss intents) | model | - | `WriteKind` enum lines 58-63 | exact |
| `apps/canvas/src/space/mod.rs` (MOD: settle Research, keep/dismiss, deferral, chip) | component | request-response | `on_report`/`settle` ~927-940 | exact |
| `apps/canvas/src/space/cards.rs` (MOD: source card look, footer, SOURCE_H) | component | render | existing card painter | role-match |
| `apps/canvas/src/space/edges.rs` (MOD: dashed provenance edges) | component | render | existing edge painter | role-match |
| `apps/canvas/src/space/notice.rs` (MOD: research copy) | config/copy | - | `COPY_*` consts lines 8-21 | exact |
| `apps/canvas/src/space/undo.rs` (MOD: `merge_top`) | store | CRUD | existing UndoStack push | role-match |
| `crates/vault/src/store.rs` (MOD: CR-1/CR-2 `CardKept`/`CardDismissed` return FileChanges) | service | file-I/O | `card_event` 956-966; link removal returning `FileChange` 940-954; insert_anchor path 758-786 | exact |
| `crates/vault/src/frontmatter.rs` (MOD: splice `suggested`/`prompted-by`) | utility | transform | `splice_layout` 279-345, `verify` 347-384 | exact |
| `crates/research/src/{lib,place,dismissed,worker}.rs` (MOD: `SOURCE_H=240`, ledger append/remove, status on cap change) | utility | file-I/O | own modules; `CARDS_PER_TRIGGER` export in lib.rs | exact |
| `crates/source-meta/src/lib.rs` (MOD: prompted-by `#^id` helper, escape `[[`) | utility | transform | `render`/`read` in same file | exact |
| Tests: `crates/vault/tests/store.rs` (replace `card_events_append_without_note_writes`, 946-965), `crates/research/tests/place.rs` (h 240), research_host tests module | test | - | `crates/research/tests/worker.rs:29-75` RouteHttp; `space::test_support::temp_nested_vault` (test_support.rs:68) | exact |

## Pattern Assignments

### `apps/canvas/src/research_host.rs` (host, event-driven)
**Analog:** `apps/canvas/src/vault_host.rs` (start 216, write 343-352, drain_reports 354-360)

Never-block send + drain pattern (vault_host.rs 343-360):
```rust
pub fn write(&self, cmds: Vec<VaultCmd>) -> Result<u64, SelectError> {
    let ticket = self.write_sent.fetch_add(1, Ordering::SeqCst) + 1;
    self.writes.send(WriteJob { ticket, cmds }).map_err(|_| SelectError::Stopped)?;
    Ok(ticket)
}
pub fn drain_reports(&self) -> Vec<WriteReport> {
    let mut reports = Vec::new();
    while let Ok(report) = self.reports.try_recv() { reports.push(report); }
    reports
}
```
Worker API to wrap: `crates/research/src/worker.rs` - `ResearchConfig` (24), `ResearchIn` (41), `ResearchStatus` (52), `ResearchOut` (65), `Research` (72), `start(...)` (86). Do NOT call `VaultHost::write` directly: research `CreateNote` batches must go through the Space outbox as `WriteKind::Research`, because `Space::on_report` drops unknown tickets:
```rust
let Some(sent) = self.in_flight.remove(&report.ticket) else { return; };
```
Keys: pass `tavily(key)` only if `TAVILY_API_KEY` set; `openalex(Some(key))` only if `OPENALEX_API_KEY` set.

### `apps/canvas/src/embed.rs`
Add `#[derive(Clone)]` to `Embedder` (it is just `Arc<Mutex<Status>>`, line 34-36). `raw()` copies `vector()` (101-109) minus `project`:
```rust
let model = match &*self.status.lock().unwrap() { Status::Ready(m) => m.clone(), _ => return None };
Some(model.encode_single(text))   // 256-d
```
Then `impl tapestry_embed::Embed for Embedder { fn embed(&self,t:&str)->Option<Vec<f32>> { self.raw(t) } fn dims(&self)->usize {256} }`.

### `apps/canvas/src/space/interact.rs`
Extend (lines 58-63):
```rust
pub enum WriteKind { Edit(Op), Undo(Op), Redo(Op), SaveBody { rel: String } /* + Research, Keep/Dismiss via Edit(Op::...) */ }
```
Add new `Op` variants with labels in the `Op` label match (~line 50: `Op::MoveFolder => "move folder"`), e.g. "keep source", "dismiss source".

### `crates/vault/src/store.rs` (CR-1, CR-2)
Current (956-966) returns empty Outcome:
```rust
fn card_event(&mut self, rel: String, kept: bool) -> Result<Outcome, WriteError> {
    check_rel(&rel)?;
    let event = if kept { Event::CardKept { path: rel } } else { Event::CardDismissed { path: rel } };
    let now = (self.clock)();
    self.append_event(now, event)?;
    Ok(Outcome::default())
}
```
Copy the return shape from link removal (940-954):
```rust
self.append_event(now, Event::LinkRemoved { .. })?;
Ok(Outcome { files: vec![FileChange::new(&rel, Some(&text), Some(&new))], written: vec![rel], ..Default::default() })
```
New shape per RESEARCH: `CardKept { rel, base_hash: Option<u64>, anchor: Option<KeptAnchor> }`; compute both texts before writing; prompting note first, then card; non-source note stays journal-only (keeps `tests/watch.rs:29` passing). Anchor via `blocks::insert_anchor` (blocks.rs 526-552) as in store.rs 758-786.

### `crates/vault/src/frontmatter.rs`
Copy `splice_layout` structure (279-300+): validate, match `split(text)` -> `Absent` / `Invalid` -> `SpliceError::Unparseable` / `Parsed { region, map }` collecting `(Range<usize>, String)` edits, then `verify(..., &written)`. Add `Want::Bool(false)`; refuse `KeyNotSpliceable` as splice_layout does.

### `apps/canvas/src/space/notice.rs`
Copy const style (8-21): `pub const COPY_X: &str = "...";` and `INFO_SECONDS`/`ERROR_SECONDS`; UI-SPEC copy strings go here.

### Tests
- Mock HTTP: copy `RouteHttp` from `crates/research/tests/worker.rs:29-75` (`routes: Mutex<HashMap<&'static str, Option<Result<HttpResp,String>>>>`, `None` = stall forever) to prove no frame stall.
- Temp vaults: `space::test_support::temp_nested_vault(label)` (test_support.rs:68).

## Shared Patterns
- **Non-blocking I/O:** only `send` + `try_recv` on the UI thread (vault_host.rs 343-360).
- **Every note byte through the Store**, returning `Outcome::files` so whole-file undo (space/undo.rs 1-6) works for free.
- **Outbox ticket tracking:** all writes via Space `in_flight` + `settle` (space/mod.rs ~927-940).
- **Never `cargo fmt` a crate**; sequential plans (shared Cargo.lock, space/mod.rs).

## No Analog Found
| File | Role | Reason |
|---|---|---|
| Status chip + popover widget in `space/mod.rs` | component | Closest is the Phase 3 breadcrumb title-slot widget (commit e5157e9); use UI-SPEC for geometry |

## Metadata
**Analog search scope:** apps/canvas/src, crates/vault, crates/research, crates/embed
**Pattern extraction date:** 2026-10-22
