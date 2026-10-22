---
stream: research
status: in-progress
plans_total: 4
plans_done: 1
updated: 2026-10-22
---

# Stream research — state

Contract: `.planning/streams/research.md`. Loop: `.planning/streams/STREAM-LOOP.md`.
Base: `ws/shared` (S0 crates `tapestry-embed`, `tapestry-source-meta`).

## Plans
| Plan | Title | Done items | Status |
|---|---|---|---|
| 01 | Crate skeleton, `Deriver`, `plan_sources` | 1, 7 | done (workspace build unverified) |
| 02 | `Http`, providers, fixtures, live smoke | 2, 8 | next, parked on disk space |
| 03 | Clock, spacing, cache, persistent state | 3, 5, 6 | pending |
| 04 | Worker thread, fallback order | 4, 5, 6 | pending |

## Position
Next step: execute 02-PLAN.md once the disk has room (PARKED: disk full, HQ #4).
Then re-run `cargo build --workspace --offline` for plan 01.

## Decisions
- D-R1 (2026-10-22): Topic-shift fallback when `embed` returns `None` is
  keyword-set Jaccard < 0.5. (HQ #1)
- D-R2: Tavily fixture hand-written from the documented schema (no key);
  DDG fixture hand-written if a live ureq fetch is blocked. (HQ #2)
- D-R3: Local midnight via the `time` crate (`local-offset`), already in the
  lock; response cache key uses `sha2`. (HQ #3)

- D-R4: `Hit.provider` is `String` (cacheable as JSON).
- D-R5: cleaned this worktree's own `target/` (2.2 GB) when the disk filled.

## Contract change requests
None yet (CR-1, CR-2 in the contract are already on the Board).

## Blockers / parked
- Disk full (123 MB free before cleanup, 2.2 GB after; `core/target` is 18 GB).
  Every remaining step needs builds. HQ #4.
