---
description: "Summary of how GSD work runs unattended in ws/core and the traps to avoid."
created: 2026-10-22T23:00:00
last-used: 2026-10-22T23:00:00
source: seed
---

# Process

GSD drives the milestone: plan, check, execute (one executor at a time), review, verify. Runs are unattended; nothing should wait on Kaelen.

- [[Process/GSD loop|How the loop is started, paced and stopped]]
- [[Process/Executor dispatch and isolation|Why executors run sequentially and the guard that refuses them]]
- [[Process/Shared tree commits|Commit rules in a tree other sessions share]]
- [[Process/Verification and human checks|What to do with human_needed and stale verifications]]
- [[Process/gsd-tools quirks|Known gsd-tools behaviours that look like bugs]]
