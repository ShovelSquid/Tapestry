---
description: "human_needed is not passed: defer it in STATE.md and move on; any code change after a verification makes it stale."
created: 2026-10-22T23:00:00
last-used: 2026-10-22T23:00:00
source: seed
---

# Verification and human checks

- `phase.complete` refuses a phase whose VERIFICATION is `human_needed` or stale. Do not fake `passed`.
- Unattended path: log the human checks in `/Users/kaelencook/Tapestrees/core/.context/HUMAN-QUESTIONS.md`, add the phase to STATE.md "Deferred Verification" as `verification_deferred_human`, continue with `roadmap.analyze` next_phase. Kaelen closes it later with `/gsd-verify-work N`.
- Any commit after a verification (review fixes) makes it stale: re-run the verifier before deciding.
- Code-review findings that break a requirement in normal use (e.g. Phase 2 WR-01) get fixed before verification closes.

Related: [[Open/Hands-on checks|the checks deferred so far]]
