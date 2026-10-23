---
phase: "4"
slug: "silent-research"
# status lifecycle: draft (seeded by plan-phase) → validated (set by validate-phase §6)
# audit-milestone §5.5 distinguishes NOT-VALIDATED (draft) from PARTIAL (validated + nyquist_compliant: false) (#2117)
status: draft
nyquist_compliant: false
wave_0_complete: false
created: "2026-10-22"
---

# Phase 4 — Validation Strategy

> Per-phase validation contract for feedback sampling during execution. Derived from `04-RESEARCH.md` § Validation Architecture.

---

## Test Infrastructure

| Property | Value |
|----------|-------|
| **Framework** | Rust built-in `#[test]`; headless `egui::Context` for paint and interaction (as in Phase 3) |
| **Config file** | none |
| **Quick run command** | `cargo test -p <crate> --offline <filter>` (e.g. `cargo test -p tapestry-canvas-app --offline research_host::`) |
| **Full suite command** | `cargo test -p tapestry-research -p tapestry-vault -p tapestry-source-meta -p tapestry-embed -p tapestry-canvas-app --offline && cargo build --workspace --offline` |
| **Estimated runtime** | ~120 seconds (warm) |

---

## Sampling Rate

- **After every task commit:** Run the quick command for the touched module
- **After every plan wave:** Run the full suite command
- **Before `/gsd-verify-work`:** Full suite must be green; live smoke and fixture screenshot logged to `.context/HUMAN-QUESTIONS.md`
- **Max feedback latency:** 120 seconds

---

## Per-Task Verification Map

Requirement-level map; the planner assigns task IDs.

| Requirement | Behavior | Test Type | Automated Command | File Exists | Status |
|-------------|----------|-----------|-------------------|-------------|--------|
| RSRCH-01 | Topic change after idle → one query; same topic → none (core) | unit | `cargo test -p tapestry-research --offline --test derive` | ✅ | ⬜ pending |
| RSRCH-01 | Successful `SaveBody` report yields exactly one `Edited`; none per keystroke | unit | `cargo test -p tapestry-canvas-app --offline space::tests::saved_bodies_feed_research` | ❌ W0 | ⬜ pending |
| RSRCH-01 | `Embedder: Embed` gives 256-d vectors, `None` before ready | unit | `cargo test -p tapestry-canvas-app --offline embed::` | ❌ W0 | ⬜ pending |
| RSRCH-02 | Provider parsing, spacing, fallback, Tavily only when keyed (core) | unit | `cargo test -p tapestry-research --offline --test providers` | ✅ | ⬜ pending |
| RSRCH-02 | `providers_from_env` honors `TAVILY_API_KEY` / `OPENALEX_API_KEY`; DDG last | unit | `cargo test -p tapestry-canvas-app --offline research_host::providers_follow_env` | ❌ W0 | ⬜ pending |
| RSRCH-02 | Live smoke (agent-run, ignored) | live | `cargo test -p tapestry-research --offline --test live -- --ignored` | ✅ | ⬜ pending |
| RSRCH-03 | `plan_sources` places at 230 × 240 with no overlap | unit | `cargo test -p tapestry-research --offline --test place` | ✅ (extend) | ⬜ pending |
| RSRCH-03 | Research write batch via `WriteKind::Research` creates cards, no undo entry, failure notice once | integration | `cargo test -p tapestry-canvas-app --offline space::tests::research_batch_` | ❌ W0 | ⬜ pending |
| RSRCH-03 | Suggested vs kept card paint; footer buttons only at ≥ 9 px | headless paint | `cargo test -p tapestry-canvas-app --offline space::sources` | ❌ W0 | ⬜ pending |
| RSRCH-03 | Provenance edge dashed/solid, not pickable | headless paint + pick | `cargo test -p tapestry-canvas-app --offline space::sources::provenance` | ❌ W0 | ⬜ pending |
| RSRCH-03 | `CardKept` flips `suggested`, reuses/inserts `^id`, writes `prompted-by`, returns files; undo restores | vault + app | `cargo test -p tapestry-vault --offline --test store card_kept` | ❌ W0 | ⬜ pending |
| RSRCH-03 | `splice_source_keep` byte-preserving | unit | `cargo test -p tapestry-vault --offline --test frontmatter source_keep` | ❌ W0 | ⬜ pending |
| RSRCH-04 | Never touches prompting note; skips present/dismissed (core) | unit | `cargo test -p tapestry-research --offline --test place` | ✅ | ⬜ pending |
| RSRCH-04 | `CardDismissed` trashes + ledger append before snapshot; undo/redo | vault + app | `cargo test -p tapestry-vault --offline --test store card_dismissed` | ❌ W0 | ⬜ pending |
| RSRCH-04 | Duplicate `source_key` across racing batches dropped | unit | `cargo test -p tapestry-canvas-app --offline space::tests::research_dupes_dropped` | ❌ W0 | ⬜ pending |
| RSRCH-04 | Keep while prompting note is edited defers the anchor | app e2e | `cargo test -p tapestry-canvas-app --offline space::tests::keep_defers_anchor_while_editing` | ❌ W0 | ⬜ pending |
| RSRCH-04 | Provider `[[X]]` text does not create a link | unit | `cargo test -p tapestry-source-meta --offline render_neutralizes_links` | ❌ W0 | ⬜ pending |
| RSRCH-05 | Cap and pause persist; midnight reset (core) | unit | `cargo test -p tapestry-research --offline --test state` | ✅ | ⬜ pending |
| RSRCH-05 | Lowering cap ≤ today → `OutOfSearches` at once | unit | `cargo test -p tapestry-research --offline --test worker cap_lowered_shows_out_of_searches` | ❌ W0 | ⬜ pending |
| RSRCH-05 | Chip status mapping, popover Pause/SetCap | headless UI | `cargo test -p tapestry-canvas-app --offline space::chip` | ❌ W0 | ⬜ pending |
| RSRCH-05 | `ResearchHost` restarts on root change; Snapshot only on new generation | unit | `cargo test -p tapestry-canvas-app --offline research_host::` | ❌ W0 | ⬜ pending |
| RSRCH-06 | Stalled `Http` never blocks; repeat from cache (core) | unit | `cargo test -p tapestry-research --offline --test worker` | ✅ | ⬜ pending |
| RSRCH-06 | App-level: no frame stall while provider stalls | integration | `cargo test -p tapestry-canvas-app --offline research_host::a_stalled_provider_never_stalls_a_frame` | ❌ W0 | ⬜ pending |

*Status: ⬜ pending · ✅ green · ❌ red · ⚠️ flaky*

---

## Wave 0 Requirements

- [ ] `apps/canvas/src/research_host.rs` tests module: mock `Http` (copy `RouteHttp` from `crates/research/tests/worker.rs`), `FakeClock`, temp vaults (`space::test_support::temp_nested_vault`)
- [ ] Source-card fixture vault (one own note, two suggested, one kept with `prompted-by: "X.md#^id"`)
- [ ] `crates/vault/tests/store.rs`: replace `card_events_append_without_note_writes` with `card_kept_*` / `card_dismissed_*`

---

## Manual-Only Verifications

| Behavior | Requirement | Why Manual | Test Instructions |
|----------|-------------|------------|-------------------|
| Live providers answer | RSRCH-02 | Network; agent-run, logged to HUMAN-QUESTIONS (not gated on a person) | Run the ignored live tests and record results |
| Fixture screenshot of suggested/kept cards | RSRCH-03 | Visual; agent-run, logged | `TAPESTRY_RESEARCH=0 TAPESTRY_VAULT=<fixture> TAPESTRY_GOTO=<folder> TAPESTRY_SHOT=<png>:3 cargo run -p tapestry-canvas-app --offline` |

---

## Validation Sign-Off

- [ ] All tasks have `<automated>` verify or Wave 0 dependencies
- [ ] Sampling continuity: no 3 consecutive tasks without automated verify
- [ ] Wave 0 covers all MISSING references
- [ ] No watch-mode flags
- [ ] Feedback latency < 120s
- [ ] `nyquist_compliant: true` set in frontmatter

**Approval:** pending
