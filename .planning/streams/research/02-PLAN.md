---
stream: research
plan: 02
title: HTTP seam, five providers, recorded fixtures
done_items: [2, 8]
depends_on: [01]
---

# 02 — `Http`, `Provider`, parsers and fixtures

## Goal
The five providers of RSRCH-02 behind one `Provider` trait and an `Http`
seam, each parsing a recorded response (done item 2), plus a live smoke test
behind `#[ignore]` (done item 8). Facts and endpoints: `.planning/research/STACK.md`.

## Files (all inside Owns)
- `crates/research/Cargo.toml` — add `ureq` (3, as in lock),
  `atom_syndication = "0.12"`, `scraper = "0.29"`. One online `cargo fetch`
  is allowed for these (own crate only).
- `crates/research/src/http.rs` — `HttpReq { method, url, query, headers,
  body: Option<HttpBody> }`, `HttpResp { status, headers, body: String }`,
  `trait Http`, `UreqHttp` (one `ureq::Agent`, `timeout_global(15 s)`,
  `http_status_as_error(false)`, UA `TapestryCanvas/0.1 (+mailto:kaelen1cook@gmail.com)`).
- `crates/research/src/provider.rs` — `ProviderError`, `trait Provider`,
  `min_spacing` values.
- `crates/research/src/providers/{openalex,arxiv,wikipedia,tavily,duckduckgo}.rs`
  — request builder + `parse(&HttpResp) -> Result<Vec<Hit>, ProviderError>`,
  each a pure function over `&str`.
- `crates/research/tests/fixtures/*` — one recorded response per provider
  (plus small hand-written variants for error cases).
- `crates/research/tests/providers.rs`, `crates/research/tests/live.rs`.

## Tasks
1. **HTTP seam** and a `FakeHttp` test helper (in `tests/common/mod.rs`) that
   maps a request to a fixture and records every request with a timestamp.
   Commit.
2. **Record fixtures** with curl (or a throwaway `ureq` run from the
   scratchpad), trimmed to 2-5 results: OpenAlex (must contain at least one
   null `abstract_inverted_index` and one present), arXiv Atom, Wikipedia
   Action API. Tavily has no key: hand-write the fixture from the documented
   schema and say so in the fixture's README line. DDG: record via ureq if it
   returns 200; otherwise hand-write from STACK.md selectors; add a variant
   with `uddg=` wrapped hrefs and a 202 anomaly page. Error variants:
   OpenAlex 429 and low `x-ratelimit-remaining`, Tavily 429 with
   `Retry-After`, 432, 433, arXiv 200-with-`Error`-entry. Commit.
3. **Tests first** (`tests/providers.rs`):
   - OpenAlex: titles, `doi` lowercased without prefix, `openalex` id `W…`,
     `referenced_works` ids, abstract rebuilt from the inverted index in
     word order, null abstract → empty `abstract_text`; 429 →
     `RateLimited`; `x-ratelimit-remaining` < 10 → `Exhausted`.
   - arXiv: id without version, abstract page URL, DOI from the arxiv
     namespace when present; error entry → `Parse`.
   - Wikipedia: title, extract, `fullurl`.
   - Tavily: title/url/content; 429 → `RateLimited{retry_after_s}`; 432 and
     433 → `Exhausted`.
   - DDG: direct hrefs; `uddg=` hrefs percent-decoded; 202 → `Blocked`;
     200 with zero `a.result__a` → `Blocked`.
   - Each provider's request: right method, host, required params
     (`per_page=5`, `search_depth=basic`, `include_answer=false`, …), the
     Tavily bearer header only from the given key, OpenAlex `api_key` only
     when given.
4. **Implement** the five providers and constructors `openalex(key)`,
   `arxiv()`, `wikipedia()`, `tavily(key)`, `duckduckgo()`. OpenAlex exposes
   the last seen `x-ratelimit-reset` (for plan 03's state). Commit per
   provider or per pair.
5. **Live smoke** `tests/live.rs`, `#[ignore]`: one real `UreqHttp` search per
   keyless provider (OpenAlex, arXiv, Wikipedia, DDG), asserting `Ok` with ≥ 1
   hit or, for DDG, `Ok` or `Blocked`. Run it once by hand with
   `--ignored`, note the result in the summary. Commit.

## Verify
`cargo test -p tapestry-research --offline && cargo build --workspace --offline`
