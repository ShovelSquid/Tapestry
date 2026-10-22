# Phase 3: Canvas & graph editing - Pattern Map

**Mapped:** 2026-10-22
**Files analyzed:** 18 (6 vault modified, 8 new `space/` modules, 3 app modified, tests)
**Analogs found:** 16 / 18

All analog paths below are git-tracked source.

## File Classification

| New/Modified File | Role | Data Flow | Closest Analog | Match Quality |
|---|---|---|---|---|
| `crates/vault/src/store.rs` (+WriteBody, SetLinkDescription, Restore, Outcome.files) | service (single writer) | file-I/O, CRUD | itself: `remove_link` (555-601), `create_note` (329-351) | exact |
| `crates/vault/src/journal.rs` (+NoteDeleted/NoteRestored) | model | append-only event log | itself: `Event` enum (23-53) | exact |
| `crates/vault/src/layout.rs` (+folder_region, subfolder_slot, FolderFrames) | utility | transform (pure f64 math) | itself: `stable_point` (31-37), `place_free` (57+) | exact |
| `crates/vault/src/frontmatter.rs` (world-scale 4-decimal precision) | utility | transform | itself: `format_num` (402), `splice_layout` (279) | exact |
| `crates/vault/src/index.rs` (+NoteMeta.text, body_start; FolderMeta split world) | model | transform | itself: `NoteMeta` (81-96), `FolderMeta` (50-53) | exact |
| `crates/vault/tests/store.rs` (create_note ext, restore, write_body, set_link_description) | test | file-I/O | `remove_link_replaces_text_and_checks_fresh_span` (811+), `create_note` (373) | exact |
| `apps/canvas/src/space/mod.rs` | component (view state + show) | request-response (intents out, snapshots in) | `apps/canvas/src/ide.rs` canvas show (985-1085); `shell::workspace` (shell.rs 2655+) | role-match |
| `apps/canvas/src/space/camera.rs` | utility/state | transform | `shell::GraphCamera` (shell.rs 292-340); `ide.rs::zoom_at` (1495-1499) | role-match |
| `apps/canvas/src/space/pick.rs` | utility | transform (hit test) | `ide.rs` over_card find (985-988) | partial |
| `apps/canvas/src/space/cards.rs` | component (painter) | transform | `ide.rs` card loop + `draw_card` (1060-1085) | role-match |
| `apps/canvas/src/space/edges.rs` | component (painter) | transform | none (bezier from egui `CubicBezierShape`; see RESEARCH) | none |
| `apps/canvas/src/space/interact.rs` | state machine | event-driven -> intents | `ide.rs` drag/double-click handling (993-1019, 1069-1080) | partial |
| `apps/canvas/src/space/edit.rs` | component | request-response | `apps/canvas/src/edit.rs` / `ide.rs` buffer `{saved,text}` (1501-1515) | partial |
| `apps/canvas/src/space/undo.rs` | store | event-driven | none in app | none |
| `apps/canvas/src/vault_host.rs` (+Command::Write, reports, generation) | service (worker host) | request-response over channel | itself: `Command` (37-46), `select_root` ticket (232-245), `run_worker` loop (311-380) | exact |
| `apps/canvas/src/shell.rs` (GraphCamera/workspace removed or delegated) | component | request-response | itself: `NavigationTarget` (259-271), `GraphCamera::navigate/refresh` (296-330) | exact |
| `apps/canvas/src/main.rs` (mod space, field, call site, Cmd-Z/Esc, keep_clear) | config/wiring | event-driven | itself: `graph_camera` field (226, 340), call site (1643-1650), keep_clear (1602, 1670) | exact |
| `shell.rs` tests (SHELL-06 rewrite) | test | unit | shell.rs tests 1705-1830 | exact |

## Pattern Assignments

### `crates/vault/src/store.rs` — new VaultCmd variants

**Command enum shape** (lines 19-61): named-field variants, `#[derive(Debug, Clone, PartialEq)]`. Add:
```rust
WriteBody { rel: String, body: String, base_hash: u64 },
SetLinkDescription { rel: String, span: Range<usize>, description: String, base_hash: u64 },
Restore { files: Vec<RestoreFile> }, // all expect-hashes checked before any write
```
**Dispatch** (272-327): `match cmd { VaultCmd::X { .. } => self.x(..) }` — one private method per variant.

**Hash-guarded rewrite** (copy from `remove_link`, 562-584, 596-600):
```rust
check_rel(&rel)?;
let path = self.existing_note(&rel)?;
let text = read_text(&path, &rel)?;
if fnv1a64(text.as_bytes()) != base_hash {
    return Err(WriteError::Conflict { rel });
}
// ... build `new`
self.estimate_before_rewrite(&rel, &text)?;
self.write_atomic(&rel, &path, new.as_bytes())?;
let now = (self.clock)();
self.append_event(now, Event::...)?;
Ok(Outcome { written: vec![rel], ..Default::default() })
```
**Create path safety** (create_note 329-351): `check_existing_parent`, `create_dir_all`, `check_parent_canonical`, `symlink_metadata` match for Symlink/Exists/NotFound, `self.stamped.insert(rel)`. Reuse this for Restore of a trashed (absent) file and for moving to `<vault>/.tapestry/trash/`.

**Outcome** (63-68): add `pub files: Vec<FileChange>`; keep `Default` derive so `..Default::default()` call sites keep compiling. Each write path fills `before`/`after` (it already has `text` and `new` in hand).

**Errors** (70-98): add variants to `WriteError` plus a `Display` arm; no thiserror.

### `crates/vault/src/journal.rs`
Extend `Event` (23-53) with `NoteDeleted { path }`, `NoteRestored { path }` in the same struct-variant style as `NoteCreated`. Tagged enum, additive.

### `crates/vault/src/layout.rs`
Pure `pub fn` over `f64`/`(f64, f64)`, consts at top (3-6), determinism via `fnv1a64`/`stable_point(rel, salt)` (31-37). `folder_region(rel)` and `subfolder_slot(rel)` should hash through `stable_point` with a new salt. No glam here (Cargo.lock shared).

### `crates/vault/src/frontmatter.rs` / `index.rs`
`APP_KEYS` (15), `LayoutPatch` (217) `None` = leave alone, `splice_layout` (279) returns `Option<String>` (None = unchanged, no write). Per-key precision: branch at `format_num` (402) callers for `world-scale`. `NoteMeta` (81-96) add `text: Arc<str>` and `body_start: usize`; `FolderMeta.world: Option<(f64,f64,f64)>` (52) splits into optional `world_xy` and `world_scale`.

### `crates/vault/tests/store.rs`
Header (1-12): `mod common;`, `store_at(root)` = `Store::open(root).unwrap().with_clock(common::fixed_clock())`. Fixtures via `common::temp_vault("store-<name>")` (common/mod.rs 57). Assert style (811-850): apply, re-read with `fs::read_to_string`, compute hash with `tapestry_vault::layout::fnv1a64`, check journal with `journal::read(&root)` + `matches!(&entry.event, Event::...)`. Conflict test: mutate file externally, then `assert!(matches!(store.apply(..), Err(WriteError::Conflict { .. })))` and that bytes are unchanged.

### `apps/canvas/src/vault_host.rs`
**Command** (37-46): private enum; add `Write { ticket: u64, cmds: Vec<VaultCmd> }`. RESEARCH says unbounded channel for writes (current `COMMAND_CAPACITY = 8` sync_channel is for SelectRoot/Rescan) — either a second `mpsc::channel` or keep try_send with Busy error.
**Ticket pattern** (232-245): `self.sent.fetch_add(1, SeqCst) + 1` returned as ticket; mirror with a `write_sent` counter. Add a reports `Receiver<WriteReport>` drained by UI each frame.
**Worker loop** (320-372): add `Ok(Command::Write{..})` arm: `active.store.apply(cmd)` per command, then `refresh_and_repaint(active, &published, &ctx)` (existing helper used by Rescan arm 358-362), send report, `ctx.request_repaint()`.
**Publish** uses `publish(&published, VaultStatus::Ready, Some(snapshot))`; add `generation` to `VaultSnapshot` (26-29).
**Tests** (571-620): `temp_root(label)`, `wait_for(&host, |view| ...)` with 5s deadline, `VaultHost::start_with(root, true, Duration::from_secs(60), egui::Context::default())`.

### `apps/canvas/src/space/camera.rs`
Replace `GraphCamera` (shell.rs 292-340). Keep its API contract used by main.rs and tests: `navigate(&mut self, view, target) -> bool` (false + unchanged on stale key), `refresh(&mut self, view)` clearing focus on different `snapshot.root`, `Default`. Zoom-about-point formula to port to f64 DVec2 (ide.rs 1495-1499):
```rust
let old = self.zoom;
self.zoom = (self.zoom * factor).clamp(MIN, MAX);
self.pan -= (at - self.pan) * (self.zoom / old - 1.0);
```
(ide.rs itself stays untouched.)

### `apps/canvas/src/space/mod.rs`, `cards.rs`, `interact.rs`, `pick.rs`
Analog: Files tool canvas in `ide.rs`.
- Input (993-1019): `response.dragged()` -> pan by `drag_delta()`; `ui.input(|i| i.zoom_delta())` pinch; `smooth_scroll_delta.y` -> `zoom_at(p - rect.min, (scroll * 0.002).exp())`.
- Per-card interaction (1069-1080): `ui.interact(rect, ui.id().with(("card", &rel)), Sense::click_and_drag())`, `resp.dragged()` -> `drag_delta()/z`, `resp.drag_stopped()` for commit, `resp.double_clicked()`; cursor via `ui.ctx().set_cursor_icon(CursorIcon::Grab)`.
- Cull: `if !r.intersects(rect) { continue; }` (1061).
- Hit test (985-988): `iter().rev().find(|e| rect.contains(p))` topmost-first — generalize into `pick()` returning `Hit`.
- Panel frame (shell.rs 2658-2662): `egui::CentralPanel::default().frame(egui::Frame::NONE.fill(PAPER))`, colors `crate::INK`, `FAINT`, `PAPER` from shell.rs.
Keep `interact.rs` pure (state + inputs -> `Vec<CanvasIntent>`) so `cargo test ... space::interact` has no egui context; ide.rs mixes these, do not copy that.

### `apps/canvas/src/space/edit.rs`
Buffer pattern `Buffer { saved, text }` (ide.rs 1509-1514) for dirty tracking/autosave; save goes through `VaultCmd::WriteBody` with `base_hash = NoteMeta.hash`, never `std::fs`. `[[` popup ranks with `shell::fuzzy_rank(query, &entries)` (shell.rs 601).

### `apps/canvas/src/shell.rs`
Keep `NavigationTarget` (259-271), `navigation_target` (486), `explorer_navigation_target` (273), `ResolvedNavigation` (281-289). Remove/delegate `GraphCamera` (292+), `workspace_markers` (441), `workspace` (2655). Test fixtures to reuse (1705-1720): `VaultIndex::build(&Scan{ root, folders, notes: vec![scanned(..)], skipped, truncated })` wrapped in `VaultView { status: Ready, snapshot: Some(VaultSnapshot{ root, index: Arc::new(index) }) }`.

### `apps/canvas/src/main.rs`
- `mod space;` alphabetically in list (7-22, between `shell_input` and `swarm`).
- Field: replace `graph_camera: shell::GraphCamera` (226) / `::default()` (340) with `space: space::Space`.
- Call sites: 529 (`focus = None` on vault switch), 1644 and 1724 (`navigate(&view, target)`), 1649-1650 (`refresh` + `shell::workspace(ui, &view, &self.graph_camera)`) -> `self.space.show(ui, &view)` then `self.vault_host.write(intents)`.
- Marks: after drawing, `self.marks.keep_clear(space_rect)` like 1602/1670, since `Marks::intercept` (marks.rs 120) eats alt/anywhere presses otherwise.
- Env hooks follow `std::env::var("TAPESTRY_...")` pattern (66-90, 357-371) for `TAPESTRY_VAULT`/`TAPESTRY_GOTO`.

## Shared Patterns

### Single writer / hash guard
**Source:** `crates/vault/src/store.rs` 555-601. Every mutation: `check_rel` -> `existing_note` -> `read_text` -> fnv1a64 compare -> `estimate_before_rewrite` -> `write_atomic` -> `append_event`. Apply to WriteBody, SetLinkDescription, Restore.

### UI never blocks / never writes
**Source:** `vault_host.rs` 47-62, 232-252. `try_send`, map `TrySendError::{Full, Disconnected}` to an error enum; UI reads `view()` clones. Errors surface as strings (cf. main.rs 1630-1640 `command_error` messages).

### Errors
Hand-written enum + `Display` + `From` impls (store.rs 70-121). No anyhow/thiserror.

### Tests
Vault: integration tests in `crates/vault/tests/*.rs` with `common`. App: inline `#[cfg(test)] mod tests { use super::*; }` per module.

## No Analog Found

| File | Role | Data Flow | Reason |
|---|---|---|---|
| `apps/canvas/src/space/edges.rs` | painter | transform | No bezier edges anywhere; use RESEARCH Pattern 5 (`epaint` `CubicBezierShape`, `sample(0.5)` label) |
| `apps/canvas/src/space/undo.rs` | store | event-driven | No undo stack in app; use RESEARCH Pattern 8 (UndoEntry from Outcome.files + Restore) |
| f64 frame re-parenting (camera.rs) | utility | transform | Only f32 clamp zoom exists; use RESEARCH Pattern 1 |

## Metadata

**Analog search scope:** `crates/vault/src`, `crates/vault/tests`, `apps/canvas/src`
**Files scanned:** 14
**Pattern extraction date:** 2026-10-22
