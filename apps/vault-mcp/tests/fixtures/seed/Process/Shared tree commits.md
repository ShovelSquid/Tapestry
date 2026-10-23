---
description: "Shared worktree: claim files, stage explicit paths, check git show --stat HEAD, never push or stash blindly."
created: 2026-10-22T23:00:00
last-used: 2026-10-22T23:00:00
source: seed
---

# Shared tree commits

- Claim before editing: `tools/claims/claim task ...`, `tools/claims/claim add <file> --lock ... -m ...`, release when done. Dormant claims don't block.
- `git commit` takes the whole index, so a peer's staged files ride along. Check `git diff --cached --name-only` before and `git show --stat HEAD` after every commit.
- Never `git add -A/./-u`, `commit -a`, bare `git stash`, `reset --hard`, `clean` in a shared tree. Never push.
- Tool state files stay uncommitted: `.gsd/dispatch-isolation-sentinel.json`, `.planning/state.json`, `.planning/milestone.lock`.

Source: `/Users/kaelencook/.claude/projects/-Users-kaelencook-Tapestry/memory/commit-only-your-own-paths.md`.
