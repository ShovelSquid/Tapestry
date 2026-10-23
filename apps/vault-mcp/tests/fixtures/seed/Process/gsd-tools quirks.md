---
description: "gsd-tools behaviours that look broken but aren't, and the workaround for each."
created: 2026-10-22T23:00:00
last-used: 2026-10-22T23:00:00
source: seed
---

# gsd-tools quirks

- `requirements.ready-ids --raw` prints prose, not JSON, so executors may skip `requirements.mark-complete`. Check REQUIREMENTS.md after each plan; most CANV ids span several plans.
- `state.update-progress` says "phase scope is unscoped" and can reset percent or leave Current Plan wrong; fix STATE.md by hand.
- `verify-failure-directions` reports blockers on already-executed older plans; filter to the plan being checked.
- `query commit` makes commits without a Co-Authored-By line.
- `auto_advance: true` auto-approves plan checkpoints; Kaelen wants it on.
