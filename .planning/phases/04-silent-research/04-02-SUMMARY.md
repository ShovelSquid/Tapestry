---
phase: 04-silent-research
plan: "02"
subsystem: research-core
status: complete
tags: [research, source-meta, security, placement, ledger, status]
requires: []
provides:
  - "tapestry_source_meta::{ABSTRACT_CAP, prompted_target}; render neutralizes provider text"
  - "tapestry_research::SOURCE_H (230 x 240 source cards)"
  - "tapestry_research::dismissed::{append, remove}"
  - "tapestry_research::clock::local_offset_ms"
  - "worker resting_status at start, pause/unpause and cap change; cap floor 1; 24 h park clamp"
affects: [04-01, 04-03, 04-04, 04-05, 04-06, phase-5-proposals]
tech-stack:
  added: []
  patterns:
    - "Untrusted text is neutralized in the note body only (U+200B), never in frontmatter values"
    - "Ledger rewrite through dismissed.jsonl.tmp + rename, like State::save"
    - "Untrusted header numbers clamped before unit conversion"
key-files:
  created:
    - crates/research/tests/dismissed.rs
  modified:
    - crates/source-meta/src/lib.rs
    - crates/research/src/place.rs
    - crates/research/src/lib.rs
    - crates/research/src/dismissed.rs
    - crates/research/src/clock.rs
    - crates/research/src/worker.rs
    - crates/research/tests/place.rs
    - crates/research/tests/pace.rs
    - crates/research/tests/derive.rs
    - crates/research/tests/worker.rs
key-decisions:
  - "Provider text in a source card body is neutralized with U+200B: between every two consecutive [ and after the caret of a line-final ^id token that blocks::is_valid_id accepts"
  - "ABSTRACT_CAP = 2000 chars (char boundary, then …); titles squashed to one line"
  - "SOURCE_H = 240.0 for new source cards (CARD_W x SOURCE_H)"
  - "MAX_PARK_S = 86,400 s bounds Retry-After and provider reset values before ms conversion; Tavily monthly reset unchanged"
  - "SetDailyCap stores cap.max(1) and is followed by Counters then the resting status"
requirements-completed: [RSRCH-01, RSRCH-02, RSRCH-03, RSRCH-04, RSRCH-05]
duration: 6 min
completed: 2026-10-23
commits: 3
plan_head_before: aba5795c79ea9c4d68f90ae5cda1dc4fa34c737e
actuals:
  tokens: 8200
  tasks: 3
  commits: 3
coverage:
  - deliverable: "Hostile provider text becomes a safe 230 x 240 source card (no links, no block ids after scan and index)"
    human_judgment: false
    verification:
      - kind: test
        ref: "crates/research/tests/place.rs#hostile_provider_text_never_becomes_links_or_ids"
        status: pass
      - kind: test
        ref: "crates/research/tests/place.rs#places_source_cards_at_230_by_240"
        status: pass
      - kind: test
        ref: "crates/source-meta/src/lib.rs#tests::render_neutralizes_links"
        status: pass
      - kind: test
        ref: "crates/source-meta/src/lib.rs#tests::render_caps_the_abstract_by_characters"
        status: pass
      - kind: test
        ref: "crates/source-meta/src/lib.rs#tests::prompted_target_splits_on_block_ref"
        status: pass
  - deliverable: "Dismissed ledger append/remove, atomic for readers; local_offset_ms; pacing boundary and empty bodies pinned"
    human_judgment: false
    verification:
      - kind: test
        ref: "crates/research/tests/dismissed.rs#append_then_load_once"
        status: pass
      - kind: test
        ref: "crates/research/tests/dismissed.rs#remove_keeps_other_lines_byte_for_byte"
        status: pass
      - kind: test
        ref: "crates/research/tests/dismissed.rs#remove_on_a_missing_ledger_is_ok"
        status: pass
      - kind: test
        ref: "crates/research/tests/dismissed.rs#readers_never_see_a_torn_ledger"
        status: pass
      - kind: test
        ref: "crates/research/tests/pace.rs#pacing_is_exact_at_the_boundary"
        status: pass
      - kind: test
        ref: "crates/research/tests/pace.rs#local_offset_matches_the_local_day"
        status: pass
      - kind: test
        ref: "crates/research/tests/derive.rs#short_or_empty_bodies_never_search"
        status: pass
  - deliverable: "Worker status honest after start, unpause and cap change; cap floor; no provider header can kill the thread"
    human_judgment: false
    verification:
      - kind: test
        ref: "crates/research/tests/worker.rs#cap_lowered_shows_out_of_searches"
        status: pass
      - kind: test
        ref: "crates/research/tests/worker.rs#unpause_respects_the_cap"
        status: pass
      - kind: test
        ref: "crates/research/tests/worker.rs#start_at_the_cap_shows_out_of_searches"
        status: pass
      - kind: test
        ref: "crates/research/tests/worker.rs#pause_and_cap_twice_are_idempotent"
        status: pass
      - kind: test
        ref: "crates/research/tests/worker.rs#cap_zero_is_raised_to_one"
        status: pass
      - kind: test
        ref: "crates/research/tests/worker.rs#a_huge_retry_after_parks_for_at_most_a_day"
        status: pass
---

# Phase 4 Plan 02: Research core integration fixes Summary

**Research now only hands the app safe cards with the right size, plus an honest status. Provider titles and abstracts get zero-width spaces so they cannot become `[[links]]` or `^ids` in the vault. Source cards are 230 × 240. The host can append to and remove from the dismissed ledger atomically. The chip shows Out of searches, Paused or a provider limit as soon as one applies. A hostile `Retry-After` can no longer crash the research thread.**

## Performance

- Start: 2026-10-23T02:11:07Z. End: 2026-10-23T02:17:25Z (about 6 min of execution after reading the context).
- Tasks: 3 of 3. Files: 11 (1 created, 10 modified). Commits: 3 task commits.

## Accomplishments

- **Neutralization rule** (`crates/source-meta/src/lib.rs`, private `neutralize`). It applies to the body only: the `# title` line, the abstract and the `Source:` line. It never touches frontmatter values.
  - A U+200B goes between every two consecutive `[`, so `[[[` becomes `[ZWSP[ZWSP[`. No `[[link]]` or `![[embed]]` survives.
  - On each line, if the last whitespace-separated token is `^id` and `tapestry_vault::blocks::is_valid_id` accepts the id, a U+200B goes right after the caret.
  - Words read the same. `links::parse` finds nothing, and `blocks::segment` finds no ids. `source_meta::read` still returns every field, and the frontmatter `url` stays the exact URL.
- **Constants:**
  - `ABSTRACT_CAP = 2000`: chars, cut on a char boundary, then `…`.
  - `SOURCE_H = 240.0`: exported from `tapestry_research` next to `CARDS_PER_TRIGGER`. Placement is `place_free(&occupied, (CARD_W, SOURCE_H), anchor, GAP)`.
  - `MAX_PARK_S = 86_400` s, in the worker.
- Titles are squashed onto one line: `\n` and `\r` become spaces.
- `prompted_target("A/X.md#^g1") == ("A/X.md", Some("g1"))`. A missing or empty id gives `None`.
- `dismissed::append` and `dismissed::remove`. Append writes one `{"key": …}` line in a single write, and does nothing for a key already there. Remove keeps every other line byte for byte, unreadable ones included, writes `dismissed.jsonl.tmp`, then renames it over the ledger. It is fine on a missing ledger. The module doc now says the host appends and removes, and research only reads.
- `clock::local_offset_ms(utc_ms)` comes from `localtime_r`'s `tm_gmtoff`, or 0 when that fails. `SystemClock::local_day` now reuses it.
- Worker:
  - `resting_status()` is used at start, in the Pause arm (both values) and after `SetDailyCap` (Counters first, then the status).
  - `provider_exhausted()` is now the one rule shared by the end of `query()` and `resting_status`.
  - `SetDailyCap` stores `cap.max(1)`.
  - `RateLimited.retry_after_s` and `reset_after_s()` are clamped to `MAX_PARK_S` before the ms conversion.

## Task Commits

1. **Task 1 (tracer): hostile provider hit becomes a safe 230 × 240 card**: `b037a25` (feat)
2. **Task 2: dismissed ledger append/remove, local_offset_ms, pinned edge cases**: `6c07471` (feat)
3. **Task 3: honest resting status, cap floor, park clamp**: `ad2cb40` (feat)

Tracer gate (auto mode): after Task 1, the tracer `<verify>` was re-run end-to-end and passed before Tasks 2 and 3 started.

## TDD Gate Compliance

Each task wrote its tests first and ran them to an intentional RED before any implementation. The plan says "Commit with a pathspec commit of these N files" once per task, and its acceptance criteria use three task SHAs. So each task was committed once, as `feat(04-02)`, with its tests and implementation together. There are no separate `test(04-02)` commits. This follows the plan, but it counts as a deviation from the generic TDD commit pattern. RED evidence:

- **Task 1:** `places_source_cards_at_230_by_240` failed on the h 150 assertion. `hostile_provider_text_never_becomes_links_or_ids` failed on `links::parse(body).is_empty()`. For the source-meta tests, `ABSTRACT_CAP` and `prompted_target` were first added as stubs so the code compiled. `render_neutralizes_links`, `render_caps_the_abstract_by_characters` and `prompted_target_splits_on_block_ref` then failed on their assertions.
- **Task 2:** With no-op stubs for `append`, `remove` and `local_offset_ms`, `append_then_load_once`, `remove_keeps_other_lines_byte_for_byte` and `local_offset_matches_the_local_day` failed on their assertions. The machine's time zone is not UTC. `remove_on_a_missing_ledger_is_ok` and `readers_never_see_a_torn_ledger` passed trivially against the stubs, as expected for no-ops. `pacing_is_exact_at_the_boundary` and `short_or_empty_bodies_never_search` passed at once: the plan says they pin existing behavior ("change no source for them unless a test shows a real defect"), and no defect showed.
- **Task 3:** All six new worker tests failed. `a_huge_retry_after_parks_for_at_most_a_day` showed the real defect: the research thread panicked with an arithmetic overflow at `worker.rs:313` (`retry_after_s as i64 * 1000`).

## Decisions Made

- I chose U+200B as the neutralizer (per the plan). It is invisible when reading and is never parsed as a link or an id. Text copied out of a card carries it. Logged as HUMAN-QUESTIONS #37(a), rated one-way.
- `neutralize` runs after the abstract is cut, so the cap counts the provider's characters, not the inserted ones.
- I kept the 24-hour default for an `Exhausted` provider that gives no reset time. Tavily's monthly reset (`next_month_start_ms`) is not clamped.

## Deviations from Plan

### Auto-fixed Issues

**1. [Rule 1 - Bug] Research thread panic on a huge Retry-After.** The plan predicted this, and Task 3 fixes it as specified.
- **Found during:** Task 3 RED.
- **Issue:** A `Retry-After` of 10000000000000000 overflowed `i64` in `* 1000` and panicked the thread in debug builds. A value of 18446744073709551615 wrapped to a time in the past.
- **Fix:** Clamp to `MAX_PARK_S` before the conversion.
- **Commit:** `ad2cb40`

**2. [Rule 3 - Blocking] Changed one existing worker test's message sequence.**
- **Found during:** Task 3 GREEN.
- **Issue:** `cap_persists_and_resets_at_local_midnight` waited only for `Counters { today: 0, cap: 1 }` after `SetDailyCap(1)`. The cap change now also sends the resting `Status(Idle)` (plan step 2). Its next `until(settled)` therefore stopped at that leftover status, one search too early.
- **Fix:** The test now consumes and asserts `[Counters { today: 0, cap: 1 }, Status(Idle)]` after `SetDailyCap(1)`. The rest of the test is unchanged.
- **Files modified:** `crates/research/tests/worker.rs`
- **Commit:** `ad2cb40`

**3. TDD commit granularity.** One commit per task, per the plan's explicit commit instructions (see TDD Gate Compliance).

No existing place test assertion needed changing for `SOURCE_H`. The one card rect at h 150 in `tests/place.rs:98` belongs to an existing card, not a new one.

**Total deviations:** 2 auto-fixed (1 bug the plan anticipated, 1 test sequence adjusted) plus 1 commit-granularity note. **Impact:** none on scope. Every truth in the plan is covered by a passing test.

## Coordination

- Claims: `tools/claims/claim add crates/research crates/source-meta --lock whole -m "04-02 research core integration fixes"` before editing (both were free). Released with `tools/claims/claim release crates/research crates/source-meta` after Task 3. Both now check free.
- Human questions: **#37** appended to `.context/HUMAN-QUESTIONS.md`, which is untracked and not committed. It covers the U+200B neutralization, the 2,000-character abstract cap, the 24-hour park bound and the cap floor of 1.
- No manifest or lock changes. `git status --short Cargo.lock crates/research/Cargo.toml crates/source-meta/Cargo.toml` prints nothing. `git show --format= --name-only b037a25 6c07471 ad2cb40 -- Cargo.lock crates/research/Cargo.toml crates/source-meta/Cargo.toml` prints nothing.

## Suite Results

| Command | Result |
|---|---|
| `cargo test -p tapestry-research --offline --test place` | 8 passed |
| `cargo test -p tapestry-source-meta --offline` | 9 passed |
| `cargo test -p tapestry-research --offline --test dismissed` | 4 passed (5 repeat runs green) |
| `cargo test -p tapestry-research --offline --test pace` | 6 passed |
| `cargo test -p tapestry-research --offline --test derive` | 11 passed |
| `cargo test -p tapestry-research --offline --test worker` | 17 passed (11 existing + 6 new; 3 repeat runs green) |
| `cargo test -p tapestry-research -p tapestry-source-meta -p tapestry-embed --offline` | all ok, 0 failed (1 ignored: live network test) |
| `cargo build --workspace --offline` | Finished, no errors or warnings |
| `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline && cargo build -p tapestry-canvas -p tapestry-canvas-app --offline` | all ok, 0 failed (2 ignored, pre-existing); build Finished |

## Known Stubs

None.

## Threat Flags

None. T-04-08 to T-04-11 are mitigated as the threat register specifies, and no new surface was added.

## Next Phase Readiness

Ready for 04-01 (wave 2, the only phase plan that writes `Cargo.lock`), then 04-03 to 04-06. The host-side APIs these plans need now exist: `SOURCE_H`, `dismissed::{append, remove}`, `prompted_target`, `local_offset_ms` and honest statuses.

## Self-Check: PASSED

- All 11 files in key-files exist. `crates/research/tests/dismissed.rs` was created.
- Commits `b037a25`, `6c07471` and `ad2cb40` exist on `ws/core`.
- The acceptance greps pass: `pub const SOURCE_H: f64 = 240.0`, `(CARD_W, SOURCE_H)`, the `SOURCE_H` export, `pub fn append`/`pub fn remove`/`rename` in dismissed.rs, `pub fn local_offset_ms`, one `fn resting_status` with 3 `resting_status()` calls, and `cap.max(1)`.
