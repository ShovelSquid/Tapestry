---
plan: 02
status: done
commits: [8f7b825, 55c7dea, 23740d2]
---

# 02 — summary

## Commits (oldest first)
- `8f7b825` feat(streams-research-02): Http seam (UreqHttp), Provider trait, five providers, recorded fixtures
- `55c7dea` test(streams-research-02): provider parsing, limits, requests, spacing
- `23740d2` test(streams-research-02): ignored live smoke test for keyless providers


## Tests
- `cargo test -p tapestry-research --offline`: 33 passed (derive 10, place 6,
  providers 17), 1 ignored (live), 0 failed.
- `cargo test -p tapestry-research --test live -- --ignored` (run by hand,
  2026-10-22): OpenAlex 5, arXiv 5, Wikipedia 5, DuckDuckGo 5 hits (ureq
  got 200 from DDG; curl gets the 202 challenge).
- `cargo build --workspace --offline`: passes.

## Done items covered
- 2: tests/providers.rs (OpenAlex null and inverted abstracts, arXiv Atom and
  error entry, Wikipedia, Tavily 432/433/429, DDG direct and `uddg=` hrefs,
  202 and zero results → `Blocked`, OpenAlex low credits → `Exhausted`).
- 8: tests/live.rs (`#[ignore]`).

## Deviations
- OpenAlex with fewer than 10 credits left still returns the hits of that
  answer. The *next* `search` returns `Exhausted` without a request, once,
  and the worker parks the provider until `reset_after_s`. A 429 with
  `x-ratelimit-remaining` < 10 is `Exhausted`; otherwise `RateLimited`.
- `Provider` gains a default method `reset_after_s()` (OpenAlex's
  `x-ratelimit-reset`), for plan 04.
- The constructors return concrete types (`OpenAlex`, `Arxiv`, …), not
  `impl Provider`; these are usable in the same places.
- No new crates were fetched: `atom_syndication` 0.12.10 and `scraper`
  0.29.0 were already in the local registry, so everything resolved offline.
- The arXiv recorded entries carry no `arxiv:doi`, so the DOI test adds one
  to a copy of the fixture in memory.

## Decisions
- D-R6: OpenAlex low-credit handling as above.
