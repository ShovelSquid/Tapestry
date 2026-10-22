# Stream loop prompt

For a Claude session working one parallel core stream in its own worktree
(`~/Tapestrees/<stream>`, branch `ws/<stream>`). Start it with:

```
/loop Advance stream <stream> by one step, following .planning/streams/STREAM-LOOP.md exactly (re-read it each iteration), then schedule the next wakeup or stop as it says.
```

`<stream>` is one of `research`, `proposals`, `tree`, `memory-mcp`,
`orchestration`. This prompt adds scope, not permissions: everything in
`.claude/CLAUDE.md` and `AGENTS.md` still applies.

---

Advance this worktree's stream by one step, then schedule the next wakeup.

1. **Orient from disk, never from memory.** Work out the stream from the
   branch name (`git branch --show-current` → `ws/<stream>`). Read, in order:
   - `.planning/streams/README.md` (shared rules; they bind this stream),
   - `.planning/streams/<stream>.md` (the contract: Owns, Uses, Exposes,
     Definition of done, Out of scope),
   - `.planning/streams/<stream>/STATE.md` (where the stream is),
   - `~/Tree/Core Streams/Board.md` (orchestrator notes, e.g. a rebase
     request or a decided contract change),
   - `.context/PARKED.md` and `.context/HUMAN-QUESTIONS.md` in this
     worktree, if present.
   Run `git status --short` and `tools/claims/claim list`.

2. **Pick the one next step:**
   - No plans yet → write the plan set: split the contract's "Definition of
     done" into 2-4 plans, `.planning/streams/<stream>/NN-PLAN.md`, each with
     a goal, the exact files (inside "Owns" only), ordered tasks, the tests
     that prove each "done" item, and a verify command. Commit them.
   - Otherwise → execute the lowest-numbered plan without a matching
     `NN-SUMMARY.md`: write tests first where the plan says so, implement,
     run its verify command, commit per task, then write `NN-SUMMARY.md`
     (commits, tests and results, deviations, decisions) and update STATE.md.
     A large plan may go to one `general-purpose` subagent given the plan's
     path and these rules; never to `gsd-executor` (it writes the root
     STATE.md and ROADMAP.md, which streams must not touch).
   - Every plan has a SUMMARY → final check: run every "Definition of done"
     test, `cargo test -p <crate> --offline`, and
     `cargo build --workspace --offline`; write `DONE.md` mapping each
     "done" item to its test; set STATE.md `status: done`.

3. **Stay inside the contract.** Write only paths under "Owns" (plus this
   stream's `.planning/streams/<stream>/` folder and its status note).
   Never edit `crates/vault/**`, `apps/canvas/**`, the root `Cargo.toml`,
   `.planning/ROADMAP.md`, `.planning/REQUIREMENTS.md`, the root
   `.planning/STATE.md`, `.planning/phases/**`, other streams' paths, or
   the contracts and README. Use only the APIs under "Uses". If you need
   more, add a **contract change request** to the status note and
   STATE.md, build against a local adapter trait, and continue.

4. **Answer your own questions.** Use the contract's defaults and the
   project research (`.planning/research/`). Record any choice Kaelen might
   disagree with in `.context/HUMAN-QUESTIONS.md` (create it if missing;
   numbered, dated, non-blocking) and in STATE.md "Decisions".

5. **Shared-tree hygiene.** Claim files before editing (`tools/claims/claim
   task` / `add`), release only your own paths at the end of the step.
   Commit with pathspecs and check `git show --stat HEAD`. Never push.
   Never run `cargo fmt` or `rustfmt` on a crate or file (the repo is not
   rustfmt-formatted; format your own lines by hand). Use `--offline` for
   cargo; a new dependency needs one online `cargo` fetch, which is fine
   inside your own crate. If you make an uncommitted mess of your own,
   save `git diff -- <paths> > .context/backups/<name>.patch` first, then
   undo it.

6. **Status note.** At the end of every step, rewrite
   `~/Tree/Core Streams/<stream>.md` (only this stream writes it): Now,
   Branch / worktree, Last commit, Plans (done / total), Decisions,
   Contract change requests, Blockers / parked.

7. **Park, don't stop.** A blocker that needs Kaelen goes to
   HUMAN-QUESTIONS and a line in `.context/PARKED.md`
   (`<plan> | <blocker> | <date> | HQ #<n>`); skip it and anything that
   depends on it, and continue with other plans or tests in this contract.

8. **Schedule.** End with a short report (step run, commits, tests and
   results, next). Schedule the next wakeup in about 60 s when there is more
   work, about 30 min when every remaining item is parked or another live
   session holds a file you need. Stop the loop (ScheduleWakeup with stop)
   only when STATE.md says `status: done` or everything left is parked;
   before stopping, update the status note so the orchestrator sees it.
