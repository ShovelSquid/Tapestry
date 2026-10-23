---
description: "On-disk conventions: frontmatter keys, links, Folder.md world keys, trash, journal."
created: 2026-10-22T23:00:00
last-used: 2026-10-22T23:00:00
source: seed
---

# Vault format

- Cards: `x`, `y`, `w`, `h` in note frontmatter, written only on release. `created:` is UTC without suffix.
- Folders: `world-x`, `world-y` in the parent folder's units and `world-scale` relative to the parent, in `Folder/Folder.md` (HUMAN-QUESTIONS #23, hard to reverse).
- Links: a block-ref wikilink to `Note#^id` with `|description`, written on a source line; removing a connection keeps the text.
- Removed notes move to `.tapestry/trash/`; undo uses hash-checked Restore. A hidden journal under `.tapestry/` records creates, links and edits for replay.
- All writes go through the single-writer `crates/vault` Store, which refuses to write if the file changed since it was read.
