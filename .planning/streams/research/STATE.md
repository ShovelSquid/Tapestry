---
stream: research
status: done
plans_total: 4
plans_done: 4
updated: 2026-10-22
---

# Stream research — state

Contract: `.planning/streams/research.md`. Loop: `.planning/streams/STREAM-LOOP.md`.
Base: `ws/shared` (S0 crates `tapestry-embed`, `tapestry-source-meta`).

## Plans
| Plan | Title | Done items | Status |
|---|---|---|---|
| 01 | Crate skeleton, `Deriver`, `plan_sources` | 1, 7 | done |
| 02 | `Http`, providers, fixtures, live smoke | 2, 8 | done |
| 03 | Clock, spacing, cache, persistent state | 3, 5, 6 | done |
| 04 | Worker thread, fallback order | 4, 5, 6 | done |

## Position
Done. Final check passed 2026-10-22 (56 tests, live smoke, workspace build); see DONE.md. Waiting for the orchestrator to merge after Phase 3 (merge order: S4, then S1).

## Decisions
- D-R1 (2026-10-22): Topic-shift fallback when `embed` returns `None` is
  keyword-set Jaccard < 0.5. (HQ #1)
- D-R2: Tavily fixture hand-written from the documented schema (no key);
  DDG fixture hand-written if a live ureq fetch is blocked. (HQ #2)
- D-R3 (revised in 03): local midnight via `libc::localtime_r` (`time`'s
  local offset fails in multi-threaded processes); cache key uses `sha2`. (HQ #3)

- D-R4: `Hit.provider` is `String` (cacheable as JSON).
- D-R5: cleaned this worktree's own `target/` (2.2 GB) when the disk filled.
- D-R6: OpenAlex low credits: return the last hits, refuse the next search once (02-SUMMARY).
- D-R7..D-R10 (04): cap counts only network triggers; paused/out-of-searches notes retry on next edit; provider parking rules; status rules (04-SUMMARY).

## Contract change requests
None yet (CR-1, CR-2 in the contract are already on the Board).

## Blockers / parked
None. (Disk-full parking from HQ #4 cleared 2026-10-22: 66 GB free.)
