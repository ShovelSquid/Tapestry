# Phase 3: Canvas & graph editing - Research

**Researched:** 2026-10-22
**Domain:** Custom infinite-canvas editor in egui 0.36.2 (painter cards, f64 nested camera, line-anchored edges) over the `crates/vault` single-writer Store
**Confidence:** HIGH on code seams and egui behavior (read from the repo and the egui 0.36.2 registry source this session); MEDIUM on design constants (thresholds, cell sizes, quantization step), which the spike plan must confirm.

<user_constraints>
## User Constraints (from CONTEXT.md)

### Locked Decisions
(CONTEXT.md has no `## Decisions` list of its own; discuss was skipped. Its `<decisions>` block, verbatim:)

#### Claude's Discretion
All implementation choices are at Claude's discretion — discuss phase was skipped per user setting. Use ROADMAP phase goal, success criteria, planning notes, and codebase conventions to guide decisions.

#### Carried-forward decisions (already locked elsewhere)
- PROJECT.md Key Decisions D-01..D-11 stay locked.
- Folder world position uses `world-x`, `world-y`, `world-scale` in `Folder/Folder.md` (HUMAN-QUESTIONS #2); cards use `x/y/w/h`.
- Moving notes between folders is deferred past this milestone (HUMAN-QUESTIONS #9); cards move freely within their own graph.
- Vault reads/writes go through the egui-free `crates/vault` Store (single writer, hash classification); the app consumes immutable snapshots from the vault_host worker (Phase 2 decisions in STATE.md).
- Phase 2's `GraphCamera` / `workspace()` in `apps/canvas/src/shell.rs` is a read-only stub; Phase 3 replaces it with the spike-designed camera and must keep explorer/palette selection (SHELL-06, `NavigationTarget`) driving the new camera.
- Unattended run: no blocking-human checkpoints; native visual checks go to `.context/HUMAN-QUESTIONS.md`.

### Claude's Discretion
All implementation choices (see above). ROADMAP planning notes that act as constraints:
- Open with a camera/coordinate spike before any card UI: per-folder f64 frames, hysteresis on re-parenting, painter-based cards with font size scaled by zoom, LOD, galley cache, and a check of egui text/IME/hit-test under transforms and galley line y.
- Internal order: canvas core (camera, cards, edit, undo), then connections, then folder regions and nested sub-worlds.
- Do not use `egui::Scene` (text blurs on zoom).
- Marks do not follow pan/zoom: disable draw-anywhere on the canvas or document it.

### Deferred Ideas (OUT OF SCOPE)
None — discuss phase skipped. (From REQUIREMENTS v2 and HUMAN-QUESTIONS, also out of scope here: moving notes between folders with link rewriting (V2-02), rendered markdown previews in cards (V2-03), renaming notes.)
</user_constraints>

<phase_requirements>
## Phase Requirements

| ID | Description | Research Support |
|----|-------------|------------------|
| CANV-01 | Pan and zoom smoothly; text crisp at every zoom | Painter cards, font size re-laid out per zoom with quantized sizes (Pattern 3); f64 transforms cast to f32 only in screen space (Pattern 1); no `egui::Scene` |
| CANV-02 | Double-click empty canvas creates a `.md` in that folder | `pick()` returns `Empty{folder, local}` at any depth (Pattern 2); `VaultCmd::CreateNote` with a pre-spliced `x/y` frontmatter body (Code Examples) |
| CANV-03 | Move/resize; layout written on release, never per frame | Interaction state machine emits `SetLayout` only on release, with the transient overlay (Pattern 5); Store already skips no-op layout writes (`splice_layout` returns `Ok(None)`) |
| CANV-04 | Edit a note's text inside its card | One screen-space `TextEdit` for the edited card (Pattern 6); a new `VaultCmd::WriteBody` with a base-hash check |
| CANV-05 | Drag from a line to another note (any folder), type a description → `[[Note#^id\|description]]` | Line ports from the galley row y (Pattern 4); drop target from `pick()` across all folders; existing `VaultCmd::AddLink` (target_line → `#^id`); `[[` autocomplete through `VaultIndex::build_link` |
| CANV-06 | Curves from source line to target card with label; edit/remove | Cubic bezier from line y to card edge, label at `sample(0.5)`; new `VaultCmd::SetLinkDescription`; existing `VaultCmd::RemoveLink` (keeps text) |
| CANV-07 | Top-level folder regions from a stable hash; moving writes `world-x/world-y` | `layout::fnv1a64`/`stable_point` exist; add `folder_region()`; `VaultCmd::SetFolderWorld` exists. Two bugs to fix first: the `world-scale` rounding and `FolderMeta.world` all-or-nothing (Pitfalls 1 and 2) |
| CANV-08 | Subfolders as smaller graphs; zoom-to-fill without jitter at any depth | Folder frame chain to the root in f64, camera re-parenting with enter/exit hysteresis, drawing from the root with culling (Patterns 1 and 7) |
| CANV-09 | Undo/redo for create, move, resize, connect, edit description, remove | Undo from Store-reported before/after file texts plus a hash-guarded `VaultCmd::Restore` (Pattern 8) |
</phase_requirements>

## Project Constraints (from CLAUDE.md)

From `./.claude/CLAUDE.md`, `AGENTS.md`, PROJECT.md Constraints, and the brief. These carry the weight of locked decisions:

- **Autonomous run:** no `blocking-human` or human-verify checkpoints. Visual and feel checks go to `.context/HUMAN-QUESTIONS.md`.
- **Shared worktree:** check `git status --short` before editing. Use `tools/claims/claim` for shared files and never release another session's claim. Commit only your own paths with pathspec commits, and verify with `git show --stat HEAD`. Never `git add -A/./-u`, `git stash`, `git reset --hard`, `git clean`. Never push.
- `cargo build`/`cargo test` for `tapestry-canvas` and `tapestry-canvas-app` must pass after every plan. Add `tapestry-vault`, because Phase 3 edits it.
- Keep `main.rs` edits small and additive. It is a hot shared file. Isolate the canvas in its own module.
- Never rename `Tab` variants (mark pane keys are `format!("{tab:?}")`).
- Never commit `world/notes/*` or `world/vault/*` files you didn't create.
- Network and file IO never block the UI thread. Frontmatter is written on drag/resize end, never per frame.
- Follow plan dependencies. `parallelization: false` in config, so execute sequentially (shared `apps/canvas` and `crates/vault`).

## Summary

Phase 3 replaces the read-only `GraphCamera` stub (`apps/canvas/src/shell.rs:291-366`) with a real editor: a custom pan/zoom camera, painter-drawn note cards, a single screen-space `TextEdit` for the card being edited, line-anchored bezier edges, folder regions, and nested sub-worlds. The vault crate already has most of the write commands this needs: `CreateNote`, `SetLayout`, `SetFolderWorld`, `InsertAnchor`, `AddLink` and `RemoveLink` (`crates/vault/src/store.rs:20-60`). It also has the shared link builder (`links::build_link`, `VaultIndex::build_link`) and the stable hash (`layout::fnv1a64`, `stable_point`).

Five gaps must close before the UI can work:

1. **The app has no write path.** `vault_host::Command` has only `SelectRoot`, `Rescan` and a test `Panic`.
2. **Own writes publish no snapshot.** The watcher classifies the app's own writes as `OwnEcho`, so nothing refreshes after a write.
3. **The index carries no note text.** `NoteMeta` has no body, so cards cannot show or edit text.
4. **There are no commands for editing a body, editing a description, deleting or restoring** (needed for edit and undo).
5. **Two nested-world bugs in Phase 1 code:**
   - `format_num` rounds every app key to one decimal, so `world-scale: 0.25` is written as `0.3`.
   - `FolderMeta.world` is `None` unless all three `world-*` keys are present.

The precision analysis is clear. Store each folder's frame as `(offset, scale)` relative to the root in f64. Compute `(point_root - camera_center_root) * px_per_root` in f64, and cast to f32 only the final screen-relative value. Then jitter is far below one pixel at depth 3, even with regions 10^6 units from the origin. A naive f32 path jitters up to 2 px at depth 3 at offset 10^6 (computed below). Camera re-parenting is therefore needed for bounded zoom numbers, breadcrumb and "this folder is the canvas" semantics, not for precision. Draw the whole tree from the root with culling, so entering a child never removes visible content. That leaves no flicker to hide.

egui 0.36.2 facts that shape the design, all verified in registry source:

- `Scene` blurs text when zoomed in.
- Each distinct font size rasterizes its own glyphs. The atlas is rebuilt, flushing all galleys, when it is more than 80% full. So quantize sizes.
- Galleys are cached by egui per frame.
- `Galley::pos_from_cursor(CCursor)` gives row y for line anchors.
- `TextEdit` IME output already maps through layer transforms. That point is moot, because we use none.
- An unregistered `FontFamily::Name("title")` panics, which matters for headless tests.

**Primary recommendation:** Build `apps/canvas/src/space/` (camera, frames, pick, cards, edges, interaction, undo) as pure, unit-testable state over a `VaultView`, with egui only as glue. Extend `crates/vault` with `folder_region`/`subfolder_slot`, note text in the index, per-key number precision, and the `WriteBody`/`SetLinkDescription`/`Restore` commands. Add an unbounded write channel and post-write snapshot publish to `vault_host`. The spike plan proves the camera, `pick()` and galley-line-y numerically before any card UI.

## Architectural Responsibility Map

| Capability | Primary Tier | Secondary Tier | Rationale |
|------------|-------------|----------------|-----------|
| Folder region hash, subfolder slot, folder→root frame chain | `crates/vault::layout` (pure core) | space (consumes) | Deterministic, headless-testable, reused by Phase 4 placement and Phase 6 |
| Note text in snapshot, per-key number format, `FolderMeta` world parsing | `crates/vault::index` / `frontmatter` | — | The read model belongs to the vault crate |
| All file mutations (create, layout, body, links, restore/trash) | `crates/vault::store` (single writer) | — | Locked: one serialized writer, hash classification, journal |
| Applying writes, publishing post-write snapshots, write results | `apps/canvas/src/vault_host.rs` (worker thread) | — | Locked: UI never touches disk; worker owns Store |
| Camera, pick, LOD, card/edge painting, gestures, undo stack | `apps/canvas/src/space/` (UI view) | `shell.rs` (navigation targets) | Per-view UI state; emits intents, never writes files |
| Wiring, Esc/Cmd-Z routing, marks keep-clear, screenshot env | `apps/canvas/src/main.rs` (host) | `shell_input.rs` | Keep edits small; the host executes intents |

## Standard Stack

### Core (all already in the workspace; no new dependencies)

| Library | Version | Purpose | Why Standard |
|---------|---------|---------|--------------|
| eframe / egui / epaint | 0.36.2 [VERIFIED: Cargo.lock] | Painter, `TextEdit`, galleys, input | Locked stack; the app is built on it |
| glam | 0.34.1, `f64` feature on via `default → all-types → float-types → f64` [VERIFIED: `cargo tree -e features` + glam Cargo.toml] | `DVec2` for camera math in `apps/canvas` | Already a dependency of `tapestry-canvas-app`; no Cargo change |
| tapestry-vault | path crate | Store, index, links, blocks, layout, journal | Locked single writer |

**No new crates.** `crates/vault` keeps plain `f64`/`(f64, f64)` for frame math, the way `layout.rs` does today. Do not add glam to the vault crate: that would touch `Cargo.lock`, which is shared. The camera with `DVec2` lives in `apps/canvas`.

**Do not use:** `egui::Scene` (blurs text when zoomed in: `egui-0.36.2/src/containers/scene.rs:104-110`, "Note that text rendering becomes blurry when you zoom in"), `egui_graphs`, `egui_commonmark` (needs egui 0.37), or `Context::set_transform_layer` for cards.

**Installation:** none.

## Package Legitimacy Audit

No external packages are installed in this phase. Every library is already in `Cargo.lock`. The legitimacy gate is not applicable.

**Packages removed due to [SLOP] verdict:** none
**Packages flagged as suspicious [SUS]:** none

## Architecture Patterns

### System Architecture Diagram

```
 mouse / wheel / pinch / keys (raw_input_hook: shell chords + marks intercept first)
        │
        ▼
 main.rs ui()  ── Destination::Graph ──►  space::Space::show(ui, &view)  (one canvas Response, Sense::click_and_drag)
        │                                       │
        │                       ┌───────────────┼──────────────────────────────┐
        │                       ▼               ▼                              ▼
        │               Camera (f64)      pick(screen) -> Hit           Interaction state machine
        │          focus folder, center,   walks the same visible        Idle / Pan / MoveCard / Resize /
        │          zoom; re-parent with    list in reverse draw order    LinkDrag / Describe / EditText /
        │          enter/exit hysteresis   (cards, ports, edges,         MoveFolder
        │                       │          labels, frames, Empty{folder})        │
        │                       ▼               ▲                              │ on release/commit only
        │           Frames: folder → root (offset, scale)                       ▼
        │           from vault::layout + FolderMeta              Vec<CanvasIntent> (+ transient overlay)
        │                       │                                              │
        │                       ▼                                              ▼
        │       draw: frames → edges → cards (LOD, quantized fonts)   main.rs: vault_host.write(batch)
        │             → line ports → labels → edit TextEdit (top)              │ unbounded channel
        │                                                                      ▼
        │                                                  vault worker: Store::apply(cmds) ─► atomic write
        │                                                     + journal ─► Outcome{files: before/after}
        │                                                     ─► rebuild snapshot (generation+1) ─► publish
        │                                                     ─► WriteReport{ticket, outcome|error}
        ▼                                                                      │
 view = vault_host.view() (Arc<VaultIndex> + texts)  ◄─────────────────────────┘
 reports drained each frame → clear overlay, push UndoEntry, or show error
 explorer / Cmd-K NavigationTarget ─► space.navigate(target) (fly-to)
```

### Recommended Project Structure

```
crates/vault/src/
├── layout.rs        # + folder_region(), subfolder_slot(), FolderFrames (folder→root offset/scale), constants
├── frontmatter.rs   # + per-key precision: world-scale keeps 4 decimals
├── index.rs         # + NoteMeta.text (Arc<str>) + body_start; FolderMeta world_xy/world_scale separately optional
├── store.rs         # + WriteBody, SetLinkDescription, Restore(trash); Outcome.files (before/after)
└── journal.rs       # + NoteDeleted / NoteRestored variants (tagged enum: additive, old readers skip)
apps/canvas/src/
├── space/
│   ├── mod.rs       # Space state, show(), intents, reports, navigate()
│   ├── camera.rs    # Camera{focus, center: DVec2, zoom}, to_screen/from_screen, zoom_at, reparent, fly-to
│   ├── pick.rs      # Hit enum, pick(), visible list (shared by hover/click/drag/drop/double-click)
│   ├── cards.rs     # LOD, quantized font, body galley, line rows, card chrome
│   ├── edges.rs     # line-anchored bezier, label, hit test, culling
│   ├── interact.rs  # pure gesture state machine → CanvasIntent
│   ├── edit.rs      # in-card TextEdit, autosave, `[[` autocomplete popup
│   └── undo.rs      # UndoEntry stack, redo, conflict handling
├── vault_host.rs    # + Command::Write, reports channel, post-write publish, generation
├── shell.rs         # NavigationTarget stays; GraphCamera/workspace() removed or delegated to space
└── main.rs          # mod space; field; call site; Cmd-Z/Esc routing; marks keep_clear; TAPESTRY_VAULT/GOTO
```

Name the module `space`, not `canvas`. `Tab::Canvas` and `fn canvas` are the particle sim (ARCHITECTURE.md §2 naming warning).

### Pattern 1: Per-folder frames in f64, camera re-parenting for bounded numbers

**What:** Each folder `F` has a frame to the root: `root = F.offset + F.scale * local` (f64).
- **Root `""`:** offset 0, scale 1.
- **Top-level folder:** offset from `world-x/world-y` if set, else `folder_region(rel)`; scale from `world-scale` if set, else 1.
- **Subfolder:** offset `= parent.offset + parent.scale * slot`, where slot is `world-x/world-y` if set, else `subfolder_slot(rel)`; scale `= parent.scale * (world-scale or SUB_SCALE)`.

The camera is `{focus: String, center: DVec2 (focus-local), zoom: f64 (px per focus-local unit)}`. A point in folder `G` maps to screen as `canvas.center + ((G.offset + G.scale*p) - (F.offset + F.scale*center)) * (zoom / F.scale)`. All of that is f64, and only the final delta is cast to f32.

**Why it is enough:** With f64, the root offsets (up to about 10^5) times the eps 2^-52 times px_per_root (up to about 512 at depth 3) give an error of about 10^-8 px. The naive f32 alternative is computed here: f32 ulp at offset 10^6 is 0.0625 units. At depth 3 (scale 1/64) a 2000-unit folder fills 1000 px at zoom ≈ 32 px per root unit, so the jitter is about 2.0 px. At offset 10^5 it is 0.25 px. [VERIFIED: computed in this session from the f32 bit layout]

**Re-parenting:**
- `reparent(to)` sets `center' = (F.offset + F.scale*center - G.offset)/G.scale` and `zoom' = zoom / F.scale * G.scale`, so screen output is unchanged. Test: every card's screen rect is identical within 1e-6 px before and after.
- **Enter:** the deepest child frame of the focus that contains the canvas centre and whose `fill = min(frame_w/canvas_w, frame_h/canvas_h) ≥ ENTER_FILL (0.85)`.
- **Exit:** to the parent when the focus frame's `fill < EXIT_FILL (0.55)`.
- Clamp zoom in focus-local units to `[0.02 (root only), 8.0]`. Zooming out in a child re-parents before it hits a minimum.

[ASSUMED: thresholds and clamps are design numbers for the spike to tune]

**Draw from the root every frame** with culling: a subtree is skipped when its frame's screen rect misses the viewport or is smaller than about 4 px. "Fills the screen as a full canvas" then happens naturally. Focus only decides the breadcrumb, where Esc/zoom-out go, and the zoom clamp, so the switch shows no visual change and no flicker.

### Pattern 2: One `pick(screen_pos) -> Hit` for everything

```rust
pub enum Hit {
    Card { rel: String, part: CardPart },          // CardPart: Title | Body { line: Option<usize> } | Resize | Port { line: usize }
    EdgeLabel { link: usize }, Edge { link: usize }, // index into VaultIndex.links
    FolderHeader { folder: String }, FolderBody { folder: String, local: DVec2 },
    Empty { folder: String, local: DVec2 },          // deepest folder frame under the point, else root ""
}
```

The draw pass records a `Vec<Drawn { rect: egui::Rect, z, hit }>` in draw order. `pick` walks it in reverse. Hover, click, drag start, double-click, link-drop target and context menu all call it. Use one `ui.interact(canvas, id, Sense::click_and_drag())` for the whole canvas, not one widget per card. Grab offsets are stored in the card's folder-local units and re-mapped through `from_screen` each frame (Pitfall 14 in PITFALLS.md).

**Draw order:**
1. Frames (folder background)
2. Edges
3. Cards, with each subfolder frame treated as one item in its parent's z-list, contents recursing inside it
4. Ports and labels
5. The editing `TextEdit`, drawn last so egui gives it the pointer

### Pattern 3: Painter cards with quantized font size, LOD, galley reuse

- **Font size:** effective size `s = base_pt * px_per_local(card's folder)`. Quantize geometrically to `q = 2^(round(12*log2(s))/12)`, about 6% steps, and clamp to `[4, 128]`. egui keys glyphs by exact pixel scale (`epaint-0.36.2/src/text/font.rs:188` hashes `px_scale_factor.to_bits()`). It rebuilds the whole atlas and galley cache when the atlas is more than 80% full (`epaint-0.36.2/src/text/fonts.rs:728-740`, `let font_atlas_almost_full = self.fonts.atlas.fill_ratio() > 0.8;`). Continuous sizes would churn the atlas. [VERIFIED: epaint source]
- **Stable wrapping:** lay out with wrap width `= card_inner_w_local * q / base_pt`. Line breaks are then identical at every zoom, and line anchors do not jump when wrapping changes. [ASSUMED: design choice]
- **LOD by card screen height:** under 8 px, a filled rect only. Under 40 px, title only, with no body galley. Otherwise title plus body clipped to the card (`painter.with_clip_rect`). Cap displayed body characters (for example the first 4000) unless editing, because notes may be up to 5 MB (`scan.rs` `MAX_NOTE_BYTES = 5 * 1024 * 1024`).
- **Galley reuse:** egui caches galleys per frame and evicts unused ones (`fonts.rs` GalleyCache `last_used = self.generation`). Calling `painter.layout_job(job)` each frame for unchanged text is a hash lookup. Keep a canvas-side `HashMap<(rel, note_hash, q_bits, wrap_bits), Arc<Galley>>` only if profiling shows the per-frame job hash matters. Invalidate on `pixels_per_point` change.
- **Text styling:** show raw markdown, since rendered previews are deferred (V2-03). Use `LayoutJob` sections to tint link spans (`links::parse` spans) in `LINK` blue and `^id` anchors in `FAINT`. The text stays byte-identical, so line mapping is exact.

### Pattern 4: Line y from the galley (line-anchored edges and ports)

The displayed body is `text[body_start..]`. A file line `L` begins at byte `blocks::line_starts(text)[L]`. Its char index in the galley is `text[body_start..line_start].chars().count()`. Then `galley.pos_from_cursor(CCursor::new(char_idx))` returns a zero-width rect with that row's `min.y/max.y` (`epaint-0.36.2/src/text/text_layout_types.rs:1160-1172`). A `\n` always starts a new `PlacedRow` (`text_layout_types.rs:792-797`), so wrapped lines are handled. Under LOD (no body galley), fall back to the card's title row or right edge. [VERIFIED: epaint source]

### Pattern 5: Gesture state machine; write on release with a transient overlay

`interact.rs` is pure: `on_press(hit, pos, t)`, `on_move(pos)`, `on_release(pos)`, `on_double_click(hit)`, `on_key(..)`. It returns `Vec<CanvasIntent>` (`Create`, `SetRect`, `SetFolderWorld`, `AddLink`, `SetDescription`, `RemoveLink`, `WriteBody`, `Undo`, `Redo`).

- **During a drag:** only `Space.overlay: HashMap<rel, Rect>` changes.
- **On release:** emit `SetRect` only if the rect changed after `format_num` rounding. Keep the overlay until a snapshot shows the new values or a `WriteReport` error arrives; on error the card snaps back and shows the message.
- **Tests:** the write-count test drives this machine directly (and one headless-egui pass). Assert zero intents per move frame, exactly one on release, and zero for a press/release without movement or a drag that returns to the start.

### Pattern 6: In-card editing with one `TextEdit`

- **Entering edit mode:** double-clicking a card body. If the quantized body size is below about 9 pt, first fly the camera so the card is readable.
- **Placement:** put a `TextEdit::multiline` over the card's body rect in screen space with `.font(FontId::proportional(q))`, `.frame(Frame::NONE)`, `.id(stable id per rel)`, `.desired_width(body_w)`. Wrap it in a child `Ui` with a clip rect, the way `ide.rs`/`notes.rs` do. Run `crate::edit::keys(ui, id, &mut text, None)` before it (`apps/canvas/src/edit.rs:13`).
- **IME:** the cursor and IME rect come out in screen coordinates (`egui-0.36.2/src/widgets/text_edit/builder.rs:945-960` multiplies by `layer_transform_to_global`, identity here). [VERIFIED: egui source]
- **What is edited:** the body only, `text[body_start..]`. Frontmatter is never in the buffer.
- **Saving:** autosave 0.4 s after the last keystroke (the `notes.rs` `AUTOSAVE = 0.4` rule) and on blur, through `VaultCmd::WriteBody { rel, body, base_hash }`. The Store splices `text[..body_start] + body`, refuses on a hash mismatch (`Conflict`), and journals link deltas.
- **External changes while editing:** if the snapshot changes externally while the buffer is dirty, keep the buffer and show "changed outside Tapestry". Take disk content only when clean (the `notes.rs:99-106` rule).
- **`[[` autocomplete:** when the text before the cursor matches `[[query` with no `]]`, open an `egui::Area` popup at `galley_pos + galley.pos_from_cursor(cursor)` from `TextEditOutput` (`output.rs:6-24`).
  1. Rank notes with the existing `shell::fuzzy_rank`.
  2. The user picks a note.
  3. A description field (required) appears.
  4. Enter replaces `[[query` with `snapshot.index.build_link(target_rel, None, &desc, in_table)`.
  5. Restore the cursor with the `edit.rs:70-77` `TextEditState` pattern.
- **Popup keys:** Up/Down/Enter/Esc must be removed from `i.events` before the `TextEdit` draws, the same retain pattern as `edit::keys`.

### Pattern 7: Folder regions and subfolder slots (deterministic, never from sibling cards)

- **`folder_region(rel)`:**
  - Take `stable_point(rel, salt)` (FNV-1a over the normalized relative path plus salt; `layout.rs:30-36`) and map it to a cell in a `LATTICE×LATTICE` grid of `REGION_CELL` units centred on the origin, excluding the centre cell (root notes live there).
  - On collision, rehash with `salt+1`. Process top-level folders in sorted-path order.
  - Golden-test fixed paths, so results are the same across runs and machines. Never use `DefaultHasher`.
  - [ASSUMED: LATTICE=16, REGION_CELL=6000 as starting values]
- **`subfolder_slot(rel)`:** a hash-chosen cell in a reserved band of the parent's local space, outside the computed-card spiral. `place_free` rings cards around (0,0), so the band at |y| ≥ 2000 stays empty for fewer than about 150 cards.
  - It depends only on the path, never on current card positions, which would make subfolders jump.
  - A user drag persists it via `SetFolderWorld`.
  - [ASSUMED: band geometry]
- **Folder frame rect** (parent-local) `= slot + scale * bounds(child cards ∪ child subfolder frames)` plus padding. An empty folder gets a default size.
- **`Folder/Folder.md`** is the frame's header note (title from the folder name). Exclude it from the card set, but keep it in link resolution. This resolves PITFALLS #5: `x/y` mean "card in my folder", `world-*` mean "my folder in its parent".
- **Moving a region:** drag the frame header, then on release `SetFolderWorld{folder, x, y, scale}`, where x/y are in the parent's local units and scale is the per-level scale.

### Pattern 8: Undo/redo from Store-reported file changes

Extend `Outcome` with `files: Vec<FileChange { rel, before: Option<String>, after: Option<String> }>`. `None` means absent. The worker fills it for every write. An `UndoEntry { label, files }` is pushed when the `WriteReport` for that ticket arrives.

- **Undo:** send `VaultCmd::Restore { rel, expect_hash: hash(after) or Absent, text: before }` for every file. The Store checks all expected hashes before writing any of them, then restores the bytes or moves the file to `<vault>/.tapestry/trash/` when `before` is `None` (undo of create).
- **Redo:** the mirror image.
- **Journal:** the Store journals the link delta and `NoteDeleted`/`NoteCreated` for restores, so Phase 6 replay stays truthful.
- **Conflict:** any file changed since, for example edited in Obsidian, gives `Conflict`. The entry is dropped and a "changed since — can't undo" note shows.
- **Lifetime:** stack capped (for example 100) and cleared on vault switch.
- **Coverage:** create, move, resize, connect (source line plus the target anchor file), edit description, remove link, and move folder (which may have created `Folder.md`). Card body text edits use the `TextEdit`'s own undo, not this stack.

### Anti-Patterns to Avoid

- **`egui::Scene`, `set_transform_layer`, or scaling meshes:** blurry text, and no hook for LOD or re-parenting.
- **One global f32 world:** jitter at depth (computed above).
- **Per-card `ui.interact` widgets for hit testing:** hit order drifts from draw order and LOD geometry. Use one `pick()`.
- **Writing from `space`:** views emit intents; only the worker's Store writes.
- **Placing subfolders or new cards by "where cards are now" each frame:** positions jump. Use path-hash slots, and memoize computed card placements per session (see Pitfall 4).
- **Stub semantics carried over:** Phase 2's `GraphCamera::zoom()` used `world-scale` as camera zoom, and `folder_world_centers` used a descendant centroid (`shell.rs:345-354, 388-429`). In Phase 3, `world-scale` is the folder's scale in its parent. Rewrite those `camera_*` tests deliberately, keeping SHELL-06 coverage: the selected note or folder lands at `canvas.center()`. Do not just delete them.

## Don't Hand-Roll

| Problem | Don't Build | Use Instead | Why |
|---------|-------------|-------------|-----|
| Link text | string formatting of `[[...]]` | `VaultIndex::build_link` / `links::build_link` + `links::validate_description` | Shortest-unique path, `\|` in tables, forbidden tokens (LINK-03 locked) |
| Block anchors on the target | custom `^id` writer | `VaultCmd::AddLink { target_line: Some(l) }` (calls `blocks::insert_anchor`) | Obsidian rules per block kind, id reuse |
| Link parsing for edges/remove | regex | `links::parse` / `LinkRec` in the index | Code fences, escaped pipes, spans |
| Frontmatter edits | YAML re-serialization | `frontmatter::splice_layout` / Store commands | Byte-preserving, verified splice |
| Fuzzy note search for `[[` | new matcher | `shell::fuzzy_rank` (already used by Cmd-K) | One ranking behavior app-wide |
| Galley caching | own text layout | egui `Painter::layout_job` (per-frame cache) | Already cached and evicted |
| Text editing, IME, cursor | custom editor | `egui::TextEdit` + `crate::edit::keys` | IME, selection and undo come built in |
| Bezier hit/label | own curve math | `epaint::CubicBezierShape::{sample, logical_bounding_rect}` | Verified in epaint `bezier_shape.rs:30-90, 278` |
| Atomic writes / conflict detection | `std::fs::write` in UI | `Store::apply` with `base_hash` | Locked single writer, own-write suppression |

**Key insight:** Phase 1 already built the hard text-surgery parts. Phase 3's risk is in coordinate math and interaction state, and that is where the tests must concentrate.

## Common Pitfalls

### Pitfall 1: `world-scale` is rounded to one decimal (existing bug)
**What goes wrong:** `format_num` rounds every app key to one decimal: `let r = (v * 10.0).round() / 10.0;` (`crates/vault/src/frontmatter.rs:401-407`). `splice_layout` and `verify` use it for all keys (`frontmatter.rs:302, 324-327, 357`). A subfolder at scale 0.25 is written as `world-scale: 0.3`, and the sub-world visibly grows on its first move. 0.05 becomes 0.1, and 1/64 becomes 0. [VERIFIED: frontmatter.rs read this session]
**How to avoid:** Per-key precision. `world-scale` keeps up to 4 decimals (or 6 significant digits); `x/y/w/h/world-x/world-y` keep 1. Apply it in `splice_layout`'s no-op comparison and in `verify`. Add a store test that writes 0.25 and 0.015625.

### Pitfall 2: `FolderMeta.world` is all-or-nothing
**What goes wrong:** `index.rs:213-214`: `.and_then(|n| Some((n.layout.world_x?, n.layout.world_y?, n.layout.world_scale?)))`. A `Folder.md` with only `world-x/world-y` is ignored entirely. [VERIFIED: index.rs read this session]
**How to avoid:** Parse `world_xy: Option<(f64,f64)>` and `world_scale: Option<f64>` separately, with the default scale by depth. Keep the existing `world` field or migrate its two callers in `shell.rs`.

### Pitfall 3: Own writes never refresh the snapshot
**What goes wrong:**
- The worker refreshes only on `Change::External | Removed` (`vault_host.rs:296-298`).
- The Store records every write as an own write, so the watcher's echo classifies as `OwnEcho`.
- There is no write command at all (`Command` is `SelectRoot`, `Rescan`, test `Panic`; `vault_host.rs:37-46`).

After a write, the canvas would keep the old snapshot until the 60 s fallback rescan.
**How to avoid:** Add `Command::Write { ticket, cmds: Vec<VaultCmd> }` on a separate unbounded `mpsc::channel`. Today's `COMMAND_CAPACITY = 8` `sync_channel` drops on `Full` (`vault_host.rs:15`), and a lost layout write is data loss. The worker then:
1. Applies the batch.
2. Rebuilds and publishes the snapshot once per drained batch, setting `index.generation` (today it is always 0; `generation` is never assigned).
3. Sends `WriteReport { ticket, result }` on a reports channel the UI drains each frame. Call `ctx.request_repaint()`.

### Pitfall 4: Computed placements reshuffle when one card is placed
**What goes wrong:** `VaultIndex::build` recomputes `placed` for unpositioned notes on every build with `place_free` around (0,0), avoiding positioned rects (`index.rs:222-240`; the comment at `index.rs:88` says "Phase 3 should cache this for the session"). Creating or moving one card can make other unpositioned cards jump.
**How to avoid:** `Space` memoizes the first-seen computed rect per `rel` for the session (cleared on vault switch, dropped once the note becomes positioned). Never write computed placements (VAULT-03).

### Pitfall 5: Undo of create or connect without a delete/restore command
**What goes wrong:** The Store has no delete and no way to remove keys. `LayoutPatch` `None` means "leave alone" (`frontmatter.rs:215-225`). So "undo move" of a never-positioned card cannot restore the absent `x/y`, and "undo create" cannot remove the file.
**How to avoid:** Restore whole-file bytes captured by the Store (Pattern 8). Trash, never unlink: `.tapestry/` is ignored by the scan because it starts with `.` (`scan.rs:69-70`).

### Pitfall 6: Links inserted by typing or undo skip the journal
**What goes wrong:** Only `AddLink`/`RemoveLink` append `LinkAdded`/`LinkRemoved`. A `[[` autocomplete insertion saved via a body write, or an undo restore, would change links without a journal event, so Phase 6 replay is wrong (VAULT-05).
**How to avoid:** `WriteBody` and `Restore` diff `links::parse(before)` against `links::parse(after)` and journal the delta.

### Pitfall 7: The headless test panics on the title font
**What goes wrong:** `ide.rs` uses `FontFamily::Name("title")`. epaint panics when a family is not registered: `panic!("FontFamily::{family:?} is not bound to any fonts")` (`epaint-0.36.2/src/text/fonts.rs:1021-1026`). A bare `egui::Context::default()` in tests has no "title" family. [VERIFIED: epaint source]
**How to avoid:** Card painting uses `FontFamily::Proportional`, or the tests call `crate::install_fonts(&ctx)` (a private fn in `main.rs`, visible to child modules). Clear `output.textures_delta` before drop, as the existing helper does (`shell.rs:2028-2037`).

### Pitfall 8: Marks steal Option-drag and "draw anywhere" presses on the canvas
**What goes wrong:** `Marks::intercept` removes any primary press with `modifiers.alt || self.anywhere` unless it is inside a `keep_clear` rect (`marks.rs:136-147, 189-196`). Marks are stored as offsets from a pane's top-left (`marks.rs:36-43`), so they would not follow pan/zoom.
**How to avoid:** Each frame on `Destination::Graph`, call `self.marks.keep_clear(canvas_rect)`. This disables draw-anywhere and Option-marks over the canvas; they still work over hosted tools. Document it in the SUMMARY and in HUMAN-QUESTIONS. Do not design canvas gestures around Alt.

### Pitfall 9: Cmd-Z on the graph undoes marks
**What goes wrong:** `keyboard()` sends Cmd-Z to `self.marks.undo()` on every non-simulation destination when the keyboard is free (`main.rs:533-541`).
**How to avoid:** On `Destination::Graph` with the keyboard free:
- Cmd-Z goes to `space.undo()`.
- Cmd-Shift-Z goes to `space.redo()` (check `!shift` for undo).
- Delete/Backspace with a selected edge goes to `RemoveLink`.

When the card's `TextEdit` has focus, `egui_wants_keyboard_input()` is true, so `owner_claims_keyboard` routes the key to the `TextEdit`'s own undo (`main.rs:481-489`).

### Pitfall 10: Link gesture from a card with unsaved edits
**What goes wrong:** `AddLink` checks `base_hash` against fresh bytes (`store.rs:473-475`). Unsaved buffer text is not on disk, so the line numbers differ and the write gives `Conflict` or the wrong line.
**How to avoid:** Flush autosave and wait for its report before starting a link drag from the edited card, or disable ports on the card being edited and use `[[` there.

### Pitfall 11: Drop on a target card's title vs a body line
**What goes wrong:** `AddLink` writes `#^id` only when `target_line` is `Some` (`store.rs:502-508`). A drop on the title gives `[[Note|desc]]`, which fails success criterion 3's literal `[[Note#^id|description]]`. A drop on a heading or fence line gives a `BlockError`.
**How to avoid:** The target line comes from `pick` on the target's body galley. Snap to the nearest anchorable block (paragraph, list item, quote, callout or table); for a title drop or an empty note, use `target_line = None`. The test for SC3 drops on a body paragraph.

### Pitfall 12: Zoom-to-fill flips and lost cameras
**What goes wrong:** A single threshold oscillates.
**How to avoid:** Use enter 0.85 and exit 0.55 hysteresis, and run the re-parent check once per frame after input. Test with a scripted zoom of ±1% around each threshold for 100 steps: focus changes 0 times. Zoom in past enter and back out past exit: one change each way, and the original camera is restored within 1e-9.

### Pitfall 13: Stale stub tests and HUMAN-QUESTIONS #20
**What goes wrong:** Ten `camera_*` tests and two `navigation_*` tests in `shell.rs` (lines 1662-2165) assert stub semantics (centroid, `world-scale` as zoom).
**How to avoid:** Replace them with new-camera equivalents in the same plan that swaps the camera. Keep SHELL-06 assertions: explorer and palette selection put the target at `canvas.center()`, a stale key leaves the camera unchanged, and the focus clears on a vault switch. Note that #20 is superseded.

## Code Examples

### Camera transform and re-parent (f64, cast last)
```rust
// apps/canvas/src/space/camera.rs  (design sketch; glam DVec2 is available, see Standard Stack)
use glam::DVec2;
#[derive(Clone, Copy)] pub struct Frame { pub offset: DVec2, pub scale: f64 } // root = offset + scale * local
pub struct Camera { pub focus: String, pub center: DVec2, pub zoom: f64 }       // zoom = px per focus-local unit

impl Camera {
    pub fn to_screen(&self, f: Frame /*focus*/, g: Frame /*point's folder*/, p: DVec2, canvas: egui::Rect) -> egui::Pos2 {
        let d = ((g.offset + g.scale * p) - (f.offset + f.scale * self.center)) * (self.zoom / f.scale);
        egui::pos2(canvas.center().x + d.x as f32, canvas.center().y + d.y as f32)
    }
    pub fn from_screen(&self, f: Frame, g: Frame, s: egui::Pos2, canvas: egui::Rect) -> DVec2 {
        let d = DVec2::new((s.x - canvas.center().x) as f64, (s.y - canvas.center().y) as f64);
        let root = f.offset + f.scale * self.center + d * (f.scale / self.zoom);
        (root - g.offset) / g.scale
    }
    pub fn reparent(&mut self, f: Frame, g: Frame, to: &str) {
        let root_c = f.offset + f.scale * self.center;
        self.center = (root_c - g.offset) / g.scale;
        self.zoom = self.zoom / f.scale * g.scale;
        self.focus = to.to_owned();
    }
    /// Keep `at` (screen) fixed while zooming — the ide.rs zoom_at idea in f64.
    pub fn zoom_at(&mut self, f: Frame, at: egui::Pos2, canvas: egui::Rect, factor: f64) {
        let before = self.from_screen(f, f, at, canvas);
        self.zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        let after = self.from_screen(f, f, at, canvas);
        self.center += before - after;
    }
}
```

### Line y for a file line in a card body galley
```rust
// Sources: epaint text_layout_types.rs:1170 (pos_from_cursor), vault blocks.rs:116 (line_starts),
// edit.rs:73 (CCursor::new(chars().count()) pattern compiles in this repo)
use egui::text::CCursor;
fn line_y(text: &str, body_start: usize, line: usize, galley: &egui::Galley, galley_pos: egui::Pos2) -> Option<f32> {
    let start = *tapestry_vault::blocks::line_starts(text).get(line)?;
    if start < body_start { return None; }
    let chars = text[body_start..start].chars().count();
    Some(galley_pos.y + galley.pos_from_cursor(CCursor::new(chars)).center().y)
}
```

### Line-anchored edge with a label
```rust
// Source: epaint-0.36.2 shapes/bezier_shape.rs:30-35 (from_points_stroke), :278 (sample)
let a = egui::pos2(src_card.right(), line_y);              // source line on the source card
let b = egui::pos2(dst_card.left(), dst_card.center().y);  // target card edge (pick the nearer side)
let dx = ((b.x - a.x).abs() * 0.5).max(40.0);
let curve = egui::epaint::CubicBezierShape::from_points_stroke(
    [a, a + egui::vec2(dx, 0.0), b - egui::vec2(dx, 0.0), b],
    false, egui::Color32::TRANSPARENT, egui::Stroke::new(1.3, LINK));
let label_at = curve.sample(0.5);
if curve.logical_bounding_rect().intersects(canvas) { painter.add(curve); }
```

### Creating a positioned note in one write
```rust
// VaultCmd::CreateNote{rel, body} runs ensure_created on `body` (store.rs:329-351), and
// splice_layout on "" prepends a frontmatter block (frontmatter.rs:279-292). One write, one watcher echo.
let patch = tapestry_vault::LayoutPatch { x: Some(local.x), y: Some(local.y), ..Default::default() };
let body = tapestry_vault::frontmatter::splice_layout("", &patch)?.unwrap_or_default();
intents.push(CanvasIntent::Write(vec![VaultCmd::CreateNote { rel: unique_untitled(&index, &folder), body }]));
```

### Headless egui paint test (existing project pattern)
```rust
// Source: apps/canvas/src/shell.rs:2015-2041
let ctx = egui::Context::default();
crate::install_fonts(&ctx); // registers FontFamily::Name("title") (Pitfall 7)
let mut output = ctx.run_ui(egui::RawInput { screen_rect: Some(canvas), ..Default::default() },
                            |ui| space.show(ui, &view));
output.textures_delta.clear(); // headless: no renderer consumes the atlas upload
```

## Verified In-Repo Values

These values are quoted verbatim from files read this session:

- `VaultCmd` variants (`crates/vault/src/store.rs:20-60`): `CreateNote { rel, body }`, `SetLayout { rel, patch }`, `SetFolderWorld { folder, x, y, scale }`, `InsertAnchor { rel, line, base_hash: Option<u64> }`, `AddLink { source_rel, line, target_rel, target_line: Option<usize>, description, link_path, base_hash: Option<u64> }`, `RemoveLink { rel, span: Range<usize>, base_hash: u64 }`, `CardKept { rel }`, `CardDismissed { rel }`. [VERIFIED: store.rs:20-60]
- `Outcome { written: Vec<String>, id: Option<String>, link: Option<String> }` [VERIFIED: store.rs:62-67]
- `WriteError` variants: `Io, BadPath, Symlink, NotFound, Exists, SameNote, Conflict { rel }, NoLinkAt { rel }, Splice, Block, Link` [VERIFIED: store.rs:69-82]
- `APP_KEYS = ["x", "y", "w", "h", "created", "world-x", "world-y", "world-scale"]` [VERIFIED: frontmatter.rs:15]
- `pub const CARD_W: f64 = 230.0; CARD_H: f64 = 150.0; GAP: f64 = 30.0; MAX_RING: i64 = 512;` [VERIFIED: layout.rs:3-6]
- `NoteMeta` fields: `rel, folder, title, frontmatter, layout, rect, placed, computed, created, mtime_ms, birth_ms, hash, blocks`, with no text field [VERIFIED: index.rs:80-96]
- `LinkRec` fields: `source, source_line, source_block, embed, path, target: Resolution, target_block, heading, description, span` [VERIFIED: index.rs:54-66]
- `const COMMAND_CAPACITY: usize = 8; const POLL_INTERVAL: Duration = Duration::from_millis(100);` [VERIFIED: vault_host.rs:15-16]
- `pub const CAMERA_MIN_ZOOM: f64 = 0.05; pub const CAMERA_MAX_ZOOM: f64 = 20.0;` (stub, to be replaced) [VERIFIED: shell.rs:377-378]
- Journal `Event` variants: `NoteCreated, NoteEstimated, LinkAdded, LinkRemoved, CardKept, CardDismissed`, `#[serde(tag = "kind", rename_all = "snake_case")]`; `read` skips lines that do not parse [VERIFIED: journal.rs:21-54, 77-89]
- egui input defaults: `max_click_dist: 6.0, max_click_duration: 0.8, max_double_click_delay: 0.3, zoom_modifier: Modifiers::COMMAND` [VERIFIED: egui-0.36.2/src/input_state/mod.rs:113-116]

## State of the Art

| Old Approach | Current Approach | When Changed | Impact |
|--------------|------------------|--------------|--------|
| Phase 2 stub: `screen = canvas.center() + (world - center) * zoom`, `world-scale` as zoom | f64 frame chain + focus-relative camera; `world-scale` = per-level folder scale | Phase 3 | Rewrite the stub tests; SHELL-06 behavior kept |
| `ide.rs` `zoom_at` clamped 0.35..2.5, f32 | Per-focus clamp + re-parenting, f64 | Phase 3 | Files tool (`ide.rs`) stays untouched |
| egui `Scene` for pan/zoom | Custom painter (Scene's default zoom range is `0.0..=1.0`, and text blurs above 1) | egui ≥0.30, still in 0.36.2 | Never use Scene |
| egui 0.36 `TextEditOutput.response` | is `AtomLayoutResponse` (derefs to `Response`) | 0.36 | Use `.response` or deref [VERIFIED: atom_layout.rs:701-737] |

## Assumptions Log

| # | Claim | Section | Risk if Wrong |
|---|-------|---------|---------------|
| A1 | Hysteresis ENTER_FILL 0.85 / EXIT_FILL 0.55; zoom clamp [0.02, 8] | Pattern 1 | Feel only; tune in the spike |
| A2 | SUB_SCALE 0.25 per nesting level | Pattern 1/7 | Depth-3 cards are dots at root zoom; still navigable |
| A3 | Region lattice 16×16 cells of 6000 units, centre cell reserved; sorted-order collision rehash | Pattern 7 | Collisions among many top-level folders; a new folder can displace an unpositioned colliding one (rare) |
| A4 | Subfolder slot band at \|y\| ≥ 2000 in parent-local space stays empty for <~150 cards | Pattern 7 | "Empty spot" may overlap cards in big folders; the user drags it, and it persists |
| A5 | Geometric font quantization (12 steps per octave), clamp [4,128] pt; LOD 8/40 px | Pattern 3 | Atlas churn or text size steps; measure in the spike |
| A6 | Stable wrap width (wrap in font units) keeps line breaks identical across zoom | Pattern 3 | Hinting differences could still shift a break; line-y still comes from the live galley |
| A7 | "remove" in CANV-09 means remove a connection (CANV-06), not deleting cards | Requirements | If card deletion is wanted, add a `Restore`-based trash delete (the machinery exists) |
| A8 | Double-click creates `Untitled.md` / `Untitled N.md` immediately (Obsidian naming); no rename in Phase 3 | CANV-02 | Notes keep generic names until rename lands (deferred with V2-02) |
| A9 | Undo of create moves the file to `.tapestry/trash/`, never unlinks | Pattern 8 | None for data; trash grows (prune later) |

## Open Questions (RESOLVED with recommendations)

1. **Should the new-note name be asked for at creation?**
   - Known: SC2 says double-click "creates a `.md` note in that folder"; renaming is not in scope.
   - Recommendation: create immediately as `Untitled[ N].md` and focus the body editor. Log to HUMAN-QUESTIONS that rename is deferred.
2. **Should edges point at the target line when the link has `#^id`?**
   - Recommendation: the requirement says "to the target card", so draw to the card edge. When the target card is at full LOD and the block line is visible, aim at that line's y. This is a cheap enhancement (same `line_y` helper).
3. **Should Folder.md body text show on the frame?**
   - Recommendation: header title only in Phase 3. Opening Folder.md for editing goes through the explorer.
4. **Should cards be deletable (Delete key)?**
   - Recommendation: not in Phase 3 scope (A7). Delete/Backspace removes a selected connection only.

## Environment Availability

| Dependency | Required By | Available | Version | Fallback |
|------------|------------|-----------|---------|----------|
| rustc / cargo | build, tests | ✓ | 1.99.0 / 1.99.0 | — |
| Offline crate cache (egui 0.36.2, glam 0.34.1, …) | `--offline` builds | ✓ | all in `~/.cargo/registry` | — |
| Display for `cargo run` screenshots | CANV-08 screenshots, agent visual checks | ✓ (Phase 2 screenshot runs succeeded on this host) | — | numeric tests are the gate; screenshots go to HUMAN-QUESTIONS |
| `timeout`/`gtimeout` | — | ✗ | — | Use the Bash tool's timeout; `TAPESTRY_SHOT` self-closes |
| Native pen/trackpad | — | ✗ (mouse via streaming) | — | Wheel = zoom on empty canvas, drag background = pan, Cmd+wheel/pinch = `zoom_delta` |

Baseline (run this session): `cargo test -p tapestry-canvas-app --offline` gives 91 passed, 2 ignored. `cargo test -p tapestry-vault -p tapestry-canvas --offline` gives canvas 21 and vault 9 unit + 104 integration, all ok.

## Validation Architecture

### Test Framework
| Property | Value |
|----------|-------|
| Framework | Rust built-in `#[test]` (cargo test), headless `egui::Context::run_ui` for paint/interaction |
| Config file | none (workspace `Cargo.toml`; vault integration tests in `crates/vault/tests/`) |
| Quick run command | `cargo test -p tapestry-canvas-app --offline space::` (about 1 s) / `cargo test -p tapestry-vault --offline <name>` |
| Full suite command | `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline && cargo build -p tapestry-canvas -p tapestry-canvas-app --offline` |

### Phase Requirements → Test Map
| Req ID | Behavior | Test Type | Automated Command | File Exists? |
|--------|----------|-----------|-------------------|-------------|
| CANV-01 | world→screen→world round trip < 1e-9 local units at depths 0-3 and offsets up to 1e6; pan 1 px ×1000 at depth 3 has no drift > 1e-3 px; quantized font sizes stay in a bounded set while zooming 0.1→8 | unit | `cargo test -p tapestry-canvas-app --offline space::camera` | ❌ Wave 0 |
| CANV-01 | headless paint at zoom 3: card text `Shape::Text` galley font size == quantized size (not a scaled mesh) | automated_ui | `cargo test -p tapestry-canvas-app --offline space::cards` | ❌ Wave 0 |
| CANV-02 | double-click on `Hit::Empty{folder}` at depth 0 and 2 emits exactly one `CreateNote` with rel in that folder and x/y = local click; Store writes it with `created` + x/y | unit + vault integration | `cargo test -p tapestry-canvas-app --offline space::interact` ; `cargo test -p tapestry-vault --test store create_note` | ❌ / ✅ (extend) |
| CANV-03 | write count: 0 intents per drag frame, 1 on release, 0 for a click and for a drag back to the start; resize clamps min size; Store no-op `SetLayout` writes nothing | unit + vault integration | `cargo test -p tapestry-canvas-app --offline space::interact::write_count` ; `cargo test -p tapestry-vault --test store unchanged_layout` | ❌ / ✅ |
| CANV-04 | `WriteBody` keeps frontmatter bytes, refuses on base_hash mismatch, journals the link delta; autosave fires after 0.4 s idle, not per keystroke | vault integration + unit | `cargo test -p tapestry-vault --test store write_body` ; `cargo test -p tapestry-canvas-app --offline space::edit` | ❌ Wave 0 |
| CANV-05 | port drag from line L of A (folder X) dropped on body line of B (folder Y/Z) + description emits `AddLink{line: L, target_line: Some(_), link_path: index.link_path(B)}`; Store writes `[[B#^id\|desc]]` on line L; `[[` autocomplete inserts `index.build_link(..)` output; an empty description writes nothing | unit + vault integration | `cargo test -p tapestry-canvas-app --offline space::link` ; `cargo test -p tapestry-vault --test store add_link` | ❌ / ✅ (extend) |
| CANV-06 | edge start y == `line_y(source line)`; label at `sample(0.5)`; edge picked within 6 px; `SetLinkDescription` replaces the alias only (incl. table `\|`); `RemoveLink` keeps text | unit + vault integration | `cargo test -p tapestry-canvas-app --offline space::edges` ; `cargo test -p tapestry-vault --test store link_description` | ❌ Wave 0 |
| CANV-07 | `folder_region` golden positions for fixture paths (stable across runs, `./Topic/` == `Topic`, distinct cells, not the centre cell); moving a region emits one `SetFolderWorld` and Store writes world-x/world-y with world-scale precision kept (0.25 stays 0.25); partial `world-x/y` honored | unit (vault) + vault integration + app unit | `cargo test -p tapestry-vault --offline layout` ; `cargo test -p tapestry-vault --test store set_folder_world` ; `cargo test -p tapestry-canvas-app --offline space::folders` | ❌ / ✅ (extend) |
| CANV-08 | re-parent invariance (card screen rects identical ≤1e-6 px) at depths 1-3; hysteresis: ±1% around thresholds ×100 gives 0 focus changes; in/out restores the camera; `pick()` at depth 3 returns the card and `from_screen` round-trips; subfolder slot independent of sibling card moves | unit | `cargo test -p tapestry-canvas-app --offline space::camera::reparent` ; `space::pick` | ❌ Wave 0 |
| CANV-08 | screenshots at depths 1, 2, 3 (agent looks at the PNGs; logged to HUMAN-QUESTIONS) | manual-visual (non-blocking) | `cp -R crates/vault/tests/fixtures/nested-vault target/tmp/nested-vault && TAPESTRY_VAULT=target/tmp/nested-vault TAPESTRY_GOTO=A/B TAPESTRY_SHOT=target/canvas-depth2.png:1.5 cargo run -p tapestry-canvas-app --offline` | ❌ Wave 0 (fixture + env vars) |
| CANV-09 | undo/redo per op restores exact bytes (create → trashed and back; move of an unpositioned card → x/y absent again; connect → source line and target file restored; description; remove); conflict when the file changed externally drops the entry without writing | vault integration + unit | `cargo test -p tapestry-vault --test store restore` ; `cargo test -p tapestry-canvas-app --offline space::undo` | ❌ Wave 0 |
| SHELL-06 (regression) | explorer/palette selection centres the note/folder under the new camera; stale key leaves the camera unchanged; vault switch clears focus | unit | `cargo test -p tapestry-canvas-app --offline navigation` ; `camera` | ✅ (rewrite to the new camera) |
| Host write path | `Command::Write` applies, publishes a snapshot with generation+1, reports by ticket; never blocks (unbounded); OwnEcho no longer leaves a stale snapshot | integration (app) | `cargo test -p tapestry-canvas-app --offline vault_host::tests::write` | ❌ Wave 0 |

### Sampling Rate
- **Per task commit:** the quick command for the touched module (`space::<mod>` or a vault `--test store <name>`).
- **Per wave merge:** the full suite command.
- **Phase gate:** the full suite is green, the screenshots at depths 1-3 are taken and logged, then `/gsd-verify-work`.

### Wave 0 Gaps
- [ ] `apps/canvas/src/space/` test modules (camera, pick, interact, cards, edges, edit, undo) and a shared test helper that builds a nested `VaultView` (reuse `shell.rs` `scanned_text`/`view_of` patterns)
- [ ] `crates/vault/tests/fixtures/nested-vault/` (folders `A`, `A/B`, `A/B/C`, notes with paragraphs and links across folders) for the store tests and screenshots
- [ ] `TAPESTRY_VAULT=<dir>` (open without remembering) and `TAPESTRY_GOTO=<folder-or-note>` (fly with no animation) env vars in `main.rs`, for screenshots
- [ ] New store tests: `write_body_*`, `link_description_*`, `restore_*`, `world_scale_precision`

## Security Domain

`security_enforcement: true`, ASVS level 1. This is a local desktop app with no network in this phase.

### Applicable ASVS Categories

| ASVS Category | Applies | Standard Control |
|---------------|---------|-----------------|
| V2 Authentication | no | — |
| V3 Session Management | no | — |
| V4 Access Control | no (single local user) | — |
| V5 Input Validation | yes | `store::check_rel` (no `..`, no dot components, `.md` only); `links::validate_description` (forbids `[ ] \| \` %% <!--`); `links::build_link` target checks; finite-number checks for layout values |
| V6 Cryptography | no | (FNV-1a is a placement/change hash, not a security control) |
| V12 Files and Resources | yes | Store symlink and canonical-parent checks, atomic same-dir rename, temp cleanup; trash inside `<vault>/.tapestry/` |

### Known Threat Patterns for this stack

| Pattern | STRIDE | Standard Mitigation |
|---------|--------|---------------------|
| Path traversal via a generated note name or folder | Tampering | Build rel from the sanitized name plus the folder rel from the index; `check_rel` in every Store command |
| Write through a symlinked folder or note | Tampering / Elevation | Existing `check_parent_canonical`, `existing_note` symlink refusal (`store.rs:665-713`) |
| Overwriting an external edit (Obsidian) with a stale buffer/undo | Tampering (integrity) | `base_hash` on WriteBody/SetLinkDescription/Restore/AddLink/RemoveLink; `Conflict` keeps the user's buffer |
| Huge note (up to 5 MB) laid out every frame | DoS | LOD and a display char cap; edit mode only on demand |
| Non-finite or huge frontmatter values breaking transforms | DoS | Sanitize frames (non-finite → default), cull non-finite screen points (the existing camera test pattern), zoom clamps |
| `Restore` as a raw write | Tampering | UI-only intent, hash-guarded, `check_rel`, never fed by file or network content |

## Suggested Plan Breakdown (sequential; each keeps build/test green)

1. **03-01 Camera and coordinate spike:**
   - vault `layout`: `folder_region`, `subfolder_slot`, frame chain, plus the `world-scale` precision and partial `world-*` fixes.
   - `space/camera.rs` and `space/pick.rs`, with the numeric tests at depths 0-3.
   - A headless check of quantized-font text and `line_y` from a galley.
   - Swap the `GraphCamera` stub for the new camera, keeping SHELL-06 tests green.
   - Constants recorded in the SUMMARY.
2. **03-02 Write path:**
   - `NoteMeta` text and `body_start`.
   - `WriteBody`/`SetLinkDescription`/`Restore` with `Outcome.files` and link-delta journaling.
   - `vault_host` `Command::Write` with an unbounded channel, reports, post-write publish and generation.
3. **03-03 Cards:**
   - LOD painting, select/move/resize/double-click create, overlay and placement memo.
   - Write-count test, undo stack for create/move/resize.
   - Marks keep_clear and the Cmd-Z routing in `main.rs`.
4. **03-04 In-card editing:** TextEdit, autosave, conflict handling, and `[[` autocomplete through the builder.
5. **03-05 Connections:** line ports, link drag across folders, description field, edges and labels, edit description, remove, and undo for those.
6. **03-06 Folder regions and nested sub-worlds:**
   - Frames, region move (`SetFolderWorld`), subfolder rendering, zoom-to-fill fly-to, and re-parent hysteresis in the UI.
   - The `TAPESTRY_VAULT`/`TAPESTRY_GOTO` screenshots at depths 1-3, logged to HUMAN-QUESTIONS.

## Sources

### Primary (HIGH confidence)
- Repo code read this session: `crates/vault/src/{store,index,layout,frontmatter,links,blocks,journal,scan}.rs`; `apps/canvas/src/{shell,vault_host,main,marks,ide,edit}.rs`; `crates/vault/tests/store.rs`
- egui 0.36.2 registry source: `egui/src/containers/scene.rs:104-110` (blur note, zoom range), `egui/src/widgets/text_edit/{builder.rs:945-960, output.rs:6-24}`, `egui/src/input_state/mod.rs:113-116`, `egui/src/context.rs:794 run_ui`, `egui/src/atomics/atom_layout.rs:701-737`
- epaint 0.36.2 registry source: `text/text_layout_types.rs` (Galley, PlacedRow, pos_from_cursor, cursor_from_pos), `text/fonts.rs` (atlas rebuild at 0.8, GalleyCache, family panic), `text/font.rs:188` (glyph cache keyed by scale bits), `text/cursor.rs` (CCursor/CharIndex), `shapes/bezier_shape.rs`
- glam 0.34.1 `Cargo.toml` and `lib.rs` (f64 feature, DVec2 export); `cargo tree -e features`
- Baseline test runs (this session)

### Secondary (MEDIUM confidence)
- `.planning/research/{ARCHITECTURE,PITFALLS,SUMMARY}.md` (milestone research, 2026-10-21/22): nested-world design, LOD ladder, pitfalls 5, 6, 11-15, 26, 30, 39

### Tertiary (LOW confidence)
- Design constants in the Assumptions Log (thresholds, lattice, quantization), to be confirmed by the spike

## Metadata

**Confidence breakdown:**
- Standard stack: HIGH. No new dependencies; versions read from Cargo.lock and the registry.
- Architecture: HIGH on seams and gaps (the missing write path, missing text, rounding and all-or-nothing world bugs were read in code); MEDIUM on camera and nesting constants.
- Pitfalls: HIGH. Each one is tied to a file and line read this session or to egui source.

**Research date:** 2026-10-22
**Valid until:** 2026-11-21 (stable: pinned egui 0.36.2, in-repo code)
