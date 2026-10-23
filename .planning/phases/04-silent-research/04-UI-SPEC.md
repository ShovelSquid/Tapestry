---
phase: "4"
slug: "silent-research"
status: approved
reviewed_at: "2026-10-22"
shadcn_initialized: false
preset: none
created: "2026-10-22"
---

# Phase 4 — UI Design Contract

> Visual and interaction contract for silent research on the canvas: suggested source cards and how they differ from your own notes until kept, the provenance edge from the prompting note, Keep and Dismiss, the research status chip, and the pause and daily-cap controls.
>
> **Extends `03-UI-SPEC.md`; it does not redefine it.** Every token, size, color, stroke ladder, LOD rule, notice, undo and Esc rule there still holds. This file only adds what Phase 4 needs.
>
> Sources:
> - `04-CONTEXT.md` (integration points; everything else at Claude's discretion).
> - `ROADMAP.md` Phase 4 success criteria and planning notes; `REQUIREMENTS.md` RSRCH-01..06.
> - The finished headless core: `.planning/streams/research.md` (contract), `.planning/streams/research/DONE.md`, D-R1..D-R10.
> - `crates/research/src/worker.rs` (`ResearchStatus`, `ResearchOut`) and `crates/research/src/place.rs` (`plan_sources`: 3 cards per trigger, `place_free` to the right of the prompting card, in its folder).
> - `crates/source-meta/src/lib.rs` (frontmatter keys `source`, `url`, `doi`, `openalex`, `arxiv`, `referenced-works`, `query`, `found`, `prompted-by`, `suggested`; body `# {title}`, abstract, `Source: {url}`).
> - `.planning/research/FEATURES.md` (distinct "suggested" state, provenance on every card, quiet chip and never a modal, Keep/Dismiss with a persistent ledger).
> - Existing app code: `apps/canvas/src/space/{cards,edges,notice,mod}.rs`, `apps/canvas/src/shell.rs`, `apps/canvas/src/main.rs` constants.
>
> Mode: unattended. No questions were asked. Choices Kaelen may want to change are logged as HUMAN-QUESTIONS #35.

---

## Design System

| Property | Value |
|----------|-------|
| Tool | none — native Rust/egui UI; no web design system |
| Preset | not applicable |
| Component library | egui 0.36.2 primitives only, as in Phase 3. New uses: `epaint::Shape::dashed_line` over points from `epaint::tessellator::path::rounded_rectangle` (dashed card outline) and from `CubicBezierShape::flatten` (dashed provenance edge), both verified present in epaint 0.36.2. `Area` + `Frame::popup` for the research popover, `checkbox` for pause, `DragValue` for the daily cap, `Response::context_menu` for the source-card menu (the same mechanism as the Phase 3 edge menu) |
| Icon library | none; painted shapes only (dots, rings, pause bars, dashes) |
| Font | Unchanged from Phase 3: proportional for body, labels and chrome; `title` family via `crate::title(size)` for card titles |

No component inventory: `Tool: none`, so there is no installed design-system package to enumerate.

**Primary visual anchor:** unchanged. The user's own note cards stay the focal layer. Suggested source cards are deliberately quieter than your notes: a dashed outline, a "Suggested" footer, and a dashed provenance edge. Kept source cards take the solid outline of a normal card. The status chip is peripheral (top-right, small, no color, no animation). Research never moves the camera, never opens a modal, and never takes focus.

---

## Spacing Scale

The same seven tokens as Phase 3 (xs 4, sm 8, md 16, lg 24, xl 32, 2xl 48, 3xl 64). Screen-space values are egui points. World-space values are local units, scaled by the folder's px-per-local at draw time.

| Token | Value | New Phase 4 usage |
|-------|-------|-------------------|
| xs | 4px | Status-chip vertical padding; gap between the footer hairline and the footer row; footer-button hit padding |
| sm | 8px | Status-chip horizontal padding; dot-to-label and label-to-counter gaps in the chip; gap from the body to the footer hairline; gap between `Keep` and `Dismiss`; popover gap below the chip; row gap inside the popover |
| md | 16px | Chip inset from the canvas top and right edges; popover inner margin; minimum gap between the breadcrumb and the chip |
| lg | 24px | Notices, unchanged |
| xl | 32px | Unchanged |
| 2xl | 48px | Unchanged |
| 3xl | 64px | Unchanged |

**World-space geometry for source cards (local units, before zoom):**

| Element | Value | Note |
|---------|-------|------|
| Source card default size | 230 × 240 | Width matches `CARD_W`. The height replaces `CARD_H` (150) for source cards only, so that after the `# {title}` line the abstract still shows. This needs `plan_sources` to place source cards at `SOURCE_H = 240` (a small integration change to `crates/research`; tests updated alongside) |
| Footer row height | 20 | Label 12 × 1.4 = 16.8, in a 20 row |
| Footer block | 8 gap + 1px RULE_LINE hairline (inset 12 both sides) + 4 gap + 20 row, above the 12 bottom padding | The body area (`body_area`) of a source card ends 33 local above the bottom padding. The in-card editor uses the same reduced area, so the edit-mode handoff stays pixel-identical |
| Card padding, title row, rule, radius | Unchanged (12, 24, 1px INK, 12 clamped 2..14) | |

**Screen-space geometry (fixed, regardless of zoom):**

| Element | Value |
|---------|-------|
| Status chip | Height 28 (4 + 20 + 4); horizontal padding 8; corner radius 14 (a full pill); top-right of the canvas rect, 16 in from the top and the right |
| Chip dot | Radius 4 (8 diameter), centred vertically |
| Research popover | Width 280; 16 inner margin; anchored 8 below the chip, right edge aligned with the chip's right edge |
| Daily-cap field | `DragValue`, 56 wide |
| Dashed outline / dashed edge | Dash 6, gap 4 |

**Exceptions:**
- The 1px hairlines, the stroke ladders and edge widths are as in Phase 3.
- Footer text buttons (`Keep`, `Dismiss`, `Open link`) are pointer targets smaller than 44 px. Each has a full keyboard and menu alternative (see Interaction Contract), the same as the Phase 3 canvas targets.
- **Breadcrumb width:** while the chip shows, the breadcrumb's overflow rule measures against `canvas width − 32 − chip width − 16` instead of `canvas width − 32`, so the two never overlap.

---

## Typography

Unchanged: four sizes and two weights, exactly the Phase 3 set. Phase 4 adds no size and no weight.

| Role | Size | Weight | Line Height | New Phase 4 uses |
|------|------|--------|-------------|------------------|
| Label | 12pt | Regular (400) | 1.4 | World: the source-card footer (`Suggested`, `Keep`, `Dismiss`, provider and date, `Open link`). Screen: the chip counter (`12/30`), the popover's secondary lines, the provenance tooltip's secondary lines |
| Body | 14pt | Regular (400) | 1.5 | Screen: the chip label, the popover's status sentence, the `Pause research` checkbox, the `Searches per day` label and its field. World: source-card body text, as for every card |
| Heading | 20pt | Semibold (600), `title` family | 1.2 | World: source-card title (the note title, as for every card) |
| Display | 26pt | Semibold (600), `title` family | 1.2 | Unused in Phase 4 |

Rules:
- **Footer text** is world-space: 12 base × px-per-local, quantized as in Phase 3. It follows the 6 px text floor. The footer buttons are drawn and clickable only when the footer's quantized size is at least 9 px. Between 6 and 9 px the footer shows only its left text.
- **Source-card body is raw markdown, as for every card.** It is not restyled, so the body starts with the `# {title}` line, then the abstract, then `Source: {url}`. Hiding the heading would make text jump on entering edit mode, which breaks the Phase 3 handoff rule. The 240 height is what keeps the abstract visible instead. Rendered previews stay deferred (V2-03).
- **Untrusted text:** titles, abstracts and URLs come from external providers. They are laid out as plain text only. Nothing in them is interpreted as markup, a link target, or a command.

---

## Color

No new colors. Phase 4 reuses the Phase 3 palette and extends only the accent's reserved list.

| Role | Value | Usage |
|------|-------|-------|
| Dominant (60%) | `#FAF9F5` PAPER | Canvas ground, unchanged |
| Secondary (30%) | `#FFFEFB` SHEET, `#F6F4EE` FRAME_FILL, `#E4E1D9` RULE_LINE | Source cards (SHEET fill, suggested or kept); status chip and popover (SHEET fill); chip idle outline, footer hairline and popover separator (RULE_LINE) |
| Accent (10%) | `#4A7FC1` LINK | Connection elements only: Phase 3 items 1-6, plus item 7 below |
| Destructive | `#B42318` | Unchanged: the armed conflict-strip actions only. Dismiss is undoable, so it is not destructive-colored |

**Accent reserved for** (the Phase 3 list, unchanged, plus one entry):
1. Connection curves.
2. The filled source-line dot.
3. The hollow line port.
4. The live link-drag curve, the drop-target outline and the target-block bar.
5. Resolved link spans in body text.
6. The source-row tint during a link drag.
7. **New: provenance edges** from a prompting note to the source cards it found: dashed LINK while the card is suggested, solid LINK once it is kept.

Nothing else uses LINK. In particular, the status chip, its dot, the footer buttons and the suggested state use ink weight, dashes and words, never color.

**Source-card stroke ladder** (screen px, constant across zoom; the colors and widths of the Phase 3 ladder):

| State | Suggested card | Kept source card |
|-------|----------------|------------------|
| Idle | 1.2 MUTED, dashed 6/4 | 1.2 MUTED, solid (same as any card) |
| Hover | 1.6 INK, dashed | 1.6 INK, solid |
| Selected | 2.0 INK, dashed | 2.0 INK, solid |
| Editing | 2.0 INK, dashed, plus the text cursor | 2.0 INK, solid |
| Drop target during a link drag | 2.0 LINK, solid (as Phase 3) | 2.0 LINK, solid |
| 8 – 40 px tall (title-only LOD) | dashed 1.2 MUTED | solid ladder |
| Below 8 px (block LOD) | 1px FAINT outline rect, no fill (min 2 × 2) | filled FAINT rect (as Phase 3) |

**Status chip colors:**
- Fill SHEET.
- Outline: 1.0 RULE_LINE when idle, 1.2 MUTED on hover, 1.6 INK while the popover is open (the Phase 3 folder-frame ladder).
- Label MUTED, except INK in the three attention states (Offline, provider limit reached, Out of searches).
- Counter FAINT.

---

## Interaction Contract

All canvas input still goes through the one canvas response and `pick(screen_pos) -> Hit`. Phase 4 adds hits for the footer buttons (keep, dismiss, open link, each carrying the card's `rel`). It adds no second `interact` over the canvas. The chip and the popover are screen-space egui widgets outside the canvas pick, like the breadcrumb.

### What counts as a source card

A note is a source card when `tapestry_source_meta::read(&note.text)` is `Some`. It is **suggested** when `meta.suggested` is `true`, and **kept** otherwise. Nothing else changes a card's look. Source cards remain ordinary `.md` notes: they appear in the explorer, the Cmd-K palette and `[[` autocomplete, and connections can be made to and from them.

### Arrival (RSRCH-03)

- When a `ResearchOut::Write` batch is applied, its `CreateNote` commands go through `VaultHost::write` as one batch. The new cards appear on the next snapshot at their written rects, to the right of the prompting card in its folder (`plan_sources`), with no animation.
- There is no notice, no sound, no camera move and no focus change. The card being edited keeps the keyboard and its text, and research never writes to it.
- The chip label reads `Found {n} sources` (or `Found 1 source`) for 8 s after a batch that created at least one card, then returns to its status label. A batch that created nothing (every hit was already present or dismissed) changes nothing.
- **Placement:** source cards go in the prompting note's folder, not a `Sources/` subfolder. A subfolder renders at 0.25 scale in a hash-chosen slot away from the note, which would break "near the prompting note". This is what the built core does (HUMAN-QUESTIONS #29(b)). The ROADMAP's "sources subfolder" note is superseded for this phase.

### Suggested source card (full LOD, ≥ 40 px tall)

Top to bottom:
1. 12 padding.
2. Title row: 20 base, `title` family, INK, one row with ellipsis; the full title in the hover tooltip.
3. 4 gap, then the 1px INK rule.
4. 8 gap, then the body (raw markdown, MUTED, clipped, with the FAINT `…` when cut).
5. The footer block:
   - 8 gap, then the 1px RULE_LINE hairline inset 12.
   - 4 gap, then the footer row:
     - Left: `Suggested` (12 base, FAINT).
     - Right, right-aligned: `Keep` (12 base, INK), then 8 gap, then `Dismiss` (12 base, MUTED).
     - Buttons are underlined on hover and use the `PointingHand` cursor.
6. 12 padding.

The outline is dashed (see the stroke ladder).

### Kept source card

- Same layout as a suggested card, with a solid outline.
- Footer left: `{Provider} · {Mon D}` in 12 base FAINT, for example `OpenAlex · Oct 22`. The date is the `found` time in local time.
- Footer right: `Open link` (12 base, MUTED, underlined on hover).
- No `Keep` or `Dismiss`. A kept card is the user's note.

Provider display names: `openalex` → OpenAlex, `arxiv` → arXiv, `wikipedia` → Wikipedia, `duckduckgo` → DuckDuckGo, `tavily` → Tavily. Any other value shows as stored.

### Provenance tooltip (RSRCH-03 provenance)

Hovering the footer's left text (`Suggested` or `{Provider} · {date}`) shows a tooltip:
- Line 1, 14pt INK: `Found by {Provider}`.
- Then 12pt MUTED lines:
  - `Search: “{query}”`
  - `For: {prompting note title}`
  - `{Mon D, HH:MM}` (local time)
  - `{url}`
- Every line is cut at 80 characters with `…`.
- If `prompted-by` no longer resolves to a note, the `For:` line reads `For: a note that was moved or deleted`.

### Keep, Dismiss and Open link

| Action | Pointer | Menu | Keyboard |
|--------|---------|------|----------|
| Keep | Click `Keep` in the footer | Right-click the card → `Keep source` | With the suggested card selected: Cmd-K → `Keep source` |
| Dismiss | Click `Dismiss` in the footer | Right-click → `Dismiss source` | With the suggested card selected: Delete / Backspace, or Cmd-K → `Dismiss source` |
| Open link | Click `Open link` in a kept card's footer | Right-click any source card → `Open link` | Cmd-K → `Open source link` (with a source card selected) |

- **Footer clicks:** a press on a footer button never starts a card move or a selection change. It acts on release within egui's 6 px click distance.
- **Context menu:** only source cards get a card context menu. Normal cards still have none.
  - Suggested card: `Keep source`, `Dismiss source`, `Open link`.
  - Kept card: `Open link`.
- **Keep:**
  - Emits `VaultCmd::CardKept` (CR-1: it clears `suggested`). The card switches to its kept look at once as a pending overlay. If the write fails, it reverts and the write-failed notice shows.
  - Then it puts the `^id` on the prompting line and records it in `prompted-by` as `{rel}#^{id}`, through the shared link builder, which reuses an existing `^id`. If the prompting note is open in the in-card editor, this write waits until edit mode exits (never mid-keystroke). The card is already kept meanwhile.
  - **Which line:** the planner chooses. Recommended: the paragraph holding the edit cursor at the last edit before the trigger, remembered by the host for the session. Otherwise, the paragraph with the most query keywords.
  - The `^id` is written only on Keep, never on idle. A dismissed suggestion therefore leaves the user's note untouched.
  - Info notice: `Source kept.` with `Undo`. The undo op label is `keep source`. Undo restores `suggested: true` and removes an `^id` only if this keep created it.
- **Dismiss:**
  - Emits `VaultCmd::CardDismissed` (CR-2: it trashes the note to `.tapestry/trash/`, the host appends `{"key": "<source_key>"}` to `.tapestry/research/dismissed.jsonl`, then sends a `Snapshot`).
  - The card disappears at once (pending overlay) along with its provenance edge.
  - Info notice: `Source dismissed. It won’t be suggested again.` with `Undo`. The undo op label is `dismiss source`. Undo restores the note from trash and removes its key from the dismissed set, so it may be suggested again.
  - Dismissing has no confirmation, because it is undoable and the trash is recoverable.
- **Open link:**
  - Opens `meta.url` with `ctx.open_url(OpenUrl::new_tab(url))`, only when the scheme is `http` or `https`.
  - Any other scheme shows nothing to open: the menu item and footer button are hidden.
  - Opening a link does not keep the card.
- **Only Keep keeps.** Moving, resizing, editing the text of, or connecting to a suggested card leaves it suggested. Editing a suggested card is allowed, and its dashed outline stays while editing.

### Provenance edge (the link drawn from the prompting note)

- One edge for each source card whose `prompted-by` resolves to a note. It runs from the prompting note's card to the source card, using the Phase 3 edge geometry: facing sides, with the control offset `max(|dx|/2, 40)`.
- **Suggested card:** dashed LINK (dash 6, gap 4), 1.3 px. It leaves the prompting card's facing side at its vertical centre, with no source dot and no label.
- **Kept card:** solid LINK, 1.3 px, no label. When `prompted-by` carries `#^id` and that line is visible at full LOD, it leaves from that line's row with the filled LINK source dot, exactly like a Phase 3 connection. Otherwise it leaves from the card's vertical centre with no dot.
- **Not interactive:** provenance edges have no hover state, no selection, no tooltip and no menu, and `pick` ignores them. They are written by Keep and removed by Dismiss, nothing else.
- LOD, culling and draw order follow Phase 3: frames, then edges (provenance edges with the others), then cards, then ports and labels.
- No edge is drawn when `prompted-by` does not resolve.

### Status chip (RSRCH-05)

- **Visibility:** it shows on `Destination::Graph` once the vault's first snapshot is ready and the research worker has started. It is hidden while the vault is loading, on hosted tools, and when no vault is open. Research keeps running while a tool is full-window.
- **Content:** dot, 8 gap, label (14 MUTED or INK), 8 gap, counter `{today}/{cap}` (12 FAINT), always shown.
- **States:**

| `ResearchStatus` | Dot | Label | Label color |
|------------------|-----|-------|-------------|
| `Idle` | Hollow ring, 1.2 MUTED | `Research idle` | MUTED |
| `Searching` | Filled INK | `Searching…` | MUTED |
| `Paused` | Two MUTED bars, each 2 × 8, 2 apart | `Paused` | MUTED |
| `Offline` | Filled MUTED | `Offline` | INK |
| `ProviderExhausted(p)` | Filled MUTED | `{Provider} limit reached` | INK |
| `OutOfSearches` | Filled MUTED | `Out of searches` | INK |
| Transient, after a batch with new cards (8 s, shows over `Idle` only) | Hollow ring, 1.2 MUTED | `Found {n} sources` / `Found 1 source` | MUTED |

- **No animation.** The dot never pulses and the label never animates, so the chip asks for no extra repaints. It updates when `ResearchOut::Status` or `Counters` arrives, and the worker's `wake` already requests a repaint.
- **Tooltip** on hover: `Research settings`.
- **Click:** toggles the research popover.

### Research popover (pause and daily cap)

Screen-space `Area`, `Frame::popup`, width 280, 16 inner margin, 8 below the chip. Rows, top to bottom, 8 apart:
1. **Status sentence:** 14 INK, wrapped. The copy for each state is in the Copywriting Contract.
2. **Usage line:** 12 FAINT, `{today} of {cap} searches used today. Resets at midnight.`
3. **Pause:** checkbox `Pause research` (14). It sends `ResearchIn::Pause(bool)` on change.
4. **Daily cap:** the label `Searches per day` (14 MUTED) on the left, and a `DragValue` on the right.
   - The field is 56 wide, range 1..=100, integer, default 30.
   - It sends `ResearchIn::SetDailyCap(n)` when it is released, or on Enter when typed.
   - Lowering the cap to at or below today's count turns the status to `Out of searches` straight away.
5. **Waiting suggestions** (only when at least one suggested source card exists in the vault): 12 FAINT `{n} suggested sources waiting` (or `1 suggested source waiting`), then a 12pt INK text button `Show`.
   - `Show` flies (Phase 3 fly-to) to the most recently found suggested card and selects it.
6. 8 gap, then a 1px RULE_LINE hairline, then 8 gap.
7. **Disclosure:** 12 FAINT, wrapped: `Keywords from what you write are sent to free services: OpenAlex, arXiv, Wikipedia and DuckDuckGo. Nothing is ever paid for.` When `TAVILY_API_KEY` is set, the list reads `OpenAlex, arXiv, Wikipedia, Tavily and DuckDuckGo`.

**Closing:** the popover closes on a click outside, on Esc, or when the chip is clicked again. Opening it never takes keyboard focus from the in-card editor unless the user clicks into the field.

**Cmd-K commands** (Commands group):
- `Pause research` or `Resume research` (the label follows the current state).
- `Research settings…`: opens the popover.
- `Keep source`, `Dismiss source` and `Open source link`: listed only while a matching source card is selected.

### Explorer

Suggested source cards appear in the explorer like any note, with their row label in FAINT. Kept source cards look like normal rows. There is no other explorer change.

### Esc precedence on the graph (updates the Phase 3 list)

1. Palette.
2. The `[[` popup, the description field, the research popover, or an open context menu.
3. A live link drag, card move or region move.
4. Edit mode.
5. Any selection.
6. Phase 2's navigation focus clear.

### Undo / redo

Keep and Dismiss are canvas undo entries (CANV-09). They use the Phase 3 notice behavior: info notices last 3 s, with `Undo`, `Undid {op}.` and `Redid {op}.`. The two new op labels are `keep source` and `dismiss source`. Research-created cards are not undo entries: a source the user does not want is dismissed.

### Never blocking (RSRCH-06)

- The UI thread only does `try_recv` on `Research.rx` and non-blocking sends on `Research.tx`.
- `Edited` is fed from the 03-06 editor's autosave path, not per keystroke.
- A stalled provider shows only as `Searching…` in the chip for up to the 15 s request timeout, then the next status. Frames keep drawing and input keeps working throughout.

---

## Copywriting Contract

| Element | Copy |
|---------|------|
| Primary CTA | `Keep` — footer button on a suggested source card (also `Keep source` in the card menu and Cmd-K) |
| Secondary actions | `Dismiss` (footer) / `Dismiss source` (menu, Cmd-K); `Open link` (footer, menu) / `Open source link` (Cmd-K) |
| Suggested footer label | Suggested |
| Kept footer label | {Provider} · {Mon D} (e.g. OpenAlex · Oct 22) |
| Provenance tooltip | Found by {Provider} / Search: “{query}” / For: {prompting note title} / {Mon D, HH:MM} / {url} |
| Provenance tooltip, prompting note gone | For: a note that was moved or deleted |
| Chip labels | Research idle · Searching… · Paused · Offline · {Provider} limit reached · Out of searches · Found {n} sources / Found 1 source |
| Chip tooltip | Research settings |
| Popover status: idle | Research is on. When the topic of the note you’re writing changes, new sources appear next to it. |
| Popover status: searching | Searching free sources… |
| Popover status: paused | Research is paused. Nothing is searched until you resume. |
| Popover status: offline | Can’t reach any source right now. Research tries again after your next pause in writing. |
| Popover status: provider exhausted | {Provider} has reached its free limit, so research is using the remaining sources. It switches back when the limit resets. |
| Popover status: out of searches | You’ve used today’s searches. Raise the limit below, or research resumes at midnight. |
| Popover usage line | {today} of {cap} searches used today. Resets at midnight. |
| Pause control | Pause research |
| Cap control label | Searches per day |
| Waiting suggestions | {n} suggested sources waiting / 1 suggested source waiting · Show |
| Disclosure | Keywords from what you write are sent to free services: OpenAlex, arXiv, Wikipedia and DuckDuckGo. Nothing is ever paid for. (Tavily is added to the list when its key is set.) |
| Empty state (no source cards yet) | No dedicated empty state. The canvas shows the user’s notes; the chip reads `Research idle` and the popover’s idle sentence explains what will happen. The Phase 3 empty-vault copy is unchanged |
| Cmd-K commands | Pause research / Resume research · Research settings… · Keep source · Dismiss source · Open source link |
| Keep notice | Source kept. [Undo] |
| Dismiss notice | Source dismissed. It won’t be suggested again. [Undo] |
| Undo / redo notice ops | keep source, dismiss source (in the Phase 3 `Undid {op}.` / `Redid {op}.` pattern) |
| Error: keep or dismiss write failed | Couldn’t save that change. Check that the vault folder is writable, then try again. (the Phase 3 write-failed copy; the card reverts) |
| Error: keep or dismiss conflict | This note changed outside Tapestry. It has been reloaded; try again. (Phase 3 conflict copy) |
| Error: research cards could not be written | Couldn’t add the sources research found. Check that the vault folder is writable. (6 s error notice, once per failed batch) |
| Destructive confirmation | Dismiss source: no confirmation. It is undoable from the notice and with Cmd-Z, and the note goes to `.tapestry/trash/`. There are no other destructive actions in this phase |

Use curly apostrophes and quotes (’ “ ”), as in Phases 2 and 3. Do not add a persistent hint line on the canvas. Offline, provider limit and cap states are shown only in the chip and the popover, never in a notice or a modal.

---

## UI Considerations

The probe found 32 applicable states across 8 elements: the suggested source card, the kept source card, the provenance edge, the card footer actions, the status chip, the research popover (form), the source-card context menu, and the explorer rows. 28 are covered and 4 are backstops; none is unresolved. Empty and error copy lives in the Copywriting Contract; this table references it.

Applicable state considerations resolved: 28 covered, 4 backstop, 0 unresolved.

| Category | Element(s) | Status | Resolution / Reason |
|----------|------------|--------|---------------------|
| loading | Suggested source card (arrival) | ✅ covered | Cards appear on the snapshot after the `Write` batch, with no skeleton and no animation. The chip reads `Searching…` while a search runs, then `Found {n} sources` for 8 s |
| populated | Suggested source card | ✅ covered | 230 × 240 SHEET card with a dashed outline, the title, the INK rule, the raw body (heading, abstract, `Source:` line) and the footer `Suggested · Keep · Dismiss`, placed right of the prompting card by `plan_sources` |
| partial | Suggested source card | ✅ covered | An empty abstract leaves only the heading and `Source:` lines (`source_meta::render`). An empty title becomes `Untitled source`. A missing `found` hides the date line in the tooltip. A missing or non-http(s) URL hides `Open link` |
| overflow | Suggested source card body | ✅ covered | The body is clipped above the footer block, with the Phase 3 FAINT `…`. Resizing reveals more |
| long-text | Source card title | ✅ covered | One row with ellipsis; the full title in the tooltip. File names are already capped by `source_meta::file_name` |
| long-text | Provenance tooltip | ✅ covered | Each line is cut at 80 characters with `…` (query, prompting title, URL) |
| zero-one-many | Source cards per trigger | ✅ covered | 0 new cards: nothing changes, and the chip stays on its status. 1-3 new cards (`CARDS_PER_TRIGGER` = 3): placed by `place_free` without overlap, with `Found 1 source` / `Found {n} sources` |
| error | Source card creation | ✅ covered | A failed batch write shows the research-cards error notice once. The worker is not retried for that batch, and the next trigger proceeds normally |
| populated | Kept source card | ✅ covered | Solid stroke ladder; footer `{Provider} · {Mon D}` and `Open link`; it behaves as any note from then on |
| partial | Kept source card | ✅ covered | An unknown provider string shows as stored. When the `^id` write is deferred (the prompting note is being edited), the card is kept already and the edge stays at the card centre until the write lands |
| loading | Keep / Dismiss | ✅ covered | The pending overlay switches the look at once (kept style, or hidden). The write runs through the serialized host without blocking |
| error | Keep / Dismiss | ✅ covered | The overlay reverts and the Phase 3 write-failed or conflict notice shows (Copywriting Contract) |
| populated | Provenance edge | ✅ covered | Dashed LINK 1.3 px for suggested cards and solid for kept ones. Kept edges leave from the anchored line with a source dot when `#^id` is present |
| error | Provenance edge | ✅ covered | When `prompted-by` does not resolve, no edge is drawn and the tooltip says the note was moved or deleted |
| zero-one-many | Provenance edges from one note | ✅ covered | Several edges from one prompting note fan out from the same side point (suggested) or from their lines (kept), like Phase 3 multi-link fans |
| overflow | Provenance edges | ✅ covered | Phase 3 culling and LOD: when both ends are below 8 px, the curve draws at 1.0 px and 40% alpha, keeping its dash state |
| loading | Status chip | ✅ covered | Hidden until the first snapshot is ready and the worker has started (the worker waits for the first snapshot anyway) |
| populated | Status chip | ✅ covered | Each of the six `ResearchStatus` values plus the transient `Found…` label maps to one dot form and one label (state table above) |
| error | Status chip | ✅ covered | Offline, provider limit and out of searches show as INK labels with a filled MUTED dot, never as a notice or a modal |
| long-text | Status chip | ✅ covered | The longest label (`Wikipedia limit reached`; DuckDuckGo is the last resort and is never named) plus the counter fits in about 230 px. The breadcrumb's overflow width is reduced by the chip width plus 16, so they never overlap |
| empty | Research popover | ✅ covered | With zero searches today, the usage line reads `0 of {cap} searches used today…`. The waiting-suggestions row is hidden when none exist |
| loading | Research popover | ✅ covered | Values come from the last `Status` / `Counters` messages. A cap change shows the new value at once and is persisted by the worker |
| error | Research popover | ✅ covered | The status sentence carries the offline, limit and cap explanations with their next step (Copywriting Contract) |
| partial | Research popover | ✅ covered | When the Tavily key is absent, the disclosure lists only the four keyless providers. When `Counters` has not arrived yet, the usage line shows `0 of 30` from the persisted defaults |
| long-text | Research popover | ✅ covered | Sentences wrap at the 248 px inner width (280 − 2 × 16); there is no horizontal scroll |
| populated | Source-card context menu | ✅ covered | Suggested: `Keep source`, `Dismiss source`, `Open link`. Kept: `Open link`. Items whose action is unavailable (no http(s) URL) are hidden |
| empty | Explorer rows | ✅ covered | No source cards: the explorer is unchanged |
| populated | Explorer rows | ✅ covered | Suggested source rows are FAINT; kept rows are normal |
| populated | Suggested vs kept vs own note, side by side | 🧪 backstop | Screenshot from a fixture vault holding one own note, two suggested and one kept source card (`TAPESTRY_VAULT` + `TAPESTRY_GOTO` + `TAPESTRY_SHOT`). It should show the dashed outline and dashed edge, the solid kept card with its line-anchored edge, and the footers. Logged to HUMAN-QUESTIONS for Kaelen |
| loading | No frame stall under a stalled provider | 🧪 backstop | An app-level headless test drives frames while a mock `Http` stalls. Every frame returns within budget, and input (a card drag) is processed throughout. The native feel is logged |
| populated | Live providers end to end | 🧪 backstop | Agent-run live smoke: typing a topic in a fixture vault yields real source cards from OpenAlex, arXiv or Wikipedia. Results are logged to HUMAN-QUESTIONS, not gated on a person |
| long-text | Footer at extreme zoom | 🧪 backstop | Footer text follows the 6 px floor, and the buttons appear only at 9 px or more (automated size check). The look is checked in the fixture screenshot |

**Accessibility and input contract:**
- Suggested vs kept is never shown by color alone. It is shown by the dashed outline, the dashed edge and the word `Suggested`.
- Chip states differ by dot shape, label text and ink weight.
- **Keyboard paths:**
  - Cmd-K `Pause research` / `Resume research` and `Research settings…`.
  - With a suggested card selected: Cmd-K `Keep source`, Delete / Backspace or Cmd-K `Dismiss source`, and Cmd-K `Open source link`.
  - Cmd-Z / Cmd-Shift-Z undo and redo Keep and Dismiss.
  - Esc closes the popover (precedence above).
- The popover's checkbox and `DragValue` take egui keyboard focus normally once clicked or tabbed into.
- egui UI zoom scales the chip and the popover; world text follows Phase 3.

---

## Registry Safety

| Registry | Blocks Used | Safety Gate |
|----------|-------------|-------------|
| none | none — native egui; no registries; no new crates in `apps/canvas` (the research crate's dependencies were vetted in stream S1) | not applicable |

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
