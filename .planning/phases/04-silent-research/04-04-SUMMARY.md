---
phase: 04-silent-research
plan: "04"
subsystem: canvas-source-cards
status: complete
tags: [research, canvas, source-cards, provenance, explorer, ui]
requires:
  - "04-01: research cards arrive through the Space outbox"
  - "04-02: SOURCE_H 240, neutralized provider text, prompted_target, clock::local_offset_ms"
provides:
  - "space::sources::{CardLook, SourceCache { refresh, get, look, iter }, FOOTER_* consts (FOOTER_LOCAL 33), DASH 6, DASH_GAP 4, BUTTON_MIN_PT 9, dashed_outline, FooterButton, SourceFooter, paint_footer, provider_name, footer_label, tooltip_lines, cut, TOOLTIP_MAX_CHARS 80, openable_url, local_offset, ProvenanceGeom, build_provenance, provenance_shapes}"
  - "cards::body_area_with(d, footer_local); paint_card(.., look: CardLook)"
  - "edges::{provenance_ends, ProvenanceEnds}"
  - "Space.sources (per snapshot) and Space.footers (per frame, for 04-05 footer clicks)"
  - "shell::suggested_rows; ExplorerState::suggested (per generation)"
  - "test_support::{research_fixture_root, research_view, research_view_with, temp_research_vault, Headless::clipped_frame}"
  - "apps/canvas/tests/fixtures/research-vault (one own note, one kept, two suggested)"
affects: [04-05, 04-06, phase-5-proposals]
tech-stack:
  added: []
  patterns:
    - "Per-snapshot view model held by Arc pointer (SourceCache), never parsed per frame"
    - "Body area shared by painter and editor through one function with a footer offset"
    - "Provenance curves share the Phase 3 edge slot and End rules but never enter self.edges"
key-files:
  created:
    - apps/canvas/src/space/sources.rs
    - apps/canvas/tests/fixtures/research-vault/Topic/Graphs.md
    - apps/canvas/tests/fixtures/research-vault/Topic/Force-directed graph drawing.md
    - apps/canvas/tests/fixtures/research-vault/Topic/Spring embedder.md
    - apps/canvas/tests/fixtures/research-vault/Topic/Graph drawing.md
  modified:
    - apps/canvas/src/space/cards.rs
    - apps/canvas/src/space/edges.rs
    - apps/canvas/src/space/mod.rs
    - apps/canvas/src/space/test_support.rs
    - apps/canvas/src/shell.rs
key-decisions:
  - "A suggested card's dashed outline follows the full stroke ladder (hover 1.6 INK, selected 2.0 INK) at title LOD too; idle is the spec's 1.2 MUTED (HUMAN-QUESTIONS #40(c))"
  - "Provenance ends use Phase 3 End resolution with the prompting row counted only when visible; at title LOD that is the card centre (Phase 3 Point rule), at Full LOD without a row the facing side's vertical centre"
  - "Footer button hit rects are the text rects expanded 4 px (UI-SPEC xs hit padding); recorded only from 9 pt"
  - "Footer hairline is drawn even when the footer text is under the 6 pt floor; paint_footer then returns None (no footers entry)"
  - "found is read as ISO UTC with an optional Z and fractional seconds; an unreadable found drops the date from the footer and the tooltip"
  - "cards::body_area is #[cfg(test)]; every app caller passes its footer through body_area_with"
requirements-completed: []
duration: 14 min
completed: 2026-10-23
commits: 3
plan_head_before: 0e9c465d2717b43f4c15d7af270676877c2ef1b4
actuals:
  tokens: 15000
  tasks: 3
  commits: 3
coverage:
  - deliverable: "Suggested source cards paint dashed with a Suggested, Keep, Dismiss footer, from a per-snapshot cache, with the editor handoff intact"
    human_judgment: false
    verification:
      - kind: test
        ref: "apps/canvas/src/space/sources.rs#tests::cache_reads_source_cards_once_per_snapshot"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::suggested_card_paints_dashed_with_a_footer"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/cards.rs#tests::source_card_edit_handoff_keeps_body_rows"
        status: pass
  - deliverable: "Kept cards, footer text floor and button size, quiet LODs, provenance tooltip, FAINT explorer rows"
    human_judgment: false
    verification:
      - kind: test
        ref: "apps/canvas/src/space/sources.rs#tests::names_dates_and_tooltip_lines"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/sources.rs#tests::openable_url_is_http_only"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::kept_card_paints_solid_with_provider_and_date"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::footer_follows_the_text_floor_and_button_size"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::suggested_cards_stay_quiet_at_every_lod"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::suggested_card_body_clips_above_the_footer"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::footer_text_shows_the_provenance_tooltip"
        status: pass
      - kind: test
        ref: "apps/canvas/src/shell.rs#tests::suggested_source_rows_are_faint"
        status: pass
  - deliverable: "Provenance edges from the prompting note, never connections"
    human_judgment: false
    verification:
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::provenance_edges_dash_for_suggested_and_leave_the_anchored_row_for_kept"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::provenance_edges_are_not_pickable"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::provenance_needs_a_resolving_prompted_by"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::tiny_provenance_edges_fade_like_phase_3"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::provenance_falls_back_to_the_centre_without_a_visible_row"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::provider_text_is_plain_on_the_card"
        status: pass
  - deliverable: "Footer at extreme zoom and the side-by-side look (backstop)"
    human_judgment: true
    verification:
      - kind: manual
        ref: ".context/HUMAN-QUESTIONS.md #40(b); 04-06 fixture screenshot"
        status: pending
---

# Phase 4 Plan 04: Source card look and provenance edges Summary

**Research results now look like what they are. A suggested source card is a 230 × 240 card with a dashed outline and a `Suggested · Keep · Dismiss` footer. A kept card has the solid outline of a normal note, with `OpenAlex · Oct 22 · Open link` in its footer. A provenance edge runs from the note that prompted each card: dashed from the note's side while the card is suggested, and solid from the anchored `^id` line, with its dot, once the card is kept. Pick, hover and menus cannot reach these edges. Suggested cards show as FAINT rows in the explorer.**

## Performance

- Start: about 2026-10-23T02:41Z. End: 2026-10-23T02:55Z (about 14 min).
- Tasks: 3 of 3. Files: 10 (5 created, 5 modified). Commits: 3 task commits.

## Accomplishments

- **`space/sources.rs`:**
  - **`SourceCache`** holds the snapshot's `Arc<VaultIndex>`. It reads every note whose text contains `source:` through `tapestry_source_meta::read`, and rebuilds only when the snapshot pointer changes. `look(rel)` gives `Note`, `Suggested` or `Kept`.
  - **Footer constants:** `FOOTER_GAP 8`, `FOOTER_HAIRLINE_INSET 12`, `FOOTER_ROW_GAP 4` and `FOOTER_ROW 20` add up to `FOOTER_LOCAL 33` (checked by a const assert, counting the 1-unit hairline). Also `DASH 6`, `DASH_GAP 4`, `BUTTON_MIN_PT 9`, `TOOLTIP_MAX_CHARS 80`.
  - **`paint_footer`** draws, at Full LOD:
    - the 1 px RULE_LINE hairline, `FOOTER_GAP` below the body's end and inset 12;
    - the left text in FAINT;
    - from 9 pt only: `Keep` (INK) with 8 gap before `Dismiss` (MUTED) on a suggested card, or `Open link` (MUTED) on a kept card, and only when the URL is http or https.

    It returns the label rect and the button hit rects (each text rect expanded by 4 px). It returns `None` when the 12-base text quantizes under 6 pt.
  - **Labels and tooltip:**
    - `provider_name`.
    - `footer_label`: `{Provider} · {Mon D}` in local time; just `{Provider}` when `found` is missing or unreadable.
    - `tooltip_lines`: `Found by …`, `Search: “…”`, `For: …` or `For: a note that was moved or deleted`, `Mon D, HH:MM`, and the URL. Each line is cut with `cut` (by chars, then `…`).
    - `openable_url`: the scheme must be http or https (any case) with something after `://`.
  - **Provenance:** `build_provenance` and `provenance_shapes`. Dashed curves are flattened with an explicit 0.1 tolerance, because egui's default tolerance is 0 for a vertical curve.
- **`cards.rs`:**
  - `body_area_with(d, footer_local)` raises the body bottom by `footer_local × ppl`.
  - `paint_card(.., look)`:
    - A suggested card gets a SHEET fill and a dashed outline at the same ladder weights, and below 8 px a 1 px FAINT unfilled outline (at least 2 × 2). Kept and plain cards are unchanged.
    - Source bodies clip above the footer.
    - The FAINT `…` now sits at the area's bottom-right plus half the padding. For Phase 3 cards that is the same point as before.
- **`edges.rs`:** `provenance_ends` reuses the private `End` resolution, the facing-side rule, `points_facing` and culling by bounding rect. The prompting end resolves with `source = false`, so a row counts only when it is visible.
- **`mod.rs`:**
  - `sources` is refreshed in `sync` when the index pointer changes.
  - `footers` is cleared each frame and filled by the card loop.
  - Every card `body_area` caller (row recording, `show_editor`, the `body_of` test helper) now uses `body_area_with(d, look.footer_local())`.
  - Provenance shapes go first in the edge slot, under the Phase 3 curves. Their dots are painted with the Phase 3 dots. Hovering a footer's label shows the provenance tooltip (14 INK, then 12 MUTED).
- **`shell.rs`:** `suggested_rows(view)`. `ExplorerState` caches it per snapshot generation, and suggested note rows draw FAINT.
- **Fixture vault `apps/canvas/tests/fixtures/research-vault/Topic/`:**

  | Note | Rect (x, y, w, h) | Kind | Details |
  |---|---|---|---|
  | `Graphs.md` | 0, 0, 230, 200 | own note | `^g1` on file line 8, plus the spring-embedder paragraph for 04-05 |
  | `Force-directed graph drawing.md` | 260, 0, 230, 240 | kept | openalex, `prompted-by: "Topic/Graphs.md#^g1"` |
  | `Spring embedder.md` | 260, 270, 230, 240 | suggested | arxiv |
  | `Graph drawing.md` | 520, 0, 230, 240 | suggested | wikipedia |

  Each card's frontmatter follows `source_meta::render` key order.

## Task Commits

1. **Task 1 (tracer): suggested source cards paint dashed with a footer**: `607980f` (feat)
2. **Task 2: kept cards, footer sizes, quiet LODs, provenance tooltip, FAINT explorer rows**: `a70c0e9` (feat)
3. **Task 3: provenance edges**: `876d9c0` (feat)

Tracer gate (auto mode): after Task 1, the tracer verify and the whole `space::` suite (126 passed) were re-run and passed before Task 2 started.

## TDD Gate Compliance

Each task wrote its tests first and ran them to RED. Each task was committed once, as the plan's per-task pathspec commit instructions say (the same as 04-01, 04-02 and 04-03).

- **Task 1:** `suggested_card_paints_dashed_with_a_footer` and `source_card_edit_handoff_keeps_body_rows` failed while the card loop still passed `CardLook::Note`. `cache_reads_source_cards_once_per_snapshot` passed on its first run, because `SourceCache::refresh` was written together with its test.
- **Task 2:** seven tests failed against `unimplemented!()` stubs. `suggested_cards_stay_quiet_at_every_lod` passed at once, because Task 1's `paint_card` already had the LOD rules (see Deviations).
- **Task 3:** all five tests failed while `provenance_ends` returned `None` and `build_provenance` returned an empty list.

## Decisions Made

See key-decisions in the frontmatter. In short:
- Dashes follow the full stroke ladder at title LOD.
- Title-LOD provenance ends follow the Phase 3 Point rule.
- Buttons get 4 px of hit padding.
- The hairline is drawn below the text floor.
- `found` is parsed tolerantly.
- `body_area` is now test-only.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Spec conflict] Title-LOD fallback for the kept edge**
- **Found during:** Task 3
- **Issue:** The plan's behavior text says that with Graphs at title LOD, the kept edge leaves Graphs' facing side at its vertical centre. The same plan requires the Phase 3 End rules, and under those a title-LOD card is a Point at its centre.
- **Fix:** The test checks the Phase 3 rule at title LOD (the card centre, no dot). It checks the facing side at the vertical centre, no dot, at Full LOD with no rows (while Graphs is being edited, the UI-SPEC "^id write deferred" case). Both are logged as HUMAN-QUESTIONS #40(d).
- **Commit:** `876d9c0`

**2. [Scope] LOD rules landed in Task 1**
- Dashed title LOD and the unfilled block LOD for suggested cards were written in Task 1's `paint_card` change. Task 2 only added their test.

**3. [Rule 2 - prohibition coverage] `provider_text_is_plain_on_the_card`**
- This added test covers the plan's resolved prohibition. A hostile rendered card (`[[Graphs]]`, `![[Graphs]]`, `^g1`, a `javascript:` URL) has no outlinks, no LINK-tinted text, no connection and no Open link.
- **Commit:** `876d9c0`

**4. Added test helpers and one extra test**
- `Headless::clipped_frame`, so tests can check clip rects for the handoff and the overflow.
- `research_view_with`, for the orphan, long-abstract and hostile cards.
- `footer_text_shows_the_provenance_tooltip`, an extra test.

**Not done here (by plan):** clicking the footer buttons, the underline on hover and the `PointingHand` cursor are 04-05.

## Coordination

- **Claims:**
  - Added: `tools/claims/claim add apps/canvas/src/space apps/canvas/src/shell.rs apps/canvas/tests --lock whole -m "04-04 source card look and provenance edges"`.
  - Released after Task 3 with `tools/claims/claim release apps/canvas/src/space apps/canvas/src/shell.rs apps/canvas/tests`.
  - Dormant claims from core-1e (ended) showed on `cards.rs`, `mod.rs`, `test_support.rs` and `shell.rs`. None of these files had uncommitted foreign hunks, so each commit used `# claims-ok`. `git show --stat HEAD` listed only my files every time.
- **Human questions:** I appended **#40** to `.context/HUMAN-QUESTIONS.md` (untracked, not committed). It covers:
  - (a) Pitfall 8, placement next to an unpositioned prompting note;
  - (b) the fixture path and how to look at it natively;
  - (c) the ladder at title LOD;
  - (d) the edge fallbacks;
  - (e) partial glyph tops at a body clip.
- **Peer files left alone:** `.gsd/dispatch-isolation-sentinel.json`, `.planning/state.json`, `.planning/milestone.lock`, `world/vault/`.

## Screenshot (agent look, not a gate)

I ran `TAPESTRY_VAULT=<scratch copy> TAPESTRY_GOTO=Topic TAPESTRY_SHOT=…/source-cards.png:1.5` on a temp copy of the fixture. It exited cleanly. In the PNG:
- **Graphs** has a solid outline. Its body shows the `^g1` line.
- **Force-directed graph drawing** (kept) has a solid outline. Its footer shows a hairline, `OpenAlex · Oct 22` on the left and `Open link` on the right.
- **Graph drawing** and **Spring embedder** have dashed outlines. Their footers show `Suggested` on the left and `Keep  Dismiss` on the right.
- **Edges:** two dashed blue edges leave Graphs' right side at its vertical centre. One drops down to Spring embedder. The other runs behind the kept card and comes out to Graph drawing. A solid blue edge with a dot leaves the `^g1` line row and curves into the kept card's left side.
- **Explorer:** the Graph drawing and Spring embedder rows are FAINT.
- **Clipping:** bodies stop above the footer hairline, with the FAINT `…`. On the kept card, the tops of the next row's letters show at the cut, as on any Phase 3 card (#40(e)).

The 04-06 fixture screenshot remains the backstop check.

## Suite Results

| Command | Result |
|---|---|
| `cargo test -p tapestry-canvas-app --offline space::sources` | 3 passed |
| `cargo test -p tapestry-canvas-app --offline space::cards` | 9 passed (`edit_mode_handoff_keeps_galley_rows` and `source_card_edit_handoff_keeps_body_rows` ok) |
| `cargo test -p tapestry-canvas-app --offline space::tests::provenance_` | 4 passed |
| `cargo test -p tapestry-canvas-app --offline space::tests::tiny_provenance_edges_fade_like_phase_3` | ok |
| `cargo test -p tapestry-canvas-app --offline space::edges` | 8 passed (Phase 3 unchanged) |
| `cargo test -p tapestry-canvas-app --offline shell::` | 33 passed |
| `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline` | all ok, 0 failed. canvas-app: 234 passed, 3 ignored |
| `cargo build -p tapestry-canvas -p tapestry-canvas-app --offline` | Finished. 2 warnings, both already present in `vault_host.rs` (`Rescan`, `request_rescan`) |

Acceptance greps:
- `pub fn body_area_with` appears once in `cards.rs`.
- `cards::body_area(` appears 0 times in `mod.rs`.
- The fixture folder lists 4 notes.
- `TOOLTIP_MAX_CHARS: usize = 80`, `pub fn openable_url` and `a note that was moved or deleted` each appear once in `sources.rs`.
- `pub fn provenance_ends` is in `edges.rs`, and `pub fn build_provenance` is in `sources.rs`.

## Known Stubs

None. `Space.footers` button rects are recorded for 04-05's click handling. Nothing reads them yet besides tests and the tooltip (the label rect).

## Threat Flags

None. T-04-17 to T-04-20 are mitigated as the register specifies:
- `openable_url_is_http_only` and `provider_text_is_plain_on_the_card`
- `cache_reads_source_cards_once_per_snapshot`
- `suggested_cards_stay_quiet_at_every_lod`
- `provenance_edges_are_not_pickable`

## Next Phase Readiness

The next plan is **04-05** (wave 4): Keep, Dismiss and Open link clicks, the card menu and Cmd-K. It can use `Space.footers` (label and button hit rects per rel), `SourceCache::look`/`get`, `openable_url`, `temp_research_vault`, and the fixture's `Graphs.md` paragraph for the Spring embedder keep. 04-06 then adds the chip, the popover and the fixture screenshot.

## Self-Check: PASSED

- All 10 key files exist.
- Commits `607980f`, `a70c0e9` and `876d9c0` are on `ws/core`.
- `git rev-list --count 0e9c465..HEAD` = 3 before this docs commit.
