---
stream: research
status: in-progress
plans_total: 4
plans_done: 0
updated: 2026-10-22
---

# Stream research — state

Contract: `.planning/streams/research.md`. Loop: `.planning/streams/STREAM-LOOP.md`.
Base: `ws/shared` (S0 crates `tapestry-embed`, `tapestry-source-meta`).

## Plans
| Plan | Title | Done items | Status |
|---|---|---|---|
| 01 | Crate skeleton, `Deriver`, `plan_sources` | 1, 7 | next |
| 02 | `Http`, providers, fixtures, live smoke | 2, 8 | pending |
| 03 | Clock, spacing, cache, persistent state | 3, 5, 6 | pending |
| 04 | Worker thread, fallback order | 4, 5, 6 | pending |

## Position
Next step: execute 01-PLAN.md.

## Decisions
- D-R1 (2026-10-22): Topic-shift fallback when `embed` returns `None` is
  keyword-set Jaccard < 0.5. (HQ #1)
- D-R2: Tavily fixture hand-written from the documented schema (no key);
  DDG fixture hand-written if a live ureq fetch is blocked. (HQ #2)
- D-R3: Local midnight via the `time` crate (`local-offset`), already in the
  lock; response cache key uses `sha2`. (HQ #3)

## Contract change requests
None yet (CR-1, CR-2 in the contract are already on the Board).

## Blockers / parked
None.
