---
description: "The unattended loop: loop prompt, drivers, pacing, stop files, and the headless early-exit risk."
created: 2026-10-22T23:00:00
last-used: 2026-10-22T23:00:00
source: seed
---

# GSD loop

- The loop prompt is `/Users/kaelencook/Tapestrees/core/.context/GSD-LOOP-PROMPT.md`. Each step re-reads state from disk, does one GSD step, and answers GSD's own questions instead of waiting.
- In-session: `/loop` with no interval (self-paced). Context grows; only Kaelen can `/clear`.
- Headless driver: `/Users/kaelencook/Tapestrees/core/.context/run-gsd-loop.sh` runs one fresh `claude -p --permission-mode auto` per step. Stop with `touch .context/STOP-GSD-LOOP`; logs in `.context/gsd-loop-logs/` (empty until a step ends).
- 2026-10-22: the first headless step committed two 03-04 tasks then exited with no status line, leaving task 3 uncommitted. Headless sessions may not wait for background subagents.
- Better driver candidate: an Agent SDK script with streamed events, idle and hard timeouts, commit detection (ideas from `~/Tapestrees/mergin/autonomy/run.sh`), no push, `auto` permissions.
- Never run two drivers at once.

Related: [[Process/Executor dispatch and isolation|every step that executes a plan hits this guard]], [[Open/Agent memory experiment|this vault is meant to hold what the loop learns]]
