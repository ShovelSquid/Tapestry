---
plan: 03
status: done
commits: [0f5e499, 785b5b5, f1c8928]
---

# 03 — summary

## Commits (oldest first)
- `0f5e499` feat: `Clock` (`SystemClock`, `FakeClock`, `utc_day`, `utc_iso`), `Pacer`, `Cache`, `State`; tests/pace.rs
- `785b5b5` test: tests/cache.rs
- `f1c8928` test: tests/state.rs

## Tests
- `cargo test -p tapestry-research --offline`: 45 passed (cache 4, derive 10,
  pace 4, place 6, providers 17, state 4), 1 ignored (live), 0 failed.
- `cargo build --workspace --offline`: passes.

## Done items covered
- 3 (spacing on a fake clock): pace.rs `each_provider_is_spaced`,
  `providers_do_not_wait_on_each_other`.
- 5 (cache, component half; zero-`Http` half is plan 04): cache.rs, all four.
- 6 (cap and pause persist, day roll, component half; `OutOfSearches` status
  is plan 04): state.rs, all four.

## Deviations
- Local midnight uses `libc::localtime_r`, not `time`'s `local-offset`: `time`
  refuses the local offset in multi-threaded processes on Unix, and the app
  is multi-threaded. `libc` is already in the lock (D-R3 revised).
- `sha2` 0.10.9 needed one online `cargo fetch` (13 lock lines).
- `State` has no `openalex_reset_at_ms`: OpenAlex's reset goes into
  `exhausted_until["openalex"]` like any other provider's.
- `FakeClock` is public (not `#[doc(hidden)]`); the host may want it in its
  own tests.
- Commit slip: the first commit attempt failed on untracked pathspecs while
  the two test commits went through. I soft-reset those two (my own,
  unpushed) and redid all three in order.
