---
description: "Executors run sequentially on the main tree; force the isolation sentinel with matching zero-padded ids before each dispatch."
created: 2026-10-22T23:00:00
last-used: 2026-10-22T23:00:00
source: seed
---

# Executor dispatch and isolation

- `worktree.base-check` says `shouldDegrade: true` (origin/HEAD is an unrelated old commit), so executors run one at a time on the main working tree, never in agent worktrees.
- Before each `gsd-executor` Agent call: `node ~/.claude/gsd-core/bin/gsd-tools.cjs query dispatch-isolation --raw --phase 03 --plan 04 --force-isolation none`.
- The ids must match the prompt text exactly, zero-padded ("Execute plan 04 of phase 03"). The guard extracts them with a regex; `--phase 3` against "phase 03" is a mismatch and the dispatch is refused with "missing isolation=worktree".
- The sentinel goes stale after 10 minutes, and any plain `dispatch-isolation --raw` call rewrites it.
- Pass executors file paths to read rather than inlining the workflow files.

Sources: `/Users/kaelencook/.claude/projects/-Users-kaelencook-Tapestry/memory/stale-origin-head-breaks-worktree-isolation.md`, `/Users/kaelencook/.claude/projects/-Users-kaelencook-Tapestry/memory/gsd-execute-phase-in-conductor.md`.
Related: [[Process/GSD loop|the loop dispatches an executor for every plan]]
