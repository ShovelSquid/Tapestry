---
phase: "3"
slug: "canvas-graph-editing"
status: approved
reviewed_at: 2026-10-22
shadcn_initialized: false
preset: none
created: "2026-10-22"
---

# Phase 3 — UI Design Contract

> Visual and interaction contract for the infinite-canvas editor: note cards, line-anchored connections, folder regions and nested sub-worlds. Sources: `03-CONTEXT.md` (all choices at Claude's discretion; carried-forward locks), `03-RESEARCH.md` (Patterns 1-8, Pitfalls 1-13, Assumptions A1-A9), `REQUIREMENTS.md` CANV-01..CANV-09, `ROADMAP.md` Phase 3 success criteria, `.context/canvas-research-brief.md` (D-01..D-11), the Phase 2 contract `02-UI-SPEC.md`, and the existing app constants in `apps/canvas/src/main.rs` (PAPER, SHEET, INK, MUTED, FAINT, RULE_LINE, DOT), `apps/canvas/src/ide.rs` (LINK, card chrome, wheel-zoom feel) and `apps/canvas/src/shell.rs` (workspace overlay rects, palette).
>
> Mode: `--auto`, unattended. No questions were asked; every default below is grounded in the existing app and the Phase 2 contract. Choices Kaelen may want to change are logged as HUMAN-QUESTIONS #22.

---

## Design System

| Property | Value |
|----------|-------|
| Tool | none — native Rust/egui UI; no web design system |
| Preset | not applicable |
| Component library | egui 0.36.2 primitives only: `Painter` (cards, frames, edges, labels, ports), one canvas `ui.interact(.., Sense::click_and_drag())`, `TextEdit` (in-card editor, description field), `Area` + `Frame::popup` (autocomplete, description field, notices), `selectable_label` (autocomplete rows, matching the Cmd-K palette) |
| Icon library | none; text labels, keyboard glyphs, and painted shapes (dots, circles, hairlines) only |
| Font | Existing families from `install_fonts`: proportional (card body, labels, UI text) and `title` (card titles, folder headers, empty-state heading) via `crate::title(size)`. Monospace only for folder paths in the autocomplete. Headless tests call `crate::install_fonts(&ctx)` (research Pitfall 7). |

The canvas keeps the warm paper-and-ink look of Phase 2 and of the Files tool's cards (`ide.rs` `draw_card` / `card_frame`): sheet-white cards with a hairline border, a serif title, a single ink rule under the title, and connections in blue ink. No `egui::Scene`, no `set_transform_layer`, no mesh scaling: every piece of text is laid out at its on-screen pixel size (research Pattern 3).

**Primary visual anchor:** the note cards. On a populated canvas the eye lands on the selected (or most recently edited) card first, drawn with the heaviest ink stroke and raised to the top of its folder's z-order. Connections (blue) are the secondary layer and the only colored element on the canvas; folder frames are the quietest layer, a tinted ground behind the cards. Screen-space chrome (breadcrumb, notices, popups) stays small and peripheral. On an empty vault the centred empty-state heading is the anchor.

---

## Spacing Scale

Declared values (all multiples of 4). The same tokens serve two spaces:

- **Screen space** (breadcrumb, popups, notices, overlays): values are egui points.
- **World space** (card padding, frame padding, label padding): values are local units of the folder the element belongs to, multiplied by that folder's on-screen px-per-local at draw time.

| Token | Value | Usage |
|-------|-------|-------|
| xs | 4px | Title-to-rule gap in a card; edge-label pill padding; breadcrumb segment gap |
| sm | 8px | Rule-to-body gap in a card; notice vertical padding; gap between overlay rows (Phase 2 `workspace_overlay_rects`) |
| md | 16px | Popup inner margin; notice horizontal padding; breadcrumb inset from the canvas top-left (Phase 2 overlay position); folder-name inset inside the frame header |
| lg | 24px | Notice offset above the canvas bottom edge |
| xl | 32px | Auto-pan band at the canvas edge during card move and link drag; fly-to margin around a fitted card |
| 2xl | 48px | Folder frame padding around its content (cards and subfolder frames) |
| 3xl | 64px | Folder frame header band height |

Card internal padding is 12 local units on all sides, inherited unchanged from `ide.rs` cards (12 is a multiple of 4; it sits between sm and md and is the one card-specific value).

**World-space geometry (local units, before zoom):**

| Element | Value | Source |
|---------|-------|--------|
| Default card size | 230 × 150 | `crates/vault/src/layout.rs` `CARD_W`, `CARD_H` (existing constants, not re-tokenized) |
| Minimum card size (resize clamp) | 120 × 80 | Fits padding, title row, rule, and one body line |
| Card padding | 12 | `ide.rs` `pad = 12 * z` |
| Card title row height | 24 (20 × 1.2) | Typography below |
| Card corner radius | 12 × px-per-local, clamped to 2..14 screen px | `ide.rs` `(12.0 * z).min(14.0)` |
| Folder frame padding | 48 (2xl) | |
| Folder frame header band | 64 (3xl) | 26 × 1.2 title plus 16 above and below |
| Folder frame corner radius | 16 × px-per-local, clamped to 2..16 screen px | |
| Empty folder content size | 960 × 640 | Default frame interior when a folder has no cards |
| Edge-label pill padding | 4 (xs) | |

**Exceptions** (all screen px, fixed regardless of zoom):
- 1px hairlines: card title rule, frame outline, header separator, label-pill outline.
- Edge strokes 1.3 / 2.0 / 2.5 px (idle / hover / selected), matching `ide.rs` `Stroke::new(1.3, LINK)`.
- Line port: visible circle radius 4, hit circle radius 8 (16 px target). Resize zone: 16 × 16 at the card's bottom-right corner. Edge pick tolerance: 6 px either side of the curve. These canvas targets are smaller than the Phase 2 44px minimum because they are pointer-only affordances on scalable objects; every action they start also has a reachable alternative (zoom in to enlarge, context menu, Enter key).
- Source-line dot radius 3 (filled), matching `ide.rs` `circle_filled(a, 3.5 * z, LINK)` without the zoom factor.

---

## Typography

Four sizes, two weights, identical to the Phase 2 set. World-space text uses these as **base sizes at px-per-local = 1**; the drawn size is `base × px-per-local` of the element's folder, quantized geometrically to 12 steps per octave (`q = 2^(round(12·log2(s))/12)`, research A5) and laid out at that pixel size.

| Role | Size | Weight | Line Height | Space | Used for |
|------|------|--------|-------------|-------|----------|
| Label | 12pt | Regular (400) | 1.4 | World (edge labels); Screen (hints, notice secondary text, validation messages, autocomplete folder path, conflict strip) | Connection descriptions on curves; helper and validation lines |
| Body | 14pt | Regular (400) | 1.5 | World (card body text, empty-folder hint); Screen (breadcrumb, autocomplete rows, description field, notice text) | Note text in cards; all primary screen UI text |
| Heading | 20pt | Semibold (600), `title` family | 1.2 | World (card title); Screen (empty-vault heading) | Note titles; canvas empty-state heading |
| Display | 26pt | Semibold (600), `title` family | 1.2 | World (folder frame header) | Folder region names |

Rules:
- **Body line height 1.5 is set explicitly** through `TextFormat::line_height = Some(1.5 × q)` in the card `LayoutJob`. The in-card `TextEdit` uses a `layouter` that builds the identical `LayoutJob` (same family, quantized size, line height, wrap width, and span tinting), so text does not move by a single pixel when a card enters or leaves edit mode.
- **Stable wrapping:** the body wraps at `card_inner_w_local × q / 14`, so line breaks are identical at every zoom (research A6).
- **Text visibility floor:** any text whose quantized size is below 6 px is not drawn. Edge labels are hidden below 8 px. Upper clamp 128 px (research A5); the spike confirms the zoom clamp keeps titles at or below it, otherwise it raises the clamp. Text is never drawn at a size different from its layout size.
- Card titles are one row: ellipsized with `…` at the card's inner width; full title in the hover tooltip.
- Body text is raw markdown (rendered previews are deferred, V2-03). Link spans are tinted, never restyled in size or weight, so byte offsets map exactly to galley rows.
- On hosts without IBM Plex installed (this Mac: `/usr/share/fonts/truetype/ibm-plex` is absent), `title` falls back to the default proportional face and Semibold renders as Regular. That is accepted; do not add bundled fonts in this phase.
- Do not add further sizes or weights.

---

## Color

| Role | Value | Usage |
|------|-------|-------|
| Dominant (60%) | `#FAF9F5` PAPER | Canvas background; root-level ground; even-depth folder frames (depth 2); edge-label pill fill (masks the curve under the text) |
| Secondary (30%) | `#FFFEFB` SHEET cards on `#F6F4EE` FRAME_FILL folder regions, with `#E4E1D9` RULE_LINE hairlines | Card fill (all depths); odd-depth folder frame fill (top-level folders at depth 1, and depth 3); popups and notices (SHEET); frame outlines and header separators (RULE_LINE). `#F6F4EE` is the existing `ide.rs` folder-card fill, named `FRAME_FILL` in `space` |
| Accent (10%) | `#4A7FC1` LINK | Connection elements only (list below) |
| Destructive | `#B42318` | Armed second-click state of the two conflict-resolution actions only |

**Accent reserved for** (LINK `#4A7FC1`, the existing `ide.rs` "blue ink" for wikilinks):
1. Connection curves (idle 1.3 px, hover 2.0 px, selected 2.5 px; in-flight write and below-LOD curves at 50% / 40% alpha).
2. The filled source-line dot where a curve leaves a card.
3. The hollow line port on the hovered line (LINK 1.2 px stroke, SHEET fill).
4. The live curve during a link drag, the drop-target card outline (2.0 px), and the 3 px target-block bar on the drop target's left inner edge.
5. Resolved link spans (`[[…]]`) tinted inside card body text.
6. The source row tint while a link drag is live (LINK at 12% alpha across the body width).

Nothing else on the canvas uses LINK. Hover, selection, focus, edit mode, folder selection and breadcrumb state use ink weight (MUTED → INK, thicker stroke), never color.

**Text colors** (existing): `#16191B` INK (titles, edited body, selected label text, breadcrumb current segment), `#4B4E4B` MUTED (card body in view mode, edge label text, breadcrumb ancestors, idle card stroke, validation messages), `#686A66` FAINT (tiny-LOD card blocks, `^id` anchors and unresolved link spans in body text, empty-folder hint, helper lines, breadcrumb separators, placeholder text).

**Inherited, unchanged:** `#E8492A` DOT stays reserved for Phase 2's uses. Phase 3 adds no DOT use. egui's default light `selection` colors are kept for text selection inside the editor and for the selected autocomplete row (the same `selectable_label` treatment as the Cmd-K palette).

**Stroke ladder for cards** (screen px, constant across zoom):

| State | Stroke |
|-------|--------|
| Idle | 1.2 MUTED (`ide.rs`) |
| Hover | 1.6 INK (`ide.rs` `hot`) |
| Selected | 2.0 INK |
| Editing | 2.0 INK, plus the text cursor |
| Drop target during link drag | 2.0 LINK |
| Below 8 px tall (LOD block) | none; filled FAINT rect, minimum 2 × 2 px |

**Folder frame ladder:** idle 1.0 RULE_LINE; header hover 1.2 MUTED; selected or being dragged 1.6 INK.

---

## Interaction Contract

All gestures go through one canvas response and one `pick(screen_pos) -> Hit` (research Pattern 2). Input is mouse-first (this host has no pen; trackpad pinch works through `zoom_delta`). Drag threshold is egui's `max_click_dist` 6 px; double-click delay is egui's 0.3 s.

### Camera

| Input | Effect |
|-------|--------|
| Primary-drag on empty canvas or on a folder frame body | Pan |
| Middle-button drag anywhere on the canvas | Pan (also over cards) |
| Wheel (vertical scroll) anywhere except the card being edited | Zoom at the pointer, factor `exp(scroll_y × 0.002)` (same feel as `ide.rs`) |
| Pinch or Cmd+wheel (`zoom_delta`) | Zoom at the pointer |
| Wheel over the card being edited | Scrolls that card's text |
| Breadcrumb segment click | Fly to that folder, fitted to 90% of the canvas |
| Double-click a folder frame header | Fly to that folder, fitted to 90% of the canvas |
| Explorer / Cmd-K note target (SHELL-06) | Fly so the card centre is at `canvas.center()`; if the card would be under 120 px tall, also zoom so its folder is at px-per-local 1.0; selects the card |
| Explorer / Cmd-K folder target | Fly to that folder, fitted to 90% of the canvas |

- Zoom clamp in focus-local px-per-unit: `[0.02 (root only), 8.0]` (research A1). Zooming out in a child re-parents before hitting a minimum. Focus enter/exit at fill 0.85 / 0.55 is invisible: nothing is redrawn differently at the switch.
- **Fly-to:** 0.3 s, ease-out cubic, interpolating centre linearly and zoom in log space. Any pointer press, wheel, or key cancels the fly and leaves the camera where it is. `TAPESTRY_GOTO` applies the end state with no animation.
- Cmd-+ / Cmd-- / Cmd-0 are **not** bound by the canvas: egui uses them for UI zoom (`zoom_with_keyboard` is on).
- Horizontal scroll is ignored in Phase 3.

### Cards

| Input | Effect |
|-------|--------|
| Click a card | Select it (stroke 2.0 INK, raised to the top of its folder's z-order); updates the explorer's selected row without emitting a `NavigationTarget` (no camera move) |
| Click empty canvas | Clear card / edge / folder selection |
| Drag a card (title or body, not port, not resize zone) | Move; the card follows the pointer via the transient overlay; one `SetLayout` on release only if the rounded rect changed (CANV-03) |
| Drag the 16 × 16 bottom-right zone | Resize from the top-left anchor; clamp to 120 × 80 local; one `SetLayout` on release |
| Drag near the canvas edge during move | Auto-pan inside the 32 px edge band, speed ramping linearly to 800 px/s at the edge |
| Double-click empty canvas or a folder frame body | Create a note in the deepest folder under the pointer (CANV-02), centred on the click point, at 230 × 150; it opens straight into edit mode with the cursor in the empty body |
| Double-click a card body | Edit mode with the cursor at the clicked character |
| Double-click a card title, or Enter with a card selected | Edit mode with the cursor at the end of the body |
| Delete / Backspace with a card selected | Nothing in Phase 3 (card deletion is out of scope, research A7) |

- **New note naming:** `Untitled.md`, then `Untitled 1.md`, `Untitled 2.md`, … in that folder (Obsidian's pattern). The card title shows `Untitled`. No rename in Phase 3.
- **Frontmatter for a new note:** `x = click_x − 115`, `y = click_y − 75` (top-left of a card centred on the click), written in the single `CreateNote` body (research Code Examples).
- **Readable-before-edit rule:** if the card's quantized body size is below 9 px when edit mode is requested (including right after create), fly first so the card's folder is at px-per-local 1.0 with the card centred, then enter edit mode at the end of the fly.
- Cursor icons: `Grab` over a card, `Grabbing` while moving or panning, `ResizeNwSe` over the resize zone, `PointingHand` over a line port, `Text` over the body of the card being edited, `Grab` over a folder frame header.
- Resize grip: two diagonal MUTED 1px hairlines (8 px and 4 px long) in the bottom-right corner, drawn only on hover or selection.
- **z-order within a folder:** sorted by vault-relative path, with the selected card and the card being edited drawn last.
- Single selection only (cards, edges, and folders share one selection slot).

### Card level of detail (by card height on screen)

| Height on screen | Drawn |
|------------------|-------|
| < 8 px | Filled FAINT rect (min 2 × 2 px); no stroke, no text, no ports |
| 8 – 40 px | SHEET card, stroke ladder, title only (if its quantized size ≥ 6 px); no body galley, no ports |
| ≥ 40 px | Full card: title, INK 1px rule, body text clipped to the card, ports on hover |

Full-card layout, top to bottom: 12 padding, title row (20 base, `title` family, INK, single row with ellipsis), 4 gap, 1px INK rule inset 12 from both sides, 8 gap, body (14 base, MUTED in view mode, INK in edit mode), 12 bottom padding. When the body is clipped (or exceeds the 4000-character display cap), a FAINT `…` sits at the bottom-right inside the padding. Body span tinting: resolved links LINK, unresolved links and `^id` anchors FAINT, everything else the body color.

### In-card editing (CANV-04)

- One screen-space `TextEdit::multiline` over the edited card's body rect, `Frame::NONE`, clipped to the body, with the matching `layouter` (see Typography). Placeholder in an empty body: `Start writing…` in FAINT. Body only; frontmatter never enters the buffer.
- Overflowing text scrolls inside the body area (thin egui scroll bar on the right inside the padding).
- Autosave 0.4 s after the last keystroke and on exit, via `WriteBody` with a base hash. No saved/saving indicator on success.
- **Exit edit mode:** Esc, a click anywhere outside the card, or starting any canvas gesture outside it. Exit flushes the save.
- Ports are disabled on the card being edited (research Pitfall 10); `[[` is the way to link from it.
- **Conflict strip** (the note changed on disk while the buffer is dirty): a band at the top of the body area, FRAME_FILL fill, 8 px vertical / 12 local horizontal padding, 12pt MUTED text plus two text buttons (12pt INK, underlined on hover). Autosave pauses while it shows. Each button arms on the first click (label turns Destructive `#B42318` and changes to its confirm copy for 3 s) and acts on the second click. Copy in the Copywriting Contract.

### `[[` autocomplete (SC3)

1. Typing `[[` followed by a query (no `]]` yet) opens an `egui::Area` popup anchored 4 px below the cursor row (`galley_pos + pos_from_cursor`), `Frame::popup`, width 320, max 8 rows visible then scroll.
2. Rows use `selectable_label` like the Cmd-K palette: note title in 14pt, then the folder path in 12pt FAINT monospace after four spaces; full path in the hover tooltip. Ranked by `shell::fuzzy_rank`. The first row is selected by default.
3. Up/Down move the selection (scrolling it into view), Enter or click picks a note, Esc closes the popup and leaves the typed `[[query` text untouched.
4. After a pick, the popup is replaced in place by the description field (below). Enter inserts `index.build_link(target, None, desc, in_table)` in place of `[[query` and puts the cursor after it.
5. Up/Down/Enter/Esc are removed from the input before the `TextEdit` draws while the popup or field is open.

### Connections (CANV-05, CANV-06)

**Line ports and link drag**
- With the pointer over a non-blank, non-fenced body line of a full-LOD card that is not being edited, a hollow LINK port (radius 4) appears on the card's right edge at that row's centre y (from `pos_from_cursor`). Hovering the port shows the tooltip `Drag to connect this line`.
- Press-drag from the port starts a link drag: the source row gets the 12% LINK tint, and a LINK 1.3 px cubic curve runs from the port to the pointer.
- **Over a valid target card** (any note in any folder except the source note): the card outline turns 2.0 LINK. Over a body line, the target snaps to the nearest anchorable block (paragraph, list item, quote, callout, table) and a 3 px LINK bar spans that block's rows on the card's left inner edge. Over the title or an empty body, there is no bar: the link targets the whole note.
- **Over the source note or empty canvas:** no highlight. Releasing there cancels with no write and no notice.
- Wheel and pinch zoom keep working mid-drag; the 32 px edge band auto-pans as for card moves, so targets in other folders and off-screen are reachable.
- Esc during a drag cancels it.
- **On release over a valid target:** the description field opens at the curve midpoint; the curve stays at 50% alpha until the write reports.

**Description field** (create and edit share it)
- Screen-space `Area`, `Frame::popup`, width 280. Contents: a single-line `TextEdit` at 14pt (placeholder `Describe this connection`), then a 12pt FAINT helper line (`Enter to connect · Esc to cancel`, or `Enter to save · Esc to cancel` when editing).
- Enter with an empty (whitespace-only) description does not submit and shows the empty-description message under the field. Forbidden tokens (left bracket, right bracket, pipe, backtick, `%%`, `<!--`, per `links::validate_description`) also block submit with their own message. Both messages are 12pt MUTED and replace the helper line until the text changes.
- Enter with a valid description emits `AddLink` (create) or `SetLinkDescription` (edit). Esc cancels; nothing is written.

**Edges**
- **Geometry:** a cubic bezier from the source card's side facing the target (right if the target centre is to the right, else left), at the source line's row centre y, to the target card's facing side. The end point is at the target block's row centre y when the link has `#^id` and that row is visible at full LOD, else the target card's vertical centre. Control offset `dx = max(|bx − ax| / 2, 40)` screen px.
- **End markers:** a filled LINK dot (radius 3) at the source end; nothing at the target end.
- **When an endpoint is below the full LOD**, the curve goes to the centre of its LOD block. When the endpoint's whole folder subtree is culled, the curve goes to the centre of the nearest visible ancestor frame. When both endpoints are below 8 px, the curve draws at 1.0 px and 40% alpha with no label.
- **Edges that are not drawn:** links that resolve to no note (unresolved), self-links, and embeds (`![[…]]`, which are tinted in text only).
- Several links on one line share the source dot and fan out.
- **Draw order:** frames, then edges, then cards, then ports and labels, then the editing `TextEdit` (research Pattern 2).

**Labels**
- The description is drawn on a PAPER pill centred at `sample(0.5)`. Text is 12 base in MUTED, scaled by the source folder's px-per-local; pill padding 4 local; radius 4 local; no outline when idle.
- Descriptions longer than 32 characters are cut to 31 characters plus `…`; the full description shows in the hover tooltip.
- Plain links with no description draw the curve with no label.

**Edge states**

| State | Curve | Label |
|-------|-------|-------|
| Idle | 1.3 px LINK | MUTED text, no outline |
| Hover (within 6 px of the curve, or over the label) | 2.0 px LINK | Tooltip with the full description |
| Selected (click on the curve or label) | 2.5 px LINK | INK text, 1px RULE_LINE outline |
| Write in flight | 50% alpha | Unchanged |

**Edge actions**
- With an edge selected: Enter, or a double-click on its label, opens the description field prefilled with the current description and all text selected.
- Delete / Backspace removes the connection (`RemoveLink`: link syntax removed, text kept) and shows the removal notice with an `Undo` button.
- Right-click on an edge or label opens an egui context menu with `Edit description` and `Remove connection`.

### Folder regions and nested sub-worlds (CANV-07, CANV-08)

- **Frames:** every folder except the root draws a rounded frame. The fill alternates by depth: depth 1 and 3 use FRAME_FILL `#F6F4EE`, depth 2 uses PAPER, so a subfolder always reads against its parent. The outline follows the folder frame ladder. Inside the frame:
  - a 64-local header band carries the folder name (Display 26 base, `title` family, INK, 16 local left inset, vertically centred, single row with ellipsis and a full-name tooltip);
  - a 1px RULE_LINE separator runs under the header;
  - content follows below, inside 48 local padding.
- **Root and `Folder.md`:** root-folder notes have no frame and sit around the origin. `Folder/Folder.md` is not drawn as a card.
- **Frame gestures:**
  - Drag the header to move the region; one `SetFolderWorld` on release, with the same overlay rules as cards.
  - Click the header to select the folder.
  - Double-click the header to fly-fit it.
  - Drag the frame body to pan; double-click the frame body to create a note in that folder.
- **Subfolders** use the same chrome at their own scale (research SUB_SCALE 0.25 per level) in their hash-chosen slot. Zooming in until a subfolder fills the view makes it the focus with no visual change.
- **Frame LOD:**
  - A frame whose screen rect is under 4 px, or off-screen, is skipped with its whole subtree.
  - A frame under 48 px tall draws its fill and outline only, with no header text.
  - Header text follows the 6 px text floor.
- **Empty folder:** the frame interior is the 960 × 640 default. It shows the empty-folder hint centred at Body 14 base in FAINT, and double-click inside creates the first note there.

### Breadcrumb (focus path)

- **Position:** screen-space, top-left of the canvas, in the slot Phase 2 uses for the selected-title row (`workspace_overlay_rects`: 16 px inset, below the partial-error line when that line shows). The breadcrumb replaces Phase 2's selected-title label; the selected card itself now carries the title.
- **Content:** the vault folder name, then each folder from the root down to the camera focus, separated by ` › ` in FAINT. Segments are 14pt text buttons. The current segment is INK; ancestors are MUTED and underlined on hover. A click flies to that folder; the root segment flies to fit all top-level content.
- **Overflow:**
  - Each segment is cut at 24 characters with `…`, with the full name in the tooltip.
  - If the row is wider than the canvas minus 32 px, middle segments collapse into a single `…` segment whose tooltip lists the hidden path.
  - The root and the current segment always stay visible.

### Undo / redo (CANV-09)

- **Keys:** with the keyboard free on the graph destination, Cmd-Z undoes and Cmd-Shift-Z redoes. When the card `TextEdit` has focus, these keys go to the `TextEdit`'s own undo (research Pitfall 9). Marks no longer receive Cmd-Z on the graph.
- **Feedback:** every undo or redo shows an info notice naming the operation. Nothing to undo or redo: no notice, no sound. An undo conflict shows the error notice and drops that entry.
- **Notices:**
  - Bottom-centre of the canvas, 24 px above its bottom edge. SHEET fill, 1px RULE_LINE, radius 8, 8 × 16 inner margin, 14pt INK text, plus an optional 14pt INK text button (`Undo`).
  - Info notices last 3 s and error notices 6 s; hovering pauses the timer. Notices fade out over 0.2 s.
  - One notice at a time; a new one replaces the old.

### Esc precedence on the graph (extends Phase 2)

1. Palette.
2. The `[[` popup or the description field.
3. A live link drag, card move, or region move (the item snaps back with no write).
4. Edit mode (save is flushed).
5. Any selection (card, edge, or folder).
6. Phase 2's navigation focus clear.

Esc never moves the camera.

### Marks on the canvas

Each frame on `Destination::Graph`, the canvas rect goes into `marks.keep_clear`. Option-drag marks and draw-anywhere do not start over the graph canvas, and no canvas gesture uses Alt (research Pitfall 8). Marks keep working over hosted tools.

---

## Copywriting Contract

| Element | Copy |
|---------|------|
| Primary CTA | `New note` — Cmd-K command in the Commands group; creates a note at the canvas centre in the focus folder and opens it for editing. The gesture equivalent is stated in the empty-state body. |
| Empty state heading (vault with no notes) | This vault is empty |
| Empty state body (vault with no notes) | Double-click anywhere to add your first note, or press Cmd-K and choose New note. |
| Empty folder hint (inside a folder frame) | Empty folder. Double-click here to add a note. |
| Empty card body placeholder (edit mode) | Start writing… |
| Line port tooltip | Drag to connect this line |
| Description field placeholder | Describe this connection |
| Description helper (create / edit) | Enter to connect · Esc to cancel / Enter to save · Esc to cancel |
| Description empty | A connection needs a description. |
| Description forbidden token | Descriptions can’t contain [ ] \| ` %% or <!--. |
| Autocomplete no match | No matches. Try a different search. (same as the Cmd-K palette) |
| Edge context menu | Edit description / Remove connection |
| Loading state | Loading vault… (Phase 2, unchanged) |
| Undo / redo notice | Undid {op}. / Redid {op}. where {op} is one of: create note, move card, resize card, connect, edit description, remove connection, move folder |
| Connection removed notice | Connection removed. [Undo] |
| Error: write failed (Io / Splice / Block) | Couldn’t save that change. Check that the vault folder is writable, then try again. (A moved or resized card or region snaps back.) |
| Error: create failed | Couldn’t create a note here. Check that the folder is writable, then try again. |
| Error: conflict on move / resize / connect / description / remove | This note changed outside Tapestry. It has been reloaded; try again. |
| Error: undo conflict | Can’t undo: a note changed since. Your files were left as they are. |
| Error: link target refused (`SameNote`, `NoLinkAt`, `Link`) | Couldn’t link there. Drop on another note’s paragraph, list item, quote, or table. |
| Conflict strip (editing) | Changed outside Tapestry. Your edits aren’t saved yet. |
| Conflict action 1, idle → armed | Load the file → Discard my edits? |
| Conflict action 2, idle → armed | Keep my version → Replace the file? |
| Destructive confirmation | Load the file: two-step inline confirm (“Discard my edits?”, armed for 3 s, Destructive color), then the unsaved buffer is replaced by the disk text. Keep my version: two-step inline confirm (“Replace the file?”), then the buffer is written over the outside change. Remove connection: no confirm; undoable with Cmd-Z and the notice’s Undo. Undo of create moves the note to `.tapestry/trash/` (recoverable with redo); never shown as a delete. |

Write all copy as above, using curly apostrophes (’), matching Phase 2’s strings. Do not add a persistent gesture hint line on the canvas: Phase 2 keeps the graph free of decorative text, and Phase 3 relies on the empty-state copy, port tooltip, cursors and context menu to make gestures discoverable.

---

## UI Considerations

The probe found 37 applicable states across 9 elements (canvas surface, note cards, in-card editor, `[[` autocomplete, description field, connections and labels, folder frames, breadcrumb, nested sub-worlds). 33 are covered and 4 are backstops; none is unresolved. Copy for empty and error states lives in the Copywriting Contract above; this table references it.

| Category | Element(s) | Status | Resolution / Reason |
|----------|------------|--------|---------------------|
| loading | Canvas surface | ✅ covered | Before the first snapshot, the centred “Loading vault…” status line shows (Phase 2). After that, writes never block: a moved card stays at its overlay rect and an in-flight curve draws at 50% alpha until the write report arrives |
| error | Canvas surface | ✅ covered | A snapshot error with a usable snapshot keeps the Phase 2 partial-error line above the breadcrumb, and the canvas stays editable. Write errors show the 6 s error notice, and the affected card or region snaps back |
| empty | Note cards (vault) | ✅ covered | A ready snapshot with zero notes shows the empty-state heading (Heading 20, `title`, INK) and body (Body 14, MUTED), centred. Double-click still creates a note |
| populated | Note cards | ✅ covered | Every indexed note except `Folder.md` draws as a card at its frontmatter rect, or at its session-memoized computed rect. Cards follow the LOD ladder and the stroke ladder, with the selected card on top |
| partial | Note cards | ✅ covered | Notes without `x/y` use the memoized computed placement, which never jumps when another card is placed (research Pitfall 4). Notes without a body show title and rule only. Unresolved links are tinted FAINT and draw no edge |
| overflow | Note cards | ✅ covered | The body is clipped to the card, with a FAINT `…` at the bottom-right when clipped or past the 4000-character cap. Resizing reveals more; edit mode scrolls |
| zero-one-many | Note cards | ✅ covered | Zero cards: the empty state. One or many: identical card treatment; culling and LOD keep large vaults drawable |
| long-text | Note card title | ✅ covered | Single row with ellipsis at the inner width; full title in the tooltip |
| loading | Note cards (create) | ✅ covered | A double-click creates the card from the pending write: it appears in edit mode once the snapshot with the new file arrives, with no placeholder skeleton |
| error | Note cards (create / move / resize) | ✅ covered | Error notices per the Copywriting Contract; the overlay is dropped and the card returns to its last written rect |
| empty | In-card editor | ✅ covered | An empty body shows the `Start writing…` placeholder in FAINT |
| loading | In-card editor | ✅ covered | Autosave runs in the background with no indicator; typing is never blocked by a pending save |
| error | In-card editor | ✅ covered | A failed save keeps the buffer and shows the write-failed notice. An outside change while dirty shows the conflict strip with its two-step actions |
| partial | In-card editor | ✅ covered | Only the body is editable; frontmatter is never in the buffer. A note larger than the display cap loads its full body only in edit mode |
| long-text | In-card editor | ✅ covered | Text wraps at the stable wrap width and scrolls vertically inside the body; there is no horizontal scroll |
| empty | `[[` autocomplete | ✅ covered | An empty query after `[[` lists notes in `fuzzy_rank`'s empty-query order. A vault with no other notes shows the autocomplete no-match copy |
| loading | `[[` autocomplete | ✅ covered | Ranks against the current snapshot; a refresh mid-typing re-ranks on the next frame and keeps the selection index clamped |
| error | `[[` autocomplete | ✅ covered | A failed insert (the body write fails) keeps the inserted text in the buffer and shows the write-failed notice |
| populated | `[[` autocomplete | ✅ covered | `selectable_label` rows (title plus FAINT folder path), with the first row selected |
| partial | `[[` autocomplete | ✅ covered | Notes with duplicate titles are told apart by their folder path; the inserted link uses `build_link`'s shortest unique path |
| overflow | `[[` autocomplete | ✅ covered | 8 visible rows, then a scroll area; keyboard selection scrolls into view (the Phase 2 WR-08 behavior) |
| zero-one-many | `[[` autocomplete | ✅ covered | Zero: the no-match copy. One or many: the same rows |
| long-text | `[[` autocomplete | ✅ covered | Rows truncate with `…` at the popup width; the full path is in the tooltip |
| empty | Description field | ✅ covered | Submit is blocked, and the empty-description message shows |
| error | Description field | ✅ covered | Forbidden tokens block submit with their message. A rejected write shows the link-refused or conflict notice, and the pending curve is removed |
| partial | Description field | ✅ covered | Whitespace is normalized on submit (`validate_description`); Esc writes nothing |
| long-text | Description field | ✅ covered | The field scrolls horizontally at the caret. The stored description is unlimited; the label cuts at 32 characters with a tooltip |
| overflow | Connection labels | ✅ covered | The 32-character cut with `…`; labels hidden below 8 px; curves culled by `logical_bounding_rect` |
| error | Connections | ✅ covered | Unresolved targets draw no edge. A removal or description-edit failure shows the error notice and leaves the edge as it was |
| empty | Folder frames | ✅ covered | 960 × 640 default interior with the empty-folder hint; double-click inside creates the first note |
| populated | Folder frames | ✅ covered | Frames sized to their content plus 48 padding, with the header band, alternating depth fills, and a hash-placed region or slot |
| zero-one-many | Folder frames | ✅ covered | No folders: root cards only, no frames. One or many: the same chrome, each in its own lattice cell |
| overflow | Breadcrumb | ✅ covered | 24-character segment cut and middle-segment collapse, with root and current always shown |
| populated | Nested sub-worlds at depths 1, 2, 3 | 🧪 backstop | Screenshots at depths 1-3 (`TAPESTRY_VAULT` + `TAPESTRY_GOTO` + `TAPESTRY_SHOT`) show the focused subfolder filling the view, crisp card text, alternating frame fills, and no visible jitter. Logged to HUMAN-QUESTIONS for Kaelen |
| long-text | Card text at extreme zoom | 🧪 backstop | Text at zoom 0.1 → 8 stays crisp and never mesh-scaled. The automated half (`Shape::Text` font size == quantized size) is explicit; the look is checked in the depth screenshots |
| populated | Edit-mode handoff | 🧪 backstop | Entering and leaving edit mode does not shift text (identical `LayoutJob` through the `layouter`). A headless test compares the painted galley rows with the `TextEdit` galley rows; feel is logged for a native check |
| populated | Link drag across folders | 🧪 backstop | A drag from a depth-0 card to a depth-2 card, with zoom mid-drag and edge auto-pan, writes `[[A/B/Note#^id\|desc]]`. The numeric path is unit-tested; native feel is logged for Kaelen |

**Accessibility and input contract:**
- Every state change on the canvas is shown by ink weight or outline, never by color alone. Connections are blue and also have a distinct shape: a curve with a source dot.
- **Keyboard paths:**
  - Cmd-K `New note` creates a note; explorer or Cmd-K selection flies to and selects a card.
  - Enter edits the selected card or the selected edge's description.
  - Delete/Backspace removes the selected edge.
  - Cmd-Z / Cmd-Shift-Z undo and redo.
  - Esc follows the precedence above.
- Making connections needs a pointer, except through `[[` while typing.
- Focus in the editor and description field uses egui's text cursor and selection.
- egui UI zoom (Cmd-+/-) scales the screen-space chrome; world text is unaffected except through `pixels_per_point`, and the galley cache is invalidated when that changes.

---

## Registry Safety

| Registry | Blocks Used | Safety Gate |
|----------|-------------|-------------|
| none | none — native egui; no registries, no new crates (research Package Legitimacy Audit) | not applicable |

---

## Checker Sign-Off

- [ ] Dimension 1 Copywriting: PASS
- [ ] Dimension 2 Visuals: PASS
- [ ] Dimension 3 Color: PASS
- [ ] Dimension 4 Typography: PASS
- [ ] Dimension 5 Spacing: PASS
- [ ] Dimension 6 Registry Safety: PASS — no registries used
- [ ] Dimension 7 Inventory Provenance: PASS — no component inventory; Tool: none

**Approval:** pending
