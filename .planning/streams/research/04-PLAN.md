---
stream: research
plan: 04
title: Research worker thread and fallback order
done_items: [4, 5, 6]
depends_on: [01, 02, 03]
---

# 04 — `start`, `ResearchIn` / `ResearchOut`, end-to-end

## Goal
One `std::thread` that ties plans 01-03 together behind the contract's
`start(...) -> Research` API (RSRCH-05/06): never blocks the caller (done
item 4), uses the cache and persistent state across a worker restart (done
items 5 and 6 at the worker level), shows `OutOfSearches` at the cap, and
applies the D-09 fallback order.

## Files (all inside Owns)
- `crates/research/src/worker.rs` — `ResearchConfig` (query config, cards per
  trigger, default cap, a `Clock`), `ResearchIn`, `ResearchStatus`,
  `ResearchOut`, `Research`, `start`.
- `crates/research/src/dismissed.rs` — read `.tapestry/research/dismissed.jsonl`
  (one `{"key": ...}` per line; unknown lines skipped).
- `crates/research/src/lib.rs` — re-exports.
- `crates/research/tests/worker.rs` (+ `tests/common` helpers from plan 02).

## Tasks
1. **Tests first** (`tests/worker.rs`, `FakeHttp` + `FakeClock` + `HashEmbed`,
   temp vault and cache dirs):
   - `start` with an `Http` that blocks forever returns in < 100 ms; 1000
     `Edited` sends return at once; `Shutdown` is accepted while a request
     is stalled (the thread may stay parked; the test doesn't join it).
   - Edit → idle → a `Write { prompting_rel, cmds }` with `CreateNote`s, a
     `Status(Searching)` before and `Status(Idle)` after, `Counters` with
     `today` 1; `wake` called after every out message.
   - Same query again after restart (new `start`, same dirs) → served from
     cache: zero `Http` calls, counter not spent.
   - Cap 1: second distinct trigger → `Status(OutOfSearches)`, no `Http`
     calls; restart keeps the counter; advancing the fake clock past local
     midnight lets searching resume.
   - `Pause(true)` → `Status(Paused)` and no searches; survives restart.
   - Fallback: OpenAlex, arXiv, Wikipedia all called each trigger; Tavily
     only when constructed with a key and not exhausted; DDG only when the
     others return no hits or are exhausted. A provider returning
     `Exhausted` sets `exhausted_until` (Tavily: start of next month;
     OpenAlex: `x-ratelimit-reset`) and the status reads
     `ProviderExhausted(name)` when all non-DDG providers are out; `Network`
     errors on all → `Offline`.
   - `Snapshot` refreshes the index used by `plan_sources` and re-reads
     `dismissed.jsonl`; a dismissed key is not re-added.
2. **Implement the worker.** Loop: `recv_timeout` on the inbox sized by the
   deriver's next deadline; feed `Edited` to `Deriver`; on a query, roll the
   day, check pause and cap, check the cache per provider, pace, call,
   cache, merge hits in provider order, `plan_sources`, emit `Write`. No
   query and no `Snapshot` yet → hold the query until the first `Snapshot`.
   Commit.
3. **Docs pass** on public items (match `tapestry-embed`'s comment style),
   then the verify command. Commit.

## Verify
`cargo test -p tapestry-research --offline && cargo build --workspace --offline`
