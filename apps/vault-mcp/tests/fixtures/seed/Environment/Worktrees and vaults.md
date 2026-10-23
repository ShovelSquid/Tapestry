---
description: "Tapestry worktrees under ~/Tapestrees, the ~/Tree Obsidian vault, and the separate MCP app in the windows worktree."
created: 2026-10-22T23:00:00
last-used: 2026-10-22T23:00:00
source: seed
---

# Worktrees and vaults

- Parallel work lives in git worktrees under `~/Tapestrees/`; this milestone is `core` on branch `ws/core`. Each branch has its own `.planning/STATE.md`.
- `~/Tree` is the shared Obsidian vault: symlinks to Claude memory, `.planning`, `.context`; `Connections/` holds Claude's notes and Session Log; `Conversations/` holds auto logs. Its structure is meant to emerge, so don't impose folders there.
- The `tapestry` MCP server attached to sessions comes from the `windows` worktree's Electron app (`app/out/main/mcp.js`), a different codebase from the Rust canvas.
- Other drivers: `~/Tapestrees/mergin/autonomy/` (pushes and skips permissions by default; don't use as-is).

Source: `/Users/kaelencook/.claude/projects/-Users-kaelencook-Tapestry/memory/obsidian-vault-shared-memory.md`, `/Users/kaelencook/.claude/projects/-Users-kaelencook-Tapestry/memory/worktree-orchestration-board.md`.
