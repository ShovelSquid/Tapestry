# Stream S1 research — done

Final check, 2026-10-22, on `ws/research`:
- `cargo test -p tapestry-research --offline`: **56 passed**, 0 failed, 1 ignored
  (cache 4, derive 10, pace 4, place 6, providers 17, state 4, worker 11).
- `cargo test -p tapestry-research --test live -- --ignored`: passed (OpenAlex,
  arXiv, Wikipedia, DuckDuckGo: 5 hits each).
- `cargo build --workspace --offline`: passes.

## Definition of done → tests

| # | Item | Tests |
|---|---|---|
| 1 | Topic change after idle → exactly one query; same topic → none | `tests/derive.rs`: `idle_pause_after_new_topic_yields_one_query`, `topic_change_after_idle_yields_exactly_one_query`, `same_topic_continued_yields_none`, `edits_push_the_deadline`, `keyword_fallback_without_embeddings`, `source_cards_are_never_researched` |
| 2 | One recorded response per provider parses; DDG 202/zero → `Blocked`; Tavily 432/433 and OpenAlex low credits → `Exhausted` | `tests/providers.rs`: `openalex_recorded_response`, `openalex_abstract_inversion`, `openalex_limits`, `arxiv_recorded_response`, `arxiv_doi_from_namespace`, `arxiv_errors`, `wikipedia_recorded_response`, `tavily_response_and_limits`, `ddg_direct_and_uddg_hrefs`, `ddg_blocked` |
| 3 | Per-provider spacing on a fake clock | `tests/pace.rs`: `each_provider_is_spaced`, `providers_do_not_wait_on_each_other`; `tests/providers.rs`: `spacing_and_names` |
| 4 | A stalled `Http` never blocks the caller; `start` returns at once; `Edited` sends never block | `tests/worker.rs`: `never_blocks_the_caller` |
| 5 | Repeat within 24 h served from cache with zero `Http` calls; cache survives a worker restart | `tests/worker.rs`: `repeat_after_restart_comes_from_the_cache`; `tests/cache.rs`: `hit_within_a_day_miss_after`, `survives_a_restart`, `query_normalization`, `corrupt_entry_is_a_miss` |
| 6 | Cap and pause persist across restart; counter resets at local midnight; `OutOfSearches` at the cap | `tests/worker.rs`: `cap_persists_and_resets_at_local_midnight`, `pause_persists`; `tests/state.rs`: all four; `tests/pace.rs`: `local_day_follows_the_offset`, `system_clock_local_day_is_near_utc` |
| 7 | `plan_sources`: never touches the prompting note, never re-adds present/dismissed sources, never overlaps a card, deterministic | `tests/place.rs`: all six; `tests/worker.rs`: `snapshot_rereads_dismissed` |
| 8 | Live smoke behind `#[ignore]` for each keyless provider | `tests/live.rs`: `keyless_providers_answer` |

Also covered: `fallback_order`, `tavily_without_key_is_never_asked`,
`exhausted_providers_are_parked`, `all_network_errors_read_as_offline`,
`queries_wait_for_the_first_snapshot`, `edit_then_idle_writes_cards`.

## For the Phase 4 integration plan
- API shape as in the contract, with these refinements: `Hit.provider: String`;
  `Provider::reset_after_s()` (default `None`); constructors return concrete
  types; `ResearchConfig { query, default_cap, clock }`; extra public items
  `Deriver::next_deadline/forget`, `clock::{FakeClock, utc_iso, utc_day}`,
  `state::State`, `cache::Cache`, `dismissed::{path, load}`.
- The host passes `tavily(key)` only when `TAVILY_API_KEY` is set, and
  `openalex(Some(key))` when `OPENALEX_API_KEY` is set.
- The host appends `{"key": "<source_key>"}` lines to
  `.tapestry/research/dismissed.jsonl` on `CardDismissed` (CR-2), then sends
  a `Snapshot`.
- Contract change requests CR-1 and CR-2 (in the contract) are still open on the Board.
- Decisions D-R1..D-R10 are in STATE.md; HQ #1-#5 in the worktree's
  `.context/HUMAN-QUESTIONS.md` (non-blocking; #4 resolved).
