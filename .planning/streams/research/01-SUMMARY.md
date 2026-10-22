---
plan: 01
status: done-with-open-verify
commits: [6fae922, 143f43c]
---

# 01 — summary

## Commits
- `6fae922` feat: crate `tapestry-research`, `Hit`, `Deriver` (+ `keywords`), `plan_sources`, tests/derive.rs
- `143f43c` test: tests/place.rs

## Tests
- `cargo test -p tapestry-research --offline`: 16 passed (derive 10, place 6), 0 failed.
- `cargo build --workspace --offline`: **not verified**. The run failed with
  "No space left on device" (123 MB free on the data volume). Parked, HQ #4.
  The crate itself builds with no warnings.

## Done items covered
- 1 (topic change after idle → one query; same topic → none): derive.rs
  `topic_change_after_idle_yields_exactly_one_query`, `same_topic_continued_yields_none`,
  `idle_pause_after_new_topic_yields_one_query`.
- 7 (plan_sources): place.rs, all six tests.

## Deviations
- `Hit.provider` is `String`, not `&'static str`, so hits can be cached as
  JSON in plan 03 (D-R4).
- Tasks 1, 3 and 5 landed in one commit: `lib.rs` needs `place.rs` to compile.
- The topic vector embeds the note's whole prose, not just the keywords, so
  it stays steady while the writer continues on the same topic; the query text
  is the keywords.
- Added `Deriver::next_deadline` and `forget` for the worker (plan 04).

## Decisions
- D-R4: `Hit.provider: String`.
- D-R5: deleted this worktree's own `target/` (`cargo clean`, 2.2 GB) to give
  the disk some room back; it is a build cache and rebuilds on demand.
