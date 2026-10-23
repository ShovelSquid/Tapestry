---
stream: research
plan: 03
title: Clock, spacing, response cache, persistent state
done_items: [3, 5, 6]
depends_on: [02]
---

# 03 — Spacing, cache, daily cap and pause

## Goal
The bookkeeping that keeps research polite and bounded: per-provider spacing
on a fake clock (done item 3), a 24 h disk cache that survives restarts
(done item 5), and a daily cap plus pause persisted in
`.tapestry/research/state.json` with a local-midnight reset (done item 6).
These are synchronous components; plan 04 puts them on the worker thread.

## Files (all inside Owns)
- `crates/research/Cargo.toml` — add `sha2` (online fetch allowed) and
  `time = { version = "0.3", features = ["local-offset"] }` (already in lock)
  for the local date. Dev-dep `tempfile` if not already reachable; otherwise
  hand-rolled temp dirs under `std::env::temp_dir()`.
- `crates/research/src/clock.rs` — `trait Clock { fn now_ms(&self) -> i64;
  fn local_day(&self) -> String; fn sleep(&self, d: Duration); }`,
  `SystemClock`, and `FakeClock` (public, `#[doc(hidden)]`, so worker tests
  can drive it).
- `crates/research/src/pace.rs` — `Pacer`: per-provider last-request time;
  `wait_for(provider)` sleeps on the clock until `min_spacing` has passed.
- `crates/research/src/cache.rs` — `Cache { dir }`: key
  `sha256(provider + "\n" + normalized query)` hex, file `<key>.json`
  holding `{ stored_ms, hits }`; `get(provider, q, now)` / `put`. Normalized
  query: lowercase, whitespace collapsed, words sorted.
- `crates/research/src/state.rs` — `State { day, today, cap, paused,
  openalex_reset_at_ms, exhausted_until: BTreeMap<String, i64> }`,
  `load(vault_root)` / `save` (write temp + rename), `roll_day(local_day)`,
  `try_spend() -> bool`.
- `crates/research/tests/{pace,cache,state}.rs`.

## Tasks
1. **Clock + Pacer, tests first:** with `FakeClock`, 5 back-to-back arXiv
   requests are spaced ≥ 3000 ms apart; same for DDG (3 s), Wikipedia (1 s),
   OpenAlex (200 ms), Tavily (1 s); different providers don't wait on each
   other. Commit.
2. **Cache, tests first:** put then get within 24 h → hit; at 24 h + 1 ms →
   miss; a new `Cache` on the same dir (restart) → hit; query
   normalization makes "Graph  Drawing" and "drawing graph" the same key;
   corrupt file → miss, no panic. Commit.
3. **State, tests first:** spend up to cap → `try_spend` false at cap; save,
   reload (restart) → same `today`, `cap`, `paused`; `roll_day` with a new
   local day resets `today` to 0 and keeps cap and pause; missing or corrupt
   file → defaults (cap 30, not paused); `exhausted_until` survives reload.
   Commit.

## Verify
`cargo test -p tapestry-research --offline && cargo build --workspace --offline`
