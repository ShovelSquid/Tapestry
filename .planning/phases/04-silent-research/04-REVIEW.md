---
phase: 04-silent-research
reviewed: 2026-10-22T00:00:00Z
depth: standard
files_reviewed: 33
files_reviewed_list:
  - apps/canvas/Cargo.toml
  - apps/canvas/src/embed.rs
  - apps/canvas/src/main.rs
  - apps/canvas/src/research_host.rs
  - apps/canvas/src/shell.rs
  - apps/canvas/src/space/cards.rs
  - apps/canvas/src/space/chip.rs
  - apps/canvas/src/space/edges.rs
  - apps/canvas/src/space/interact.rs
  - apps/canvas/src/space/mod.rs
  - apps/canvas/src/space/notice.rs
  - apps/canvas/src/space/pick.rs
  - apps/canvas/src/space/sources.rs
  - apps/canvas/src/space/test_support.rs
  - apps/canvas/src/space/undo.rs
  - apps/canvas/src/vault_host.rs
  - crates/research/src/clock.rs
  - crates/research/src/dismissed.rs
  - crates/research/src/lib.rs
  - crates/research/src/place.rs
  - crates/research/src/worker.rs
  - crates/research/tests/derive.rs
  - crates/research/tests/dismissed.rs
  - crates/research/tests/pace.rs
  - crates/research/tests/place.rs
  - crates/research/tests/worker.rs
  - crates/source-meta/src/lib.rs
  - crates/vault/src/frontmatter.rs
  - crates/vault/src/lib.rs
  - crates/vault/src/store.rs
  - crates/vault/tests/frontmatter.rs
  - crates/vault/tests/store.rs
  - crates/vault/tests/watch.rs
findings:
  critical: 1
  warning: 9
  info: 5
  total: 15
status: issues_found
---

# Phase 4: Code Review Report

**Reviewed:** 2026-10-22
**Depth:** standard
**Files Reviewed:** 33
**Status:** issues_found

## Narrative Findings (AI reviewer)

## Summary

I reviewed the Phase 4 diff (`bccf6e1^..HEAD`): the research worker wired into the canvas app, provider text written into vault notes, Keep, Dismiss and undo by whole-file restore, the dismissed ledger, the chip and popover, and Cmd-K.

Several parts hold up under adversarial tracing:
- `source_meta::neutralize` breaks every `[[` and trailing `^id`. It covers the vault's `marker_id` and `id_only` rules, and its Unicode-whitespace split is stricter than the vault's ASCII check.
- Frontmatter values are JSON-quoted.
- `openable_url` only lets `http` and `https` through.
- Old-worker batches are dropped on a vault switch.
- Keep and Dismiss carry base hashes.

The main problem is in the research crate. It writes its own files under `.tapestry/research/` with plain `std::fs` calls that follow symlinks. The Store guards that same folder against symlinks. Because this phase starts a worker for every vault the app opens, simply opening a crafted vault can overwrite a file outside it.

The other problems:
- A write that half-succeeds (file trashed or rewritten, then the journal append fails) leaves no undo entry and no ledger entry.
- An undo can race with a deferred Keep anchor.
- User notes that happen to have a `source:` key are treated as source cards.
- The UI thread reads files once per research batch.
- `TAPESTRY_RESEARCH` turns research off only for the exact value `0`.

## Critical Issues

### CR-01: Writes to the research ledger and state follow symlinks, so opening a crafted vault can overwrite files outside it

**File:** `crates/research/src/dismissed.rs:30-62`, `crates/research/src/state.rs:50-57` (now reached from `apps/canvas/src/research_host.rs:137-173` and `apps/canvas/src/vault_host.rs:463-473`)

**Issue:** The Store treats symlinks inside the vault as hostile. `append_event` refuses a symlinked `.tapestry` or journal, and `move_to_trash` refuses a symlinked trash. The research files in the same folder get no such check:
- `dismissed::append` runs `create_dir_all(.tapestry/research)` and then `OpenOptions::append` on `dismissed.jsonl`. Both follow symlinks.
- `dismissed::remove` runs `std::fs::write(".../dismissed.jsonl.tmp")`, which follows a symlink at that fixed name. The target file's contents are replaced with the ledger text before the rename.
- `State::save` does the same with `state.tmp`.

The worker calls `State::save` at startup whenever `roll_day` changes the day. That is always true for a vault with no `state.json`, or one with an old day. This phase starts a worker for every opened vault, with research on by default. So a vault (cloned repo, synced folder, shared zip) containing `.tapestry/research/state.tmp -> ~/.zshrc` overwrites `~/.zshrc` with JSON as soon as it is opened, with no user action. The dismissed ledger has the same flaw, triggered by undoing a Dismiss (`remove`) or by Dismiss (`append`, through a symlinked `.tapestry` or `research` folder).

**Fix:** Give the research writers the Store's checks. Refuse a symlinked `.tapestry`, `.tapestry/research` or target file. Create the temp file with `create_new` under a unique name, so a symlink planted at that name is never opened:
```rust
fn safe_dir(vault_root: &Path) -> std::io::Result<PathBuf> {
    let tap = vault_root.join(".tapestry");
    let dir = tap.join("research");
    for at in [&tap, &dir] {
        if std::fs::symlink_metadata(at).is_ok_and(|m| m.file_type().is_symlink()) {
            return Err(std::io::Error::other("symlinked research folder"));
        }
    }
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}
// temp write:
let tmp = dir.join(format!("dismissed.{}.{}.tmp", std::process::id(), nanos));
let mut f = std::fs::OpenOptions::new().write(true).create_new(true).open(&tmp)?;
f.write_all(kept.as_bytes())?;
std::fs::rename(&tmp, &path)?;
// append: refuse when symlink_metadata(&path) is a symlink; on unix also
// pass `custom_flags(libc::O_NOFOLLOW)`.
```
Apply the same fix to `State::save` and to `cache.rs`'s `with_extension("tmp")` writer.

## Warnings

### WR-01: Any user note with a `source:` frontmatter key is treated as a research source card

**File:** `crates/vault/src/frontmatter.rs:360-371`, `crates/source-meta/src/lib.rs:36-42`, `apps/canvas/src/space/sources.rs:81-105`

**Issue:** A note counts as a source card if it has any non-empty `source` scalar. `source: "Some Book"` or `source: https://...` is a very common Obsidian literature-note convention. Those notes are drawn as Kept source cards: the body is shortened by the 33-unit footer, a `{source value} · {date}` footer and an "Open link" button appear, and the explorer, the provenance code and the dedupe `seen` set all use them. On the store side, `card_dismissed`'s promise that "Dismiss can never trash a user's own note" holds only because the UI also checks `suggested == true`. The store itself only checks `source`. Any future caller that skips the UI check (a palette path, Phase 5) can trash such a note.

**Fix:** Require research's own markers: a `source` value from the known provider set *and* a `found` or `suggested` key. Put this in one shared predicate, used by both `source_meta::read` (or a new `is_research_card`) and `frontmatter::is_source_card`. Also make `card_dismissed` refuse unless `suggested` is literally `true`:
```rust
match map.get("suggested") { Some(Value::Bool(true)) => {}, _ => return Err(WriteError::NotFound(rel)) }
```

### WR-02: A Dismiss or Keep that fails after writing leaves the file changed with no undo entry, no ledger entry and no snapshot

**File:** `crates/vault/src/store.rs:1085-1094`, `crates/vault/src/store.rs:1040-1066`, `apps/canvas/src/vault_host.rs:512-526`

**Issue:** `card_dismissed` moves the card into the trash, then `append_event`, `append_event` and `journal_link_delta` each use `?`. If any of them fails (disk full, a journal symlink refused, a permission error), the function returns `Err` after the file is already gone. In `apply_queued_writes`:
- `apply_ledger` runs only on `Ok`, so the key never reaches `dismissed.jsonl` and research suggests the source again.
- `wrote` stays false, so no snapshot is published and the card stays on screen.
- The Space gets a failure: `snap_back` and the error copy fire, and no undo entry is pushed.

The user sees "couldn't dismiss" while the card has actually been trashed, and it can only be recovered by hand from `.tapestry/trash`. `card_kept` has the same shape: both files are written, then `append_event(...)?` (line 1065) fails, and the keep is not undoable.

**Fix:** Once the filesystem change has happened, return the `Outcome` even when journaling fails. For example, log the journal error, or return `Ok(outcome)` with a `journal_error` field. Or journal before the move and roll back the move if journaling fails. At minimum, in `card_dismissed`, call `apply_ledger` and publish a snapshot whenever `outcome.files` is non-empty.

### WR-03: A failed Keep can leave a stray `^id` in the user's prompting note, and the rollback error is discarded

**File:** `crates/vault/src/store.rs:1052-1057`

**Issue:** The prompting note is written first, then the card. If the card write fails, the code tries to restore the prompting note with `let _ = self.write_atomic(...)`. If that restore also fails, the user's own note keeps an inserted `^id`. The error returned names only the card, and there is no outcome or undo entry for the prompting note. The doc comment "A failed keep leaves no stray `^id` behind" is not guaranteed.

**Fix:** Write the card first, since it is research-owned and easy to retry, then the prompting note. Or, if the rollback fails, return an error that carries the prompting `FileChange`, so the Space can push an undo entry or show the specific failure:
```rust
if let Err(rollback) = self.write_atomic(prompting_rel, prompting_path, before.as_bytes()) {
    eprintln!("keep rollback failed for {prompting_rel}: {rollback}");
    // surface a Partial error carrying FileChange::new(prompting_rel, Some(before), Some(after))
}
```

### WR-04: Undo racing an in-flight deferred anchor makes the Keep impossible to undo

**File:** `apps/canvas/src/space/mod.rs:1003-1041`, `apps/canvas/src/space/mod.rs:1337-1339`, `apps/canvas/src/space/mod.rs:1360-1373`, `apps/canvas/src/space/mod.rs:1483-1490`

**Issue:** `undo()` calls `drop_pending_anchors`, which only removes anchors still in `pending_sources`. If the deferred `WriteKind::Anchor` CardKept has already gone into the outbox or is in flight, it reaches the Store first, because tickets are applied in order, and rewrites the card's `prompted-by`. The Undo's `Restore` expects the hash from right after the keep, so it fails with `Conflict`, and the entry is dropped ("the entry goes"). The anchor's report then finds no KeepSource entry on top (`merge_top` returns false). It pushes its own entry, which clears redo and only reverts the anchor. The result: the user pressed Undo, got the conflict notice, and `suggested: false` can no longer be undone.

**Fix:** In `undo()`, if a `WriteKind::Anchor { card }` for a file in the entry is in the outbox or `in_flight`, either remove it from the outbox, or defer the undo until it settles (re-queue the undo after the anchor report and its merge). Alternatively, let the Anchor settle path merge into a matching entry that `undo()` is currently restoring.

### WR-05: The UI thread reads files and parses every note for each research batch

**File:** `apps/canvas/src/research_host.rs:73-108` (called from `apps/canvas/src/space/mod.rs:1696` in the frame)

**Issue:** `fresh_sources` runs inside `queue_research` on the egui thread:
- It does `tapestry_research::dismissed::load(root)`, a synchronous file read.
- It parses YAML frontmatter for every note in the index (`source_meta::read`), with no `contains("source:")` prefilter.
- It does an O(notes) lowercase scan per command.

This breaks the phase's "drained every frame without waiting" contract. On a large vault, or a vault on a slow or network disk, a batch causes a visible frame hitch. The parsed source cards are already in `self.sources` (`SourceCache`), built once per snapshot.

**Fix:** Pass the Space's `SourceCache` keys in as the `seen` set. Keep a lowercase rel set per snapshot. Move the ledger check to the vault thread: `apply_queued_writes` can drop `CreateNote`s whose key is in the ledger, since it already owns the ledger. Or cache the ledger contents in the Space, refreshed when a Dismiss or Restore settles.

### WR-06: One `Exists` collision silently drops the rest of a research batch for good

**File:** `apps/canvas/src/space/mod.rs:1375-1393`, `apps/canvas/src/vault_host.rs:512-526`

**Issue:** A batch stops at its first failing command. Research batches are never retried, and `Exists` is deliberately silent. If the first `CreateNote` collides (the user created a same-named note between the worker's snapshot and the write, or two names differ only by Unicode normalization on APFS), cards 2 and 3 are never written. No notice appears. The deriver has already marked the topic as searched, so those sources do not come back.

**Fix:** Send each research `CreateNote` as its own write job (one `Sent` per card, all with `WriteKind::Research`), or let the vault thread continue past `Exists` for `Research` jobs. Then count each created card separately.

### WR-07: Only `TAPESTRY_RESEARCH=0` turns research off, so values like `false` or `off` leave it on and keywords still go to third parties

**File:** `apps/canvas/src/research_host.rs:113-119`

**Issue:** Any value other than `"0"` or `"1"` falls through to the default, which is on unless `TAPESTRY_SHOT` is set. A user who sets `TAPESTRY_RESEARCH=false`, `off`, `no` or ` 0` to stop network research still sends keywords from what they write to OpenAlex, arXiv, Wikipedia, DuckDuckGo and Tavily. This is a privacy-relevant opt-out that fails open.

**Fix:**
```rust
match get("TAPESTRY_RESEARCH").map(|v| v.trim().to_ascii_lowercase()).as_deref() {
    Some("0" | "false" | "off" | "no") => false,
    Some("1" | "true" | "on" | "yes") => true,
    Some(_) => false, // unknown value: fail closed
    None => get("TAPESTRY_SHOT").is_none(),
}
```

### WR-08: Research writes queued during a vault switch can land in the new vault

**File:** `apps/canvas/src/vault_host.rs:343-351`, `apps/canvas/src/vault_host.rs:566-590`, `apps/canvas/src/main.rs:1723-1733`

**Issue:** A `WriteJob` carries only a ticket and commands, not the root it was made for. The switch happens on the vault thread (`SelectRoot`, then `open_vault`, which scans the new vault). Until the new snapshot is published, the UI still sees the old root. During that window, `ResearchHost::poll` and `queue_research` keep accepting old-vault batches, and `pump` sends them. The next `apply_queued_writes` applies them to the newly active Store. `CreateNote` has no base hash, so cards for vault A's `Topic/...` are created in vault B (or fail with `Stopped` or `NotFound` and show "Couldn't add the sources research found"). The root cause predates this phase, but research is the first writer that produces writes on its own with no hash guard.

**Fix:** Put the root on each `WriteJob` (`root: PathBuf` taken from `self.root` in `Space::pump`). In `apply_queued_writes`, refuse a job whose root is not `active.root` and report it as `Stopped`.

### WR-09: After midnight the chip keeps showing "Out of searches" and the old counters until the next edit

**File:** `crates/research/src/worker.rs:154-160`, `crates/research/src/worker.rs:186-197`, `crates/research/src/worker.rs:296-306`

**Issue:** `roll_day` runs only at worker start and inside `query()`. `resting_status()`, which runs on Pause and SetDailyCap, and the idle loop never roll the day. A user who hit the cap sees "Out of searches" and "30 of 30 searches used today. Resets at midnight." long after midnight, even after toggling pause or changing the cap. Also, the search that uses the last allowed query ends with status `Idle` (line ~266) rather than `OutOfSearches`, so the chip only turns to the out state on the next edit.

**Fix:** Call `roll_day` and, when it returns true, `save()` and `counters()`, at the start of `resting_status`'s callers and on each loop iteration (it is cheap). After a search, use `self.resting_status()`-style logic so a spent cap shows at once:
```rust
let status = if asked > 0 && offline == asked { ResearchStatus::Offline } else { self.resting_status() };
```

## Info

### IN-01: The ledger rule depends on the command kind, not the operation

**File:** `apps/canvas/src/vault_host.rs:445-458`

**Issue:** Any `Restore` that takes a source card Some to None appends its key to the ledger, and any that takes one None to Some removes it. Today only Dismiss undo and redo do that. A later undoable delete, rename or CreateNote of a source-looking note would silently change the dismissed ledger (for example, redoing a plain delete would mark the source dismissed).
**Fix:** Pass the `Op` (or a "ledger" flag) with the `Restore` in the write request, and edit the ledger only for `Op::DismissSource` undo and redo.

### IN-02: The remembered caret line can come from text typed after the save

**File:** `apps/canvas/src/space/mod.rs:1180-1187`, `apps/canvas/src/space/mod.rs:2654-2662`

**Issue:** `caret_line(after, sent, editor.caret)` measures `editor.caret`, an offset into the *current* buffer, against `sent`, the body that was saved. If the user kept typing while the save was in flight, the line can point at a different paragraph. The `hash == note.hash` check does not catch this, because the hash is of `after`.
**Fix:** Record the caret when the save is sent (put it in `WriteKind::SaveBody` or on the editor's in-flight save) and use that value.

### IN-03: A comment on `Op::DismissSource` contradicts the undo behaviour

**File:** `apps/canvas/src/space/interact.rs:44`
**Issue:** "sent to the trash for good". Dismiss is undoable and the undo removes the ledger key.
**Fix:** Change it to "sent to the vault trash; undo restores it".

### IN-04: A vault-switch test can pass without testing anything

**File:** `apps/canvas/src/research_host.rs:731-749`
**Issue:** `a_vault_switch_drops_the_old_workers_batches` waits 50 ms and assumes vault 1's batch has been sent by then. If the worker is slower, no batch exists when the switch happens, and the test passes without exercising the drop.
**Fix:** Before calling `sync(&view_two)`, wait until the worker's channel has a pending `Write`, for example with a test hook or by peeking with `rx.try_recv` and re-sending. Or assert on the old worker's last message.

### IN-05: The embedding model downloads at app start whenever research is on

**File:** `apps/canvas/src/main.rs:336-342`
**Issue:** `embedder.start` runs at startup (the model is fetched over the network the first time) even when no vault or note is open. The popover's disclosure lists only the keyword services.
**Fix:** Start the model on the first `Edited` sent to research, or mention the model download in the disclosure.

---

_Reviewed: 2026-10-22_
_Reviewer: Claude (gsd-code-reviewer)_
_Depth: standard_
