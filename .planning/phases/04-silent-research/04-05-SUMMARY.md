---
phase: 04-silent-research
plan: "05"
subsystem: canvas-source-actions
status: complete
tags: [research, canvas, keep, dismiss, open-link, undo, ledger]
requires:
  - "04-02: tapestry_research::dismissed::{append, remove, load}, keywords, source_meta::{read, source_key, prompted_target}"
  - "04-03: VaultCmd::CardKept { rel, base_hash, anchor: Option<KeptAnchor> } and CardDismissed { rel, base_hash }"
  - "04-04: SourceCache, CardLook, FooterButton, SourceFooter, paint_footer, openable_url, Space.footers, research fixture, temp_research_vault"
  - "04-01: queue_research / fresh_sources (reads dismissed.jsonl), WriteKind::Research"
provides:
  - "pick::{CardPart::Footer { button }, footer_hit}"
  - "interact::{Op::KeepSource ('keep source'), Op::DismissSource ('dismiss source'), SourceAction { Keep, Dismiss, OpenLink }, SourceAction::of, CanvasIntent::SourceAction, Drag::Footer, WriteKind::Anchor { card }, source_menu_items}"
  - "sources::keep_line(note, query, remembered); paint_footer(.., hovered) underlines the hovered button"
  - "undo::UndoStack::merge_top"
  - "notice::{COPY_SOURCE_KEPT, COPY_SOURCE_DISMISSED}"
  - "Space::{source_action (the one entry point for footer, menu and palette), keep_source, dismiss_source, open_link, SourceOverlay { Kept, Dismissed }, PendingSource { Anchor, Action }, remembered, card menu, provenance_geoms}"
  - "SpaceOutput.open_url; App::ui calls ctx.open_url(OpenUrl::new_tab(url))"
  - "vault_host::{LedgerCmd, LedgerEdit, ledger_edits, apply_ledger}: dismissed.jsonl kept on the vault thread before publish"
affects: [04-06, phase-5-proposals]
tech-stack:
  added: []
  patterns:
    - "A pending overlay per card (Kept or Dismissed) gives the look at once; it clears when a snapshot shows the change, on undo/redo of the file, or when the write fails (snap_back)"
    - "Writes that must never hit a note being typed wait in a pending list, flushed in prepare once no editor or parked editor holds the note and no save for it is in flight"
    - "A deferred follow-up write merges into the undo entry of the edit it completes while that entry is on top"
    - "Side files derived from a Store command (the dismissed ledger) are edited on the vault thread between apply and publish"
key-files:
  created: []
  modified:
    - apps/canvas/src/space/pick.rs
    - apps/canvas/src/space/interact.rs
    - apps/canvas/src/space/mod.rs
    - apps/canvas/src/space/sources.rs
    - apps/canvas/src/space/notice.rs
    - apps/canvas/src/space/undo.rs
    - apps/canvas/src/vault_host.rs
    - apps/canvas/src/main.rs
key-decisions:
  - "keep_line: the remembered caret line when the note's hash still matches and the line is in a Paragraph or ListItem; else the first line of the Paragraph or ListItem with the most distinct keywords(query, 16) found in keywords(block, MAX) (ties: the first); zero shared words gives no anchor"
  - "The remembered line is the editor's caret at the save's settle, clamped to the sent body, plus the frontmatter's newlines (after minus sent); session only, cleared on a root switch"
  - "Keep defers its ^id while the prompting note is open in the editor at all (clean or dirty), parked, or has a save in flight"
  - "A deferred anchor goes as WriteKind::Anchor only after the keep itself has settled (no CardKept, CardDismissed or Restore for the card in flight) and is dropped when the card is suggested again, already anchored, or now points at another note"
  - "Keep and Dismiss failures other than Conflict use the Phase 3 write-failed copy, a refused anchor (LinkRefused) included"
  - "A right-click on a source card selects it (as a right-click on an edge selects the edge) and opens its card menu"
  - "Esc closes an open context menu, edge or card, before anything else on the canvas (UI-SPEC Esc order, level 2); the selection stays"
  - "Open link is offered for any source card with an http(s) URL, suggested or kept, and never keeps the card"
requirements-completed: [RSRCH-04]
duration: 17 min
completed: 2026-10-23
commits: 3
plan_head_before: 563326bb9256e328d742ab8a288516a4d2472e41
actuals:
  tokens: 17200
  tasks: 3
  commits: 3
coverage:
  - deliverable: "Keep from the footer: one CardKept with the anchor on the prompting line, the kept look at once, Source kept. with Undo, undo and redo byte for byte, failures revert the look"
    human_judgment: false
    verification:
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::keep_from_the_footer_end_to_end"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/interact.rs#tests::footer_press_never_moves_or_selects"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::keep_failure_reverts_the_look"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/sources.rs#tests::keep_line_picks_the_paragraph_with_most_query_words"
        status: pass
  - deliverable: "Keep never writes the note being typed: the remembered caret line, the deferred anchor merged into the keep's undo entry, a dropped anchor on undo, Keep on the edited card waits for its save"
    human_judgment: false
    verification:
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::keep_defers_anchor_while_editing"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::keep_uses_the_remembered_caret_line"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::a_pending_anchor_is_dropped_when_the_keep_is_undone"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::keep_on_the_card_being_edited_waits_for_its_save"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/undo.rs#tests::merge_top_adds_files_to_the_last_entry"
        status: pass
  - deliverable: "Dismiss from the footer, the card menu or Delete; the ledger written before publish; never suggested again; Open link only for http(s)"
    human_judgment: false
    verification:
      - kind: test
        ref: "apps/canvas/src/vault_host.rs#tests::ledger_edits_follow_the_command"
        status: pass
      - kind: test
        ref: "apps/canvas/src/vault_host.rs#tests::dismiss_ledger"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::dismiss_from_the_footer_end_to_end"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::delete_dismisses_only_a_selected_suggestion"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::a_dismissed_source_is_not_suggested_again"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::source_card_menu_lists_its_actions"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::open_link_reaches_only_the_web"
        status: pass
  - deliverable: "Keep, Dismiss, undo and Open link tried natively (backstop)"
    human_judgment: true
    verification:
      - kind: manual
        ref: ".context/HUMAN-QUESTIONS.md #41(d)"
        status: pending
---

# Phase 4 Plan 05: Keep, Dismiss and Open link Summary

**Suggestions are now a queue you control.**

- **Keep:** clicking `Keep` turns a suggested card into your note with one `CardKept`. The card goes solid at once, and the `^id` lands on the line that prompted the search. If that note is open in the editor, the `^id` waits until you leave it.
- **Dismiss:** `Dismiss` (footer, card menu, or Delete on a selected suggestion) trashes the card. The vault thread adds its key to `dismissed.jsonl` before the snapshot without it is published, so research never brings it back.
- **Undo:** both are undoable from the notice and with Cmd-Z.
- **Open link:** opens a source's page only when its URL is http or https.

## Performance

- Start: 2026-10-23T02:58:11Z. End: 2026-10-23T03:15Z (about 17 min).
- Tasks: 3 of 3. Files: 8 modified, none created. Commits: 3 task commits.

## Accomplishments

- **Footer clicks.** `CardPart::Footer { button }` comes from `pick::footer_hit`, which reads last frame's footer buttons only when their card is the top item under the pointer. `Space::pick` and `SpacePlace::hit` both use it before `pick::pick`.
  - A primary press arms `Drag::Footer`. A release within 6 px emits `CanvasIntent::SourceAction`. A press that ever strayed 6 px does nothing.
  - A footer press never moves, pans or selects.
  - The cursor over a footer button is `PointingHand`. The hovered button is underlined in its own colour.
- **Keep rule as built (`sources::keep_line`).** It picks the line in this order:
  1. The remembered caret line, while the note's hash matches the last save and that line is in a paragraph or list item.
  2. Otherwise, the first line of the paragraph or list item sharing the most distinct query keywords (`keywords(query, 16)` against `keywords(block, MAX)`). A tie goes to the earlier block.
  3. Otherwise, no anchor.

  Headings, fences, comments and rules are never chosen. With the fixture, `spring embedder graph layout` picks the spring-embedder paragraph (4 words against 2), and `graph drawing` picks the `^g1` paragraph.
- **Remembered caret.** `settle_save` stores `(fnv1a64(after), line)` per note.
  - The line counts the newlines in the frontmatter (`after` minus the sent body) plus those in the body up to the caret. The caret is clamped to the sent body.
  - It is kept for the session only and cleared on a root switch.
- **How the pending writes flush** (`PendingSource`, flushed in `prepare` right after `sync`):
  - `Anchor { card, prompting }`:
    - Keep sends `CardKept` with `anchor: None` while an editor, a parked editor or an in-flight save holds the prompting note.
    - The anchor goes out as `WriteKind::Anchor { card }` once nothing holds that note and no write naming the card is queued or in flight.
    - It uses `keep_line` on the note's current text and the card's current hash.
    - It is dropped when the card is suggested again, already has an id, or points elsewhere. Undoing the keep and a failed keep drop it too.
    - On success it merges into the keep's undo entry while that entry is on top (`UndoStack::merge_top`); otherwise it becomes its own `keep source` entry. It shows no notice on success, and the Phase 3 copy on failure.
  - `Action { rel, action }`: Keep or Dismiss on the card being edited leaves edit mode and runs once that card's save has settled. That way, the frontmatter write uses the new base hash and never conflicts.
- **Pending overlays.** `SourceOverlay::Kept` paints the solid look and a solid edge at once. `Dismissed` takes the card out of the visible list, which hides it from pick and paint, and takes away its provenance edge (`provenance_geoms`). Each overlay clears when:
  - a snapshot shows the change;
  - an undo or redo touches the file;
  - the write fails (`snap_back` covers `CardKept` and `CardDismissed`).
- **Ledger order proof** (`vault_host::apply_queued_writes`):
  - The command kind (`LedgerCmd`) is classified before `store.apply(cmd)` takes the command.
  - After each successful command, `ledger_edits` gives:
    - Append for a dismissed source card;
    - Remove for a `Restore` that brings a source card back;
    - Append for a `Restore` that sends it away again;
    - nothing for any other command.
  - These edits are applied with `dismissed::append` and `remove` on `active.root`, before the batch's `build_snapshot` and `publish`.
  - An IO error is printed and fails nothing.
  - `dismiss_ledger` asserts, inside the `wait_for` predicate, that the first snapshot without the card already finds its key. It then checks that undo removes the key and redo appends it again.
- **Card menu.** A right-click on a source card selects it and opens `response.context_menu` with `source_menu_items`:
  - suggested card: `Keep source`, `Dismiss source`, `Open link`;
  - kept card: `Open link`;
  - `Open link` is hidden for a non-http(s) URL;
  - normal notes get no menu.

  Esc closes an open context menu (edge or card) first and keeps the selection.
- **Delete or Backspace,** with the keyboard free, dismisses a selected suggested card only.
- **Open link** sets `SpaceOutput.open_url` once, only for an http(s) URL. `App::ui` calls `ui.ctx().open_url(egui::OpenUrl::new_tab(url))`.

## Task Commits

1. **Task 1 (tracer): clicking Keep keeps it end to end, and Cmd-Z puts it back**: `33070c2` (feat)
2. **Task 2: Keep remembers the line being written and waits while the prompting note is open**: `1941d63` (feat)
3. **Task 3: Dismiss trashes a suggestion for good, from the footer, the card menu or Delete; Open link**: `77298ee` (feat)

Tracer gate (auto mode): after Task 1, the tracer `<verify>` list was re-run and passed before Task 2 started: the four behavior tests and all `space::` tests (143 passed).

## TDD Gate Compliance

Each task wrote its tests with the code. Before committing, I ran each task's tests against temporary stubs and saw them reach RED, then restored the implementation. Each task was committed once as `feat(04-05)`, following the plan's per-task pathspec commit instructions (as in 04-01 to 04-04). RED evidence:

- **Task 1:** with Keep routed to a no-op, `keep_line` returning `None` and the footer release emitting nothing, all four behavior tests failed (`keep_from_the_footer_end_to_end`, `footer_press_never_moves_or_selects`, `keep_failure_reverts_the_look`, `keep_line_picks_the_paragraph_with_most_query_words`).
- **Task 2:** I stubbed the flush, the anchor deferral, the edited-card deferral, the remembered-line insert and `merge_top`. Then `keep_defers_anchor_while_editing`, `keep_uses_the_remembered_caret_line`, `keep_on_the_card_being_edited_waits_for_its_save`, `a_pending_anchor_is_dropped_when_the_keep_is_undone` and `merge_top_adds_files_to_the_last_entry` failed. The Task 1 tests kept passing.
- **Task 3:** with Dismiss and Open link as no-ops, an empty card menu and empty ledger edits, all seven behavior tests failed.

## Decisions Made

See key-decisions in the frontmatter.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 3 - Naming] `pending_sources` instead of `pending`**
- `Space` already has a `pending: Option<(NavigationTarget, bool)>` field, for the navigation queue, so the plan's `pending: Vec<PendingSource>` is named `pending_sources`. The behavior is as specified.

**2. [Rule 1 - Bug] A deferred anchor waits for the keep to settle**
- **Issue:** The plan's flush rule checks only that "the card is still a kept source card in the current snapshot". Before the keep's report arrives, the snapshot still shows the card as suggested, so the anchor would be dropped.
- **Fix:** An anchor also waits while any write naming the card (`CardKept`, `CardDismissed`, `Restore`) is queued or in flight. A failed keep drops it through `snap_back`.
- **Commit:** `1941d63`

**3. [Rule 1 - Copy] A refused anchor shows the write-failed copy**
- `edit_failure_copy` maps any failure of `KeepSource` or `DismissSource` other than Conflict to `COPY_WRITE_FAILED`. Without this, a `LinkRefused` (for example, a block that cannot take an id) would have shown the Phase 3 "Couldn't link there…" drop copy. The UI-SPEC names only the write-failed and conflict copy for Keep and Dismiss. Covered in `keep_failure_reverts_the_look`.

**4. [Rule 2 - Esc order] Context menus close on Esc first**
- The UI-SPEC Esc order puts an open context menu at level 2. Before this plan, the shell's Esc cleared the selection under an open edge menu, and consuming Esc kept egui's popup from closing itself. `Space::cancel` now closes an open edge or card menu, keeps the selection, and closes the egui popup by id on the next frame. Every Phase 3 test still passes.

**5. Extra coverage and helpers**
- `keep_failure_reverts_the_look` also checks `LinkRefused`.
- `source_card_menu_lists_its_actions` also clicks `Dismiss source` in the painted menu, and checks Esc.
- `open_link_reaches_only_the_web` also covers the suggested card, the user's note and a one-shot handover.
- `UndoStack::top` (test-only) supports the `merge_top` test.
- `Space::source_action` carries `#[allow(dead_code)]` until the 04-06 palette calls it, as 04-01 did for the chip accessors.

**Not done here (by plan):** the Cmd-K `Keep source`, `Dismiss source` and `Open source link` entries are 04-06. The orchestrator's S-kink observation on the kept edge from `^g1` was not touched; it is left for the 04-06 screenshot (#41(e)).

**Impact:** none on scope. Every truth and prohibition has a passing test.

## Coordination

- **Claims:**
  - Ran `tools/claims/claim check`, then `tools/claims/claim add apps/canvas/src/space apps/canvas/src/vault_host.rs apps/canvas/src/main.rs --lock whole -m "04-05 keep, dismiss, open link"`.
  - The only other claims were the ended, dormant core-1e claims on `vault_host.rs`, `main.rs` and `space/mod.rs`. None of those files held foreign uncommitted hunks, so each commit used `# claims-ok`. `git show --stat HEAD` listed only my files every time.
  - I released my claims after Task 3 with `tools/claims/claim release …`, and `space/` now checks free.
- **Human questions:** I appended **#41** to `.context/HUMAN-QUESTIONS.md` (untracked, not committed). It covers:
  - (a) the Keep line rule (A5);
  - (b) a deferred `^id` lost if Tapestry quits before you leave the prompting card (Open Question 2);
  - (c) Delete dismisses with no confirmation (undoable), and Esc now closes menus first;
  - (d) the native checks to try;
  - (e) the S-kink left for verification.

  The one-way `prompted-by: "{rel}#^{id}"` and `^id` convention this plan starts writing into users' vaults is the one logged at **#38** (04-03) and **#36**.
- **Peer files left alone:** `.gsd/dispatch-isolation-sentinel.json`, `.planning/state.json`, `.planning/milestone.lock`, `world/vault/`.

## Suite Results

| Command | Result |
|---|---|
| `cargo test -p tapestry-canvas-app --offline space::tests::keep_` | 5 passed |
| `cargo test -p tapestry-canvas-app --offline space::tests::a_pending_anchor_is_dropped_when_the_keep_is_undone` | ok |
| `cargo test -p tapestry-canvas-app --offline space::interact::tests::footer_press_never_moves_or_selects` | ok |
| `cargo test -p tapestry-canvas-app --offline space::sources::tests::keep_line_` | ok |
| `cargo test -p tapestry-canvas-app --offline space::undo` | 5 passed (`merge_top_adds_files_to_the_last_entry` ok) |
| `cargo test -p tapestry-canvas-app --offline vault_host::tests::ledger_edits_follow_the_command` | ok |
| `cargo test -p tapestry-canvas-app --offline vault_host::tests::dismiss_ledger` | ok |
| `cargo test -p tapestry-canvas-app --offline space::tests::dismiss_from_the_footer_end_to_end` | ok |
| `cargo test -p tapestry-canvas-app --offline space::tests::delete_dismisses_only_a_selected_suggestion` | ok |
| `cargo test -p tapestry-canvas-app --offline space::tests::a_dismissed_source_is_not_suggested_again` | ok |
| `cargo test -p tapestry-canvas-app --offline space::tests::source_card_menu_lists_its_actions` | ok |
| `cargo test -p tapestry-canvas-app --offline space::tests::open_link_reaches_only_the_web` | ok |
| `cargo test -p tapestry-canvas-app --offline space::` | all ok, 0 failed |
| `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline` | all ok, 0 failed. canvas-app 250 passed, 3 ignored (already ignored) |
| `cargo build -p tapestry-canvas -p tapestry-canvas-app --offline` | Finished. 2 warnings, both already present in `vault_host.rs` (`Rescan`, `request_rescan`) |

Acceptance greps:
- `"keep source"` and `"dismiss source"` are in `interact.rs`.
- `COPY_SOURCE_KEPT` and `COPY_SOURCE_DISMISSED` are in `notice.rs` and used in `mod.rs`.
- `pub fn merge_top` appears once in `undo.rs`.
- `Anchor {` (the `WriteKind` variant) is in `interact.rs`.
- `fn ledger_edits` appears once in `vault_host.rs`, with both `dismissed::append(` and `dismissed::remove(`.
- `open_url` is in `main.rs`.

## Known Stubs

None.

## Threat Flags

None. T-04-21 to T-04-24 are mitigated as the register specifies, and each has a passing test:
- T-04-21: `open_link_reaches_only_the_web`, `source_card_menu_lists_its_actions`
- T-04-22: `keep_defers_anchor_while_editing`
- T-04-23: `dismiss_ledger`, `a_dismissed_source_is_not_suggested_again`
- T-04-24: `delete_dismisses_only_a_selected_suggestion`

T-04-25 (no confirmation) is accepted, as the plan says. The only new outward surface is `ctx.open_url`, which is behind `openable_url` (http or https only).

## Next Phase Readiness

The next plan is **04-06** (wave 5): the research chip, the popover, the Cmd-K research and source commands, and the fixture screenshot. It can call `Space::source_action(view, rel, SourceAction::{Keep, Dismiss, OpenLink})` for the palette, and use `CardLook`, `openable_url` and the selection to list the entries.

## Self-Check: PASSED

- All 8 modified files exist.
- Commits `33070c2`, `1941d63` and `77298ee` are on `ws/core`.
- `git rev-list --count 563326b..HEAD` = 3 before this docs commit.
