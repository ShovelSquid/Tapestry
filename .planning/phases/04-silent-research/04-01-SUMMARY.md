---
phase: 04-silent-research
plan: "01"
subsystem: canvas-app-research-host
status: complete
tags: [research, app, outbox, embed, env, non-blocking]
requires:
  - "04-02: SOURCE_H placement, neutralized provider text, dismissed::load, resting status"
provides:
  - "research_host::{ResearchHost, ResearchBatch, providers_from_env, research_enabled, cache_dir, for_app, fresh_sources}"
  - "research_host::test_support::{RouteHttp (good, stalled, calls), recorded, keyless, temp_cache, fake_host, fake_host_with_cache}"
  - "WriteKind::Research { prompting_rel }"
  - "Space::{queue_research, take_saved, research_found}"
  - "notice::COPY_RESEARCH_FAILED"
  - "Embedder: Clone, raw(), impl tapestry_embed::Embed (dims 256)"
  - "App.research; one research step and one space.pump per frame on every destination"
affects: [04-04, 04-05, 04-06, phase-5-proposals]
tech-stack:
  added: []
  patterns:
    - "A background worker's writes come back as a WriteKind through the Space outbox, so the one vault writer makes them and the report returns to Space"
    - "Env read through a getter closure (`&dyn Fn(&str) -> Option<String>`), so tests never touch the process environment"
    - "Old worker dropped with its receiver on a root switch: its late messages cannot come out"
key-files:
  created:
    - apps/canvas/src/research_host.rs
  modified:
    - apps/canvas/Cargo.toml
    - Cargo.lock
    - apps/canvas/src/main.rs
    - apps/canvas/src/embed.rs
    - apps/canvas/src/space/interact.rs
    - apps/canvas/src/space/mod.rs
    - apps/canvas/src/space/notice.rs
key-decisions:
  - "Research is on by default; off with TAPESTRY_RESEARCH=0 and for TAPESTRY_SHOT runs unless TAPESTRY_RESEARCH=1 (A1)"
  - "Providers in fixed order: OpenAlex (key only when non-empty), arXiv, Wikipedia, Tavily only with a non-empty key, DuckDuckGo last"
  - "for_app reads only OPENALEX_API_KEY and TAVILY_API_KEY once and keeps them in memory inside the starter closure"
  - "Saved bodies feed research from settle_save (successful saves with the Store's after text only), drained by App each frame"
  - "A research batch failing with anything but Exists shows COPY_RESEARCH_FAILED once; Exists is silent; never retried or undoable; created cards before a failure still count for Found"
  - "The research step and the single space.pump moved out of the graph branch so writes and reports drain on every destination"
requirements-completed: []
duration: 11 min
completed: 2026-10-23
commits: 3
plan_head_before: 6a94ed70da1b05cd174a8d21ca601a4752ee5e82
actuals:
  tokens: 15700
  tasks: 3
  commits: 3
coverage:
  - deliverable: "A saved edit in a card brings 1-3 suggested source cards into the prompting note's folder through the Space outbox and the vault worker, quietly, with the typed note untouched"
    human_judgment: false
    verification:
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::a_saved_edit_brings_source_cards_end_to_end"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::saved_bodies_feed_research"
        status: pass
  - deliverable: "Providers follow the environment, research is gated, one worker per root, keys never reach disk, Embedder gives raw 256-d vectors"
    human_judgment: false
    verification:
      - kind: test
        ref: "apps/canvas/src/research_host.rs#tests::providers_follow_env"
        status: pass
      - kind: test
        ref: "apps/canvas/src/research_host.rs#tests::research_runs_unless_turned_off"
        status: pass
      - kind: test
        ref: "apps/canvas/src/research_host.rs#tests::one_worker_per_root_and_one_snapshot_per_generation"
        status: pass
      - kind: test
        ref: "apps/canvas/src/research_host.rs#tests::api_keys_never_reach_disk"
        status: pass
      - kind: test
        ref: "apps/canvas/src/embed.rs#tests::raw_is_none_until_the_model_is_ready"
        status: pass
      - kind: test
        ref: "apps/canvas/src/embed.rs#tests::raw_gives_the_models_256_numbers (--ignored)"
        status: pass
      - kind: command
        ref: "TAPESTRY_SHOT=target/research-wiring.png:0.5 cargo run -p tapestry-canvas-app --offline"
        status: pass
  - deliverable: "Research batches are filtered to fresh source cards, counted, reported once on failure, dropped across a vault switch, and a stalled provider never stalls a frame"
    human_judgment: false
    verification:
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::research_dupes_dropped"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::research_batches_only_create_notes"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::research_batch_failure_shows_the_notice_once"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::research_batch_counts_found_cards"
        status: pass
      - kind: test
        ref: "apps/canvas/src/space/mod.rs#tests::a_stalled_provider_never_stalls_a_frame"
        status: pass
      - kind: test
        ref: "apps/canvas/src/research_host.rs#tests::a_vault_switch_drops_the_old_workers_batches"
        status: pass
  - deliverable: "Native feel with a stalled provider (backstop)"
    human_judgment: true
    verification:
      - kind: manual
        ref: ".context/HUMAN-QUESTIONS.md #39(g)"
        status: pending
---

# Phase 4 Plan 01: Research wired into the app Summary

**When an edit saved in a card lands, the research core now gets the note's whole text. Seconds later, 1 to 3 suggested source cards are written next to the note, in its own folder, by the one vault writer. The UI thread never waits on research: sends go on an unbounded channel, receives use `try_recv`, and every provider stalled forever still leaves each frame under 1 ms.**

## Performance

- Start: 2026-10-23T02:29:38Z. End: 2026-10-23T02:40Z (about 11 min).
- Tasks: 3 of 3. Files: 8 (1 created, 7 modified). Commits: 3 task commits.

## Accomplishments

- **`ResearchHost`** (`apps/canvas/src/research_host.rs`):
  - `sync(view)` starts one worker per vault root. On another root it sends `Shutdown` to the old worker and drops it with its receiver, then resets status, counters and the sent generation.
  - Each new `index.generation` goes to the worker once as `Snapshot`.
  - `edited(rel, body)` stamps `now_ms` with the same clock the worker uses.
  - `poll()` is a `try_recv` loop. It keeps `Status` and `Counters` and returns each `Write` as a `ResearchBatch`.
  - `status()` is `None` until the first status, so the chip stays hidden. `counters()` starts at `(0, 30)`.
  - Also: `running()`, `pause()`, `set_cap()`, `tavily()`, and `Drop` sends `Shutdown`.
- **Environment:**
  - `providers_from_env`: OpenAlex (key only when non-empty), arXiv, Wikipedia, Tavily only with a non-empty key, DuckDuckGo last.
  - `research_enabled`: `TAPESTRY_RESEARCH=0` turns research off, `=1` turns it on, otherwise it is on unless `TAPESTRY_SHOT` is set.
  - `cache_dir`: `$XDG_CACHE_HOME`, else `$HOME/.cache`, else the temp dir, then `/tapestry/research`.
  - `for_app` builds the real host: `SystemClock`, `UreqHttp` (the only HTTP client), the app `Embedder`, and a repaint as the wake.
- **`Embedder`** is now `Clone` (one shared `Arc`). `raw()` returns the model's unprojected 256 numbers. `impl tapestry_embed::Embed` uses `embed = raw` and `dims = 256`. The swarm's `vector()` is unchanged.
- **Space:**
  - `settle_save` records `(rel, after)` for each successful save that carries the Store's file text. `take_saved()` drains the list, and a root switch clears it.
  - `queue_research` syncs the view and collects the source keys of every queued or in-flight `WriteKind::Research` `CreateNote`. It runs `fresh_sources` against the snapshot root and drops a batch left empty.
  - The `WriteKind::Research` settle arm adds no undo entry, selection, pending select or fly. It counts `CreateNote` outcomes that wrote a file into `research_found()`, including those applied before a failure. `Exists` is silent; any other failure shows `COPY_RESEARCH_FAILED` once. A failed batch is never retried.
- **`fresh_sources`** keeps only `CreateNote`s that pass all of these checks:
  - The body reads as a source card.
  - The rel is not the prompting note and not an existing note (case-insensitive).
  - The source key is not already a card in the index, not pending, not in `dismissed.jsonl` (read once per call), and not repeated in the batch.
- **App:** `App.research` is built in `App::new`. When research is enabled, the meaning model starts loading too.
  - After the hosted/graph branch, on every destination, `App::ui` runs: `view`, `research.sync`, queue each `poll()` batch, forward each `take_saved()` entry as `edited`, then the single `space.pump`.
  - The pump inside the graph branch was removed: `grep -c 'space.pump(' main.rs` prints 1.

## Task Commits

1. **Task 1 (tracer): a saved edit brings suggested source cards end to end**: `26b7090` (feat)
2. **Task 2: the app starts research for the open vault**: `80de565` (feat)
3. **Task 3: batches filtered, counted and reported; stalled provider proof**: `eb99ff8` (feat)

Tracer gate (auto mode): after Task 1, the tracer `<verify>` (both behavior tests and all `space::` tests) was re-run and passed before Task 2 started.

## Measurements

- **Slowest stalled-provider frame:** 134 µs (`a_stalled_provider_never_stalls_a_frame`, 200 headless frames after the first two, every provider host stalled forever). It ends with `status() == Some(Searching)`, and the Beta drag across frames 50-60 was written to disk.
- **Cargo.lock diff:** 3 added lines, `tapestry-embed`, `tapestry-research` and `tapestry-source-meta` in tapestry-canvas-app's dependency list. `git show HEAD -- Cargo.lock` (Task 1) through `grep -c '^+source = '` prints 0, so no registry or git package entered the lock.

## TDD Gate Compliance

Each task wrote its tests first and ran them to an intentional RED before the implementation. Each task was committed once as `feat(04-01)`, following the plan's per-task pathspec commit instructions, as in 04-02 and 04-03. RED evidence:

- **Task 1:** `take_saved` and `queue_research` started as stubs. Both tests failed at their `take_saved` assertions.
- **Task 2:** `raw()` returned `None` as a stub, so `raw_gives_the_models_256_numbers` failed. `providers_from_env` and `research_enabled` started as stubs, so `providers_follow_env`, `research_runs_unless_turned_off` and `api_keys_never_reach_disk` failed. Three tests passed against the stubs, because they pin behavior that Task 1 or the stubs already had: `raw_is_none_until_the_model_is_ready`, `one_worker_per_root_and_one_snapshot_per_generation` and `cache_dir_sits_beside_the_model_cache` (an extra test).
- **Task 3:** `fresh_sources` passed every command through, and the settle arm was empty. All four `research_*` tests failed on their assertions. `a_stalled_provider_never_stalls_a_frame` passed at once: it proves the Task 1-2 architecture and needed no new code. `a_vault_switch_drops_the_old_workers_batches` was written after the implementation and pins Task 1's switch behavior.

## Decisions Made

- `research_enabled` also honors `TAPESTRY_SHOT` together with `TAPESTRY_RESEARCH=0` (off), and treats any value of `TAPESTRY_RESEARCH` other than 0 or 1 as unset.
- `for_app` keeps the two keys in an owned list inside the starter closure, so each new worker gets fresh provider values without reading the environment again.
- The 04-06 accessors (`status`, `counters`, `running`, `pause`, `set_cap`, `tavily`, `research_found`) carry `#[allow(dead_code)]` with a comment until the chip uses them. This avoids new build warnings.

## Deviations from Plan

### Auto-fixed Issues

None. The plan was executed as written, with these additions:

- **[Rule 2 - test coverage] `cache_dir_sits_beside_the_model_cache`.** It pins the cache path rule. Commit `80de565`.
- **`RouteHttp::stalled()`, `RouteHttp::calls()` and `fake_host_with_cache`** were added to `test_support`. The stalled-provider test, the key-scan test and later plans use them. `calls()` returns the whole `HttpReq`, so the `api_key` param can be checked.
- **TDD commit granularity:** one commit per task, following the plan's commit instructions (see TDD Gate Compliance).

**Impact:** none on scope.

## Coordination

- Claims: `tools/claims/claim add apps/canvas/Cargo.toml Cargo.lock apps/canvas/src/research_host.rs apps/canvas/src/main.rs apps/canvas/src/embed.rs apps/canvas/src/space --lock whole -m "04-01 research arrives end to end"`.
  - The only other claims belonged to the ended, dormant sessions core-b7 (Cargo.toml, Cargo.lock) and core-1e (main.rs, space/mod.rs). They did not block, and at session start no file held uncommitted hunks from them. The commit hook flagged those claims; each commit was acknowledged with `# claims-ok` after checking that only my hunks were staged.
  - Released after Task 3 with `tools/claims/claim release …`. My claims now check free.
- Human questions: I appended **#39** to `.context/HUMAN-QUESTIONS.md` (untracked, excluded, not committed). It covers:
  - the gating (A1)
  - card-editor-only triggering
  - provider order and keys
  - the overlap after a vault switch (Pitfall 9)
  - the first edit after a restart (Pitfall 10)
  - the failure copy
  - the native stalled-provider check (the backstop truth)
- Not staged: the peer files `.gsd/dispatch-isolation-sentinel.json`, `.planning/state.json`, `.planning/milestone.lock` and `world/vault/`. The screenshot run wrote nothing into `world/vault`; there is no `.tapestry/research` there.

## Suite Results

| Command | Result |
|---|---|
| `cargo test -p tapestry-canvas-app --offline space::tests::a_saved_edit_brings_source_cards_end_to_end` | ok |
| `cargo test -p tapestry-canvas-app --offline space::tests::saved_bodies_feed_research` | ok |
| `cargo test -p tapestry-canvas-app --offline space::` | 118 passed (Task 1 gate) |
| `cargo test -p tapestry-canvas-app --offline research_host::` | 6 passed |
| `cargo test -p tapestry-canvas-app --offline embed::tests::raw_is_none_until_the_model_is_ready` | ok |
| `cargo test -p tapestry-canvas-app --offline embed::tests::raw_gives_the_models_256_numbers -- --ignored` | ok (cached model) |
| `TAPESTRY_SHOT=target/research-wiring.png:0.5 cargo run -p tapestry-canvas-app --offline` | exit 0, 63,576-byte PNG, no panic, closed by itself |
| `cargo test -p tapestry-canvas-app --offline space::tests::research_` | 4 passed |
| `cargo test -p tapestry-canvas-app --offline a_stalled_provider_never_stalls_a_frame` | ok (slowest 134 µs) |
| `cargo test -p tapestry-research --offline` | all ok, 0 failed (1 ignored: live network) |
| `cargo test -p tapestry-canvas -p tapestry-canvas-app -p tapestry-vault --offline` | all ok, 0 failed; canvas-app 217 passed, 3 ignored (2 already ignored, plus the model test) |
| `cargo build -p tapestry-canvas -p tapestry-canvas-app --offline` | Finished. 2 dead-code warnings, both in `vault_host.rs` (`Rescan`, `request_rescan`), already there and out of scope |

## Known Stubs

None. `research_found`, `status`, `counters`, `pause`, `set_cap` and `tavily` are finished APIs; the 04-06 chip and popover read them.

## Threat Flags

None. T-04-01 to T-04-07 are mitigated as the register specifies, and each has a passing test. The only new network surface is the research core's `UreqHttp`, which the threat model already covers.

## Next Phase Readiness

The next plan is **04-04** (wave 3, the source card look), then 04-05 and 04-06. The host, the outbox path, `research_found()` and the status and counter accessors are ready for the chip. `test_support::fake_host` and `RouteHttp` are ready for reuse.

## Self-Check: PASSED

- All 8 files in key-files exist; `apps/canvas/src/research_host.rs` was created.
- Commits `26b7090`, `80de565` and `eb99ff8` exist on `ws/core`.
- The acceptance greps pass:
  - 3 `tapestry-(research|embed|source-meta)` lines in the manifest
  - 0 `+source =` lines in the lock diff
  - no blocking `recv` outside tests
  - `Research {` in interact.rs
  - 1 `space.pump(` in main.rs
  - no `ureq::` in research_host.rs or space/
  - `COPY_RESEARCH_FAILED` in notice.rs and mod.rs
  - one `pub fn fresh_sources`
