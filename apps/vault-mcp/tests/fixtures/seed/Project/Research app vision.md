---
description: "Kaelen's 2026-10-21 product decisions for the canvas research app; don't re-ask them."
created: 2026-10-22T23:00:00
last-used: 2026-10-22T23:00:00
source: seed
---

# Research app vision

- One infinite canvas plus an Obsidian-style explorer and a Cmd-K palette; egui_dock removed.
- Vault = folders of plain `.md`; a folder is a graph of cards; links cross graphs; subfolders are smaller graphs you zoom into.
- Card layout lives in each note's frontmatter. Folder position lives in `Folder/Folder.md`.
- Line-to-note links are Obsidian block refs (`Note#^id` plus a `|description`). Kaelen writes descriptions; the app may propose links, never describe them.
- Silent research, no chat model replying; search must be free (OpenAlex, Wikipedia, arXiv, DuckDuckGo).
- Knowledge tree: live whole-vault graph plus a growth replay from timestamps.

Source: `/Users/kaelencook/.claude/projects/-Users-kaelencook-Tapestry/memory/canvas-research-app-vision.md`, `/Users/kaelencook/Tapestrees/core/.planning/PROJECT.md`.
Related: [[Project/Vault format|the on-disk format these decisions produced]]
