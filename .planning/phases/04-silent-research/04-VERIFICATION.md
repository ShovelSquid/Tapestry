---
phase: 04-silent-research
verified: 2026-10-23T04:31:19Z
status: human_needed
score: 5/5 roadmap success criteria verified; 81/83 plan truths verified (2 backstops insufficient_spec)
covered_files: [".planning/REQUIREMENTS.md",".planning/phases/04-silent-research/04-01-PLAN.md",".planning/phases/04-silent-research/04-01-SUMMARY.md",".planning/phases/04-silent-research/04-02-PLAN.md",".planning/phases/04-silent-research/04-02-SUMMARY.md",".planning/phases/04-silent-research/04-03-PLAN.md",".planning/phases/04-silent-research/04-03-SUMMARY.md",".planning/phases/04-silent-research/04-04-PLAN.md",".planning/phases/04-silent-research/04-04-SUMMARY.md",".planning/phases/04-silent-research/04-05-PLAN.md",".planning/phases/04-silent-research/04-05-SUMMARY.md",".planning/phases/04-silent-research/04-06-PLAN.md",".planning/phases/04-silent-research/04-06-SUMMARY.md","apps/canvas/Cargo.toml","apps/canvas/src/embed.rs","apps/canvas/src/main.rs","apps/canvas/src/research_host.rs","apps/canvas/src/shell.rs","apps/canvas/src/space/cards.rs","apps/canvas/src/space/chip.rs","apps/canvas/src/space/edges.rs","apps/canvas/src/space/interact.rs","apps/canvas/src/space/mod.rs","apps/canvas/src/space/notice.rs","apps/canvas/src/space/pick.rs","apps/canvas/src/space/sources.rs","apps/canvas/src/space/test_support.rs","apps/canvas/src/space/undo.rs","apps/canvas/src/vault_host.rs","apps/canvas/tests/fixtures/research-vault/Topic/Force-directed graph drawing.md","apps/canvas/tests/fixtures/research-vault/Topic/Graph drawing.md","apps/canvas/tests/fixtures/research-vault/Topic/Graphs.md","apps/canvas/tests/fixtures/research-vault/Topic/Spring embedder.md","crates/research/src/cache.rs","crates/research/src/clock.rs","crates/research/src/dismissed.rs","crates/research/src/lib.rs","crates/research/src/place.rs","crates/research/src/safe_fs.rs","crates/research/src/state.rs","crates/research/src/worker.rs","crates/research/tests/derive.rs","crates/research/tests/dismissed.rs","crates/research/tests/pace.rs","crates/research/tests/place.rs","crates/research/tests/symlinks.rs","crates/research/tests/worker.rs","crates/source-meta/src/lib.rs","crates/vault/src/frontmatter.rs","crates/vault/src/journal.rs","crates/vault/src/lib.rs","crates/vault/src/store.rs","crates/vault/tests/frontmatter.rs","crates/vault/tests/store.rs","crates/vault/tests/watch.rs"]
covered_digest: "v1:sha256:b6bcb28e74a7902e644c3546ce15900d4924444e9124845caebbd30cf75dc0d4"
behavior_unverified: 0
overrides_applied: 0
human_verification:
  - test: "Native stalled-provider feel (04-01 backstop, verification: backstop, HQ #39(g)). Run the app on a copy of the research fixture and make a provider hang (for example, cut the network partway through a search on a slow link), then keep dragging cards and typing."
    expected: "The window keeps drawing and taking input. The chip shows Searching… for up to the 15 s request timeout, and nothing else changes."
    why_human: "Backstop truth, insufficient_spec. Headless evidence is strong: a_stalled_provider_never_stalls_a_frame passed again here (200 frames, each under 100 ms, with a drag written to disk). The plan names the native window explicitly, though, and no one has observed that."
  - test: "Footer at extreme zoom (04-04 backstop, verification: backstop, HQ #40(b)). On a copy of the fixture, zoom far in and far out on a suggested card and a kept card."
    expected: "Footer text never draws below the 6 pt floor. Keep, Dismiss and Open link appear only from 9 pt. Nothing overlaps the body."
    why_human: "Backstop truth, insufficient_spec. I viewed target/research-cards.png (zoom 1: full footer with buttons) and target/research-card-close.png (small: left text only). Both are correct, but neither is an extreme zoom. The automated size check passes."
  - test: "Query follows the whole note (HQ #42(d), a design decision). Type a paragraph on a new topic into an established note and pause."
    expected: "Kaelen decides whether the query should weight the paragraph being written."
    why_human: "I re-ran the live smoke: a typed Voronoi/Delaunay paragraph produced the query 'graph nodes spring graphs force directed', because query.rs derives keywords and the topic vector from the whole note body. That search also fired only because it was the note's first save in the session (HQ #39(e)), not because the topic shift was detected. ROADMAP SC1 is met as written (the fixture test replaces the whole body), but 'sources for what the user is writing' is weak for a topic change inside a note."
  - test: "Visual polish on target/research-cards.png and research-card-close.png."
    expected: "Kaelen accepts or rejects: (a) the S-kink at the start of the kept provenance edge, a loop in the close-up (Phase 3 MIN_CONTROL_PX, HQ #42(b)); (b) the status chip sitting on the Topic frame's top-right border; (c) NEW: Graph drawing's dashed provenance edge from Graphs passes under the kept Force-directed card and shows only between that card and Graph drawing, so it reads as if Graph drawing were linked from the kept card."
    why_human: "Visual judgment. (c) is not yet logged in .context/HUMAN-QUESTIONS.md."
  - test: "Judgment-tier prohibition (04-06): 'MUST NOT spend money: the popover's promise that nothing is ever paid for holds'."
    expected: "Kaelen confirms that a user-supplied Tavily key (and an OPENALEX_API_KEY, if set) cannot incur charges on a pay-as-you-go account before the 432/429 park takes effect."
    why_human: "unverified-prohibition: human review recommended. The LLM-judge verdict is pass and not authoritative. The code asks only the four keyless providers, plus Tavily only with the user's key. It parks Tavily on 432 until next month and parks others on 429/Retry-After or x-ratelimit-remaining 0, all covered by tests. Whether the user's provider account bills before refusing is outside the code."
---

# Phase 4: Silent research Verification Report

**Phase Goal:** While the user writes, the app quietly finds sources on free providers and brings them in as suggested, linked source cards, without ever blocking the UI, spending money or flooding the canvas
**Verified:** 2026-10-23T04:31:19Z
**Status:** human_needed (no gaps; open items are backstops and design or visual judgments, all non-blocking per CLAUDE.md)
**Re-verification:** No (initial verification)

## Goal Achievement

### Observable Truths (ROADMAP Success Criteria)

| # | Truth | Status | Evidence |
|---|-------|--------|----------|
| 1 | Typing derives queries from keywords plus Model2Vec embeddings (no LLM) and fires a search only after an idle pause when the topic has shifted. A fixture-driven test shows a topic change triggers one search and continued same-topic writing triggers none. | ✓ VERIFIED | `crates/research/src/query.rs`: `Deriver` has a 2500 ms idle, a cosine shift threshold of 0.75 (Jaccard 0.5 fallback), and a top-6 keyword query, with no LLM. `apps/canvas/src/embed.rs` has `Embedder: Clone`, `raw()` gives the 256-d Model2Vec potion-base-8M vector, and `impl tapestry_embed::Embed`. It is passed to `research_host::for_app` (main.rs:338). The autosave feeds it through `take_saved` → `research.edited` (main.rs:1730). Tests re-run green: `idle_pause_after_new_topic_yields_one_query`, `same_topic_continued_yields_none`, `topic_change_after_idle_yields_exactly_one_query`, `saved_bodies_feed_research`. Caveat: the derive tests use `HashEmbed`, not Model2Vec. Also see the human item on whole-note queries (#42(d)). |
| 2 | OpenAlex, arXiv, Wikipedia and DuckDuckGo parse from recorded fixtures behind one provider trait, and Tavily is used only with `TAVILY_API_KEY`. Requests are paced, a descriptive UA is sent, blocked or exhausted providers fall through, and nothing costs money. | ✓ VERIFIED (money: judgment flag) | `Provider` trait; 17 `providers` tests green on fixtures. `providers_from_env` treats an empty key as unset, with a fixed order (`providers_follow_env`). `tavily_without_key_is_never_asked`, `fallback_order` (DDG only when the rest found nothing), `exhausted_providers_are_parked`, `a_huge_retry_after_parks_for_at_most_a_day`, `pacing_is_exact_at_the_boundary`, `each_provider_is_spaced` (arXiv/DDG 3 s, Wiki/Tavily 1 s, OpenAlex 200 ms). `http.rs`: `USER_AGENT = "TapestryCanvas/0.1 (+mailto:…)"` with a 15 s timeout. |
| 3 | Results arrive as source note cards with title, URL, abstract and provenance, placed in empty space near the prompting note, drawn linked, and marked suggested until kept. Research never edits the typed note, never researches its own cards, and never re-adds dismissed or present sources. | ✓ VERIFIED | `place.rs::plan_sources` places at most 3 cards with `place_free` right of the prompting card, rendered by `source_meta::render`. `a_saved_edit_brings_source_cards_end_to_end` re-ran green: 1 to 3 new suggested cards in folder A, `prompted_by` A/Alpha.md, the typed note's bytes unchanged, and no undo, selection, camera, notice or focus change. `fresh_sources` drops non-CreateNote commands and cards that are the prompting note, existing, pending or dismissed (`research_batches_only_create_notes`, `research_dupes_dropped`, `a_dismissed_source_is_not_suggested_again`, `source_cards_are_never_researched`). Provenance edges are covered by `provenance_edges_dash_for_suggested_and_leave_the_anchored_row_for_kept`. Keep and Dismiss are covered by `keep_from_the_footer_end_to_end` and `dismiss_from_the_footer_end_to_end`. Screenshot viewed. |
| 4 | A status chip shows searching, idle, offline, provider exhausted or out of searches. The user can pause and set a daily cap, and the cap and counters survive a restart. | ✓ VERIFIED | `space/chip.rs` (`ResearchUi`, `chip_face`, popover with Pause checkbox and DragValue 1..=100), wired via `set_research` / `take_research_intents` in main.rs. Re-run green: `status_maps_to_dot_and_label`, `pause_from_the_chip_reaches_the_worker_and_back` (includes "a new worker over the same vault starts paused" from state.json), `cap_field_sends_once_on_release`, `lowering_the_cap_shows_out_of_searches_in_the_chip`, worker `cap_persists_and_resets_at_local_midnight`, `pause_persists`, `all_network_errors_read_as_offline`. The screenshot shows "Research idle 0/30". |
| 5 | Network runs on background threads with a 24 h disk cache. A stalled or slow mock server causes no UI frame stall, and a repeated query is served from cache with no network call. | ✓ VERIFIED | `worker.rs` runs a dedicated `research` thread over mpsc. The UI only `send`s and `try_recv`s (`ResearchHost::poll`). `cache.rs` sets `TTL_MS = 24h`. `a_stalled_provider_never_stalls_a_frame` re-ran green (200 headless frames each under 100 ms after the first two with every provider stalled forever, and the drag written). `repeat_after_restart_comes_from_the_cache` asserts `http.calls().is_empty()` and that nothing is counted. `never_blocks_the_caller` passes. |

**Score:** 5/5 roadmap truths verified (0 present-but-behavior-unverified)

### Plan must-have truths (83 total)

| Plan | Truths | Status | Notes |
|------|--------|--------|-------|
| 04-01 wiring | 15 | 14 ✓, 1 insufficient_spec | Backstop "natively, the app keeps drawing … while a provider stalls" goes to human (headless test passes). `api_keys_never_reach_disk`, `one_worker_per_root_and_one_snapshot_per_generation`, `a_vault_switch_drops_the_old_workers_batches`, `research_batch_failure_shows_the_notice_once`, `research_batch_counts_found_cards` all green. |
| 04-02 core | 13 | 13 ✓ | place, derive, pace, dismissed, worker and symlinks suites green (`hostile_provider_text_never_becomes_links_or_ids`, `cap_zero_is_raised_to_one`, `pause_and_cap_twice_are_idempotent`, `local_offset_matches_the_local_day`). |
| 04-03 vault CR-1/CR-2 | 8 | 8 ✓ | `cargo test -p tapestry-vault --test store` 47/47 green (card_kept_*, card_dismissed_*). |
| 04-04 look | 17 | 16 ✓, 1 insufficient_spec | Backstop "footer at extreme zoom" goes to human (two zoom levels observed, not extremes). Sources, cards and edges tests green. |
| 04-05 keep/dismiss | 13 | 13 ✓ | `keep_defers_anchor_while_editing`, `keep_uses_the_remembered_caret_line`, `keep_on_the_card_being_edited_waits_for_its_save`, `a_pending_anchor_is_dropped_when_the_keep_is_undone`, `keep_failure_reverts_the_look`, `delete_dismisses_only_a_selected_suggestion`, `source_card_menu_lists_its_actions`, `openable_url_is_http_only`, `vault_host::tests::dismiss_ledger` green. |
| 04-06 chip | 17 | 17 ✓ | Backstop "fixture screenshot side by side" is VERIFIED by direct observation (I viewed both PNGs; all described elements are present). Backstop "live providers end to end" is VERIFIED by direct observation: I re-ran `live_providers_bring_source_cards -- --ignored` and it passed in 4.99 s with 3 real OpenAlex cards, suggested, prompted by Topic/Graphs.md, status Idle, 1/30. |

**Backstop routing (honest-verifier):** 2 of 4 backstops have explicit evidence I observed directly (screenshot, live run). 2 are insufficient_spec and go to human_needed: the 04-01 native stall feel and the 04-04 extreme-zoom footer.

### Prohibitions

| Plan | Prohibition | Tier | Disposition |
|------|-------------|------|-------------|
| 04-01 | No money spent | test | Enforced: `providers_follow_env`, `tavily_without_key_is_never_asked`, `exhausted_providers_are_parked` |
| 04-01 | No write to the typed note | test | Enforced: end-to-end byte check, `research_batches_only_create_notes` |
| 04-01 | Nothing sent when off or during a shot; keys stay in requests | test | Enforced: `research_runs_unless_turned_off` (for_app returns `off()`, so no starter exists), `api_keys_never_reach_disk` |
| 04-01 | No interruption on arrival | test | Enforced: end-to-end quiet-arrival asserts |
| 04-02 | Provider text never becomes links or ids | test | Enforced: `hostile_provider_text_never_becomes_links_or_ids` |
| 04-02 | Never push past a reported limit | test | Enforced: park tests |
| 04-03 | Never trash an own note | test | Enforced: card_dismissed_* (NotFound for notes without a source key) |
| 04-03 | Never change a byte the keep doesn't own | test | Enforced: card_kept_* byte checks |
| 04-04 | Provider text is plain text only | test | Enforced: sources tests |
| 04-05 | Anchor waits for the editor; no own-note trash; http(s) only | test | Enforced: named tests above |
| 04-06 | Disclosure names every service | test | Enforced: `popover_copy_follows_the_state` |
| 04-06 | No modal or notice for research states | test | Enforced: chip tests |
| 04-06 | No money spent (popover promise) | judgment | **Flagged: unverified-prohibition, human review recommended.** LLM-judge pass is non-authoritative (see human_verification) |

### Required Artifacts

All 26 declared artifacts exist and contain their required patterns (`gsd verify.artifacts`: 5/5, 5/5, 3/3, 4/4, 5/5, 4/4). I checked substance by reading `research_host.rs`, `worker.rs`, `query.rs`, `place.rs`, `cache.rs`, `pace.rs` and `safe_fs.rs`. There are no stubs.

### Key Link Verification

`gsd verify.key-links` could not parse the plans' "path symbol" `from` fields, so I grepped every pattern by hand. All 16 links are WIRED:

| Link | Pattern | Found |
|------|---------|-------|
| autosave → research | `take_saved(` in main.rs | 1 (main.rs:1730) |
| poll → queue_research | `WriteKind::Research` in space/mod.rs | 4 |
| one pump per frame | `space.pump(` in main.rs | 1 (main.rs:1733) |
| plan_sources → render | `source_meta::render(` in place.rs | 1 |
| Snapshot → ledger reload | `dismissed::load(` in worker.rs | 2 |
| CardKept → insert_anchor | store.rs | 5 |
| CardDismissed → move_to_trash | store.rs | 3 |
| sync → SourceCache::refresh | space/mod.rs | 1 |
| paint_edges → build_provenance | space/mod.rs | 1 |
| explorer → suggested_rows | shell.rs | 3 |
| keep_source → CardKept | space/mod.rs | 6 |
| vault thread → ledger append/remove | vault_host.rs | 2 |
| open_url → ctx.open_url | main.rs:1707-1708 | 2 |
| chip intents → host | `take_research_intents(` main.rs:1714 | 1 |
| popover → Pause/SetCap | chip.rs | 2 |
| Cmd-K → source_action | main.rs, space/mod.rs | 1, 1 |

### Data-Flow Trace (Level 4)

| Artifact | Data | Source | Real data | Status |
|----------|------|--------|-----------|--------|
| Source cards on the canvas | VaultIndex notes with source-meta | provider HTTP → worker → `ResearchOut::Write` → Space outbox → vault Store → snapshot | Yes (the live run produced real OpenAlex cards) | ✓ FLOWING |
| Status chip | `ResearchUi { status, today, cap }` | worker `Status`/`Counters` → `ResearchHost::poll` → `set_research` | Yes | ✓ FLOWING |
| Dismissed ledger | `.tapestry/research/dismissed.jsonl` | vault_host `ledger_edits` → worker reload on Snapshot | Yes | ✓ FLOWING |

### Behavioral Spot-Checks

| Behavior | Command | Result | Status |
|----------|---------|--------|--------|
| Research core suites | `cargo test -p tapestry-research --offline --test derive --test providers --test worker --test cache --test pace --test state --test symlinks --test dismissed --test place` | 82 passed, 0 failed | ✓ PASS |
| App research, chip, source, keep and dismiss tests | `cargo test -p tapestry-canvas-app --offline -- research source chip keep dismiss provenance popover breadcrumb raw_ api_keys providers_follow stalled cap_ pause` | 74 passed, 0 failed, 2 ignored (network, model) | ✓ PASS |
| Vault CR-1/CR-2 | `cargo test -p tapestry-vault --offline --test store` | 47 passed | ✓ PASS |
| Live providers end to end | `cargo test -p tapestry-canvas-app --offline research_host::tests::live_providers_bring_source_cards -- --ignored` | passed in 4.99 s; 3 OpenAlex cards; status Idle 1/30 | ✓ PASS |
| Full workspace (orchestrator gate) | `cargo test --workspace --offline` | 576 passed, 0 failed, 5 ignored | ✓ PASS (not re-run) |

### Probe Execution

Step 7c: SKIPPED. No `scripts/*/tests/probe-*.sh` is declared by the phase's plans or success criteria.

### Requirements Coverage

| Requirement | Source Plans | Description | Status | Evidence |
|-------------|--------------|-------------|--------|----------|
| RSRCH-01 | 04-01, 04-02 | Queries from text (keywords + Model2Vec), search on topic shift after idle | ✓ SATISFIED | SC1 (see the whole-note query human item) |
| RSRCH-02 | 04-01, 04-02, 04-06 | Pluggable provider trait, 4 built-in plus Tavily with key, free, rate limits and UA | ✓ SATISFIED | SC2 |
| RSRCH-03 | 04-01..04-06 | Source note cards with provenance, placed near, linked, suggested until kept | ✓ SATISFIED | SC3 |
| RSRCH-04 | 04-01, 04-02, 04-03, 04-05 | Never edits the typed note, never self-researches, never re-adds | ✓ SATISFIED | SC3 |
| RSRCH-05 | 04-02, 04-06 | Status, pause, daily cap, persisted | ✓ SATISFIED | SC4 |
| RSRCH-06 | 04-01, 04-06 | Background threads, disk cache, UI never blocks | ✓ SATISFIED | SC5 |

There are no orphaned requirements: REQUIREMENTS.md maps exactly RSRCH-01..06 to Phase 4, and every one is claimed by at least one plan.

### Anti-Patterns Found

I scanned the 42 source files changed since `bccf6e1`.

| File | Line | Pattern | Severity | Impact |
|------|------|---------|----------|--------|
| (none) | – | TBD / FIXME / XXX | – | No debt markers |
| (none) | – | TODO / HACK / unimplemented! / todo! | – | None |
| crates/vault/src/journal.rs | append | Check-then-open without O_NONBLOCK (TOCTOU FIFO window) | ℹ️ Info | Documented in HQ #44(b)/#45(b). This is the unreviewed iteration-3 fix `ccc2300`. I read it and it is otherwise correct. |
| crates/research/src/safe_fs.rs | append | Iteration-3 fix `0bbafed` (not re-reviewed) | ℹ️ Info | I read it: symlink_metadata regular-file check, `O_NOFOLLOW \| O_NONBLOCK`, an fstat re-check, and the test `dismissed_writes_refuse_a_ledger_that_is_itself_a_fifo` passes. It matches the reviewer's suggested fix. |
| 04-REVIEW.md IN-01..IN-09 | – | Info findings carried forward (ledger rule keyed on command kind, caret line after save, deferred Cmd-Z edge cases, silent cap fallback) | ℹ️ Info | Out of the fixer's critical_warning scope. None blocks a success criterion. |

### Human Verification Required

These items are non-blocking under CLAUDE.md and should be recorded in `.context/HUMAN-QUESTIONS.md`. Most are already there as #39(g), #40(b), #42(b) and #42(d); item 4(c) is new.

1. **Native stalled-provider feel (backstop).** Make a provider hang in the real window, then keep interacting. Expected: no frame stall, and the chip shows Searching… for up to 15 s. Why human: the backstop names the native window, and only headless frames are proven.
2. **Footer at extreme zoom (backstop).** Zoom far in and far out on suggested and kept cards. Expected: the 6 pt text floor holds, buttons appear only from 9 pt, and nothing overlaps the body. Why human: the screenshots cover only two moderate zooms.
3. **Whole-note query (design).** The live run shows a new paragraph's topic is ignored by the query, and that the search fired as the note's first save of the session rather than on a detected shift. Kaelen decides whether the query should weight the paragraph being written.
4. **Visual polish.** (a) the S-kink and loop on the kept edge; (b) the chip covering the frame's top-right border; (c) new: a provenance edge routed under an intervening card reads as linked to that card (Graph drawing appears linked from Force-directed).
5. **Judgment prohibition: no money spent.** Confirm user-supplied Tavily or OpenAlex keys cannot bill before the app parks them.

### Gaps Summary

No blocking gaps. Every ROADMAP success criterion and every requirement has codebase evidence and passing tests, which I re-ran in this session, plus a live provider run I observed directly. The status is human_needed only because:
- two backstop truths lack direct evidence (native window feel, extreme zoom);
- one judgment-tier prohibition must be flagged by contract;
- a design finding (#42(d), whole-note queries) and three visual items need Kaelen's call.

Per project rules, none of these is a blocking checkpoint.

---

_Verified: 2026-10-23T04:31:19Z_
_Verifier: Claude (gsd-verifier)_
