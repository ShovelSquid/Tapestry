---
plan: 04
status: done
commits: [a9eea08, d90e139]
---

# 04 — summary

## Commits (oldest first)
- `a9eea08` feat: `start`, `ResearchConfig`, `ResearchIn`, `ResearchStatus`,
  `ResearchOut`, `Research` (worker.rs); `dismissed.rs`; `clock::next_month_start_ms`
- `d90e139` test: tests/worker.rs (11 tests)

## Tests
- `cargo test -p tapestry-research --offline`: 56 passed (cache 4, derive 10,
  pace 4, place 6, providers 17, state 4, worker 11), 1 ignored (live), 0 failed.
  The worker suite passed 5 runs in a row (about 0.3 s each).
- `cargo build --workspace --offline`: passes.

## Done items covered
- 4: worker.rs `never_blocks_the_caller` (start < 100 ms; 1000 `Edited` sends
  and a `Shutdown` < 100 ms while the thread is stuck in a stalled `Http`).
- 5 (worker half): `repeat_after_restart_comes_from_the_cache` (zero `Http`
  calls and no counter spend after a restart).
- 6 (worker half): `cap_persists_and_resets_at_local_midnight`
  (`OutOfSearches`, kept across a restart, resets at the next local day),
  `pause_persists`.
- Also: `fallback_order`, `tavily_without_key_is_never_asked`,
  `exhausted_providers_are_parked`, `all_network_errors_read_as_offline`,
  `snapshot_rereads_dismissed`, `queries_wait_for_the_first_snapshot`,
  `edit_then_idle_writes_cards`.

## Behaviour notes (decisions)
- D-R7: a trigger is counted against the cap only when at least one provider
  would hit the network; a search served entirely from the cache is free.
- D-R8: when paused or out of searches, the note's topic memory is dropped,
  so its next edit (after unpausing, or after midnight) searches again.
- D-R9: parking: Tavily `Exhausted` → start of next UTC month; OpenAlex →
  now + `x-ratelimit-reset` (else 24 h); `RateLimited` → now + `retry_after`;
  DDG `Blocked` → skipped for the rest of the session (not persisted).
- D-R10: `ProviderExhausted(name)` when no provider other than DDG can be
  asked; `Offline` when every provider asked failed with `Network`.
- Whether Tavily runs is the host's choice: it passes `tavily(key)` in
  `providers` only when `TAVILY_API_KEY` is set.
- While a note waits out its idle pause, the thread checks the clock every
  50 ms; otherwise it blocks on the inbox.

## Deviations
- `ResearchConfig` has no `cards_per_trigger`; the cap is the
  `CARDS_PER_TRIGGER` const (3) in `plan_sources`, as in the contract.
- `ResearchOut` derives `PartialEq` for tests (VaultCmd already does).
