# Bots M032 — Autonomous memory correctness: folder fallback, portable retention, episode provenance, and dream outcomes

Status: **closed** (2026-12-24; [closure record](../../closure/bots/032-status.md)). No schema migration or portable format-version bump; changes committed in this branch delivery.
Repository baseline: `84a4e9961949e8c39dfb34bc8876f4d3abd389ab`.
Source research: [Memory improvement review](../../research/2026-12-24-memory-improvement-review.md); referenced plans/records: [Memory M029](../memory/029-episode-retention-scope-and-retrieval-count.md), [Bots M030](../bots/030-demonstration-capture.md), [Bots M030 closure](../../closure/bots/030-status.md), [memory roadmap](../../subsystems/memory-roadmap.md), [bot memory roadmap](../../subsystems/bot-memory-roadmap.md).
Process: [planning process](../../003-planning-process.md). No new ADR, no schema migration.

## 1. Objective

Correct and harden autonomous-bot memory: fix the persistent-agent episode folder fallback, preserve episode retention classes through portable export/import with fail-closed compatibility, resolve M030's fallback-evidence acceptance gap without weakening admission, add stable provenance to the recent-episode context tail/inspector within its existing byte cap, distinguish skipped/succeeded/failed dream consolidation with safe logging, and reconcile M029's stale plain-chat count claim (current default is 8; do not restore 5).

Primary class: correctness/observability — scope resolution, memory fidelity, evidence admission, and maintenance legibility.

## 2. Readiness and dependencies

- **Hard:** none.
- **Interface:** `crates/eggui-store/src/agent_memory.rs`, `portable.rs`, `crates/eggui-server/src/bots/context.rs`, `bots/dream.rs`, M030 capture/admission/policy paths, portable format/checksum compatibility rule.
- **Operational:** Rust toolchain; deterministic store/server tests; no owner data.

## 3. Inspected current-state evidence

- `agent_memory.rs:408-417`: fallback query joins `folders bf ON bf.id = b.id` and uses `COALESCE(a.folder_id, bf.id)`; `bf.id = b.id` binds folder id to bot row id instead of the bot's folder relationship, so a persistent agent with NULL `folder_id` attached to a bot resolves no episode scope. Sibling queries show the intended relationship.
- `portable.rs:167-180,252,1440-1443`: `PortableMemoryEpisode` lacks `retention_class`; export selects 13 columns and import inserts 13 columns, so every imported episode lands on the default `warm` even if exported as `hot`, `cold`, or `archive`. Archive is excluded from model retrieval, so round-tripping can make an archive episode searchable. The bundle checksum causes older readers to refuse new-shape bundles fail-closed; new readers must still import legacy bundles without silently making unknown state searchable.
- At plan time, M030 closure (`plans/closure/bots/030-status.md:3-8,80-91`) was conditionally closed: fallback tool-call steps carry no per-step evidence and deterministic admission refuses them as `steps_unmapped`; the verified-work-item path has per-step evidence. B3 resolved this by narrowing acceptance item 1 to the verified-work-item path while keeping fallback refusal intentional and admission unchanged; the M030 closure now records **closed** (2026-12-24).
- `agent_memory.rs:352-372,547-550` selects up to 16 hot/warm episodes by recency; `bots/context.rs:511-550` renders sanitized title/summary while the inspector only shows a count — no stable episode reference/timestamp/source.
- `bots/dream.rs:200-350`: `consolidate_bot_memory` returns `Option<ConsolidationOutcome>` via `.ok()`, collapsing policy skip and store failure, so completed-dream consolidation has less visibility than adjacent cold maintenance.
- Current `memory_search` default is 8 (`main.rs:13817-13824,21873-21884`); M029's 5-result claim is stale.

## 4. Invariants and non-goals

- Fix the fallback join using the actual bot-folder relationship; preserve per-agent/per-folder predicates and scope isolation (own bot folder only; siblings/other bots/mismatched folders see none).
- Portable round-trip preserves all four labels and search eligibility; legacy bundles missing the field import without silently mapping to a searchable class (fail-closed default), and new bundles are refused by older readers via checksum; document this contract. No format-version bump unless required (then update ADR/docs and stop for approval).
- M030 admission stays fail-closed; do not weaken evidence checks or fabricate evidence. Narrow acceptance to verified-work-item path and keep fallback drafts unmapped/refused.
- Episode context tail stays within existing section byte cap; no second retrieval, no extra token budget, no instruction-like framing; inspector must identify exactly the episodes sent and keep truncation visible.
- Dream outcomes report safe bounded counts/class only; no raw DB text, no new autonomous behavior/model calls, no scheduling/policy changes.
- Do not restore 5-result default, do not change M014 gate or embeddings, no cross-bot memory sharing, no schema migration/export bump.

## 5. Expected changes

- **B1 folder fallback:** correct the `folders` join to the bot's folder (e.g., `bf.bot_id = b.id`, matching sibling queries) in `episode_scope_for_conversation`; add store test where the agent has NULL `folder_id` and attached bot folder is returned, with sibling/other-bot/mismatched-folder isolation.
- **B2 retention round-trip:** add `retention_class` to `PortableMemoryEpisode` and the export/import queries, validate `hot|warm|cold|archive`, and define `#[serde(default = ...)]` for legacy bundles as the non-searchable `archive` (fail-closed) rather than default `warm`. Add tests: export/import round-trips hot/warm/cold/archive; archive stays excluded from retrieval; legacy bundle missing the field imports as archive; new-shape bundle checksum refuses import by an old-shape reader (simulate/deserialize without field and assert checksum refusal). Update `architecture/memory.md` compatibility note.
- **B3 M030 acceptance narrowing:** keep capture/admission code fail-closed; update M030 plan/closure/roadmap/registry wording to scope acceptance item 1 to the verified-work-item path and explicitly record fallback refusal (`steps_unmapped`). Add/verify focused tests: fallback tool-call draft refused; verified path maps distinct per-step evidence; missing, stale/foreign evidence rejected; admission unchanged. Do not alter evidence checks.
- **B4 episode provenance:** include compact stable episode reference (e.g., `episode:<id>` or safe ID), timestamp, and source in the rendered recent-episode tail and section inspector, within the existing byte cap; keep sanitized title/summary and reference-material framing (not instructions). Add tests: inspector matches exactly sent episodes; truncation remains visible; cap unchanged; model-facing text treats episodes as reference data.
- **B5 dream consolidation outcomes:** replace collapsed `Option` result with an outcome enum distinguishing policy skip (and safe reason), success (bounded count), and store failure (safe failure class), updating call sites/logging and `on_wake_settled`; tests for paused/off/incognito skip, success, and simulated store failure with no raw DB details. Do not change scheduling or model calls.
- **M029 reconciliation:** mark M029 as superseded in part by M032 (B1/B2) and withdraw its stale plain-chat count slice in registry/plan note; no 5-result code change.

## 6. Ordered work packages

1. **WP1 — B1 folder fallback + isolation tests.**
2. **WP2 — B2 retention round-trip + fail-closed compatibility/checksum tests + docs.**
3. **WP3 — B3 M030 acceptance narrowing + admission regression tests + roadmap/closure/registry corrections.**
4. **WP4 — B4 episode provenance in tail/inspector within byte cap + tests.**
5. **WP5 — B5 consolidation outcome enum/logging + tests.**
6. **WP6 — M029 reconciliation and verification/closure.** Run focused store/server tests and full Rust gates; write `plans/closure/bots/032-status.md`; update registry, roadmaps, M030 closure/plan corrections, `bugs.md`/research status as needed.

## 7. Crash, cancel, error, and concurrency semantics

- Folder fallback returns no scope when the relationship is absent/mismatched; never widens visibility when structures are partial. Episode queries remain read-only and scoped.
- Portable import validates labels and IDs before insert; legacy/missing labels fail closed to archive; corrupt/foreign IDs still reject. No partial import changes (existing transaction semantics).
- Episode tail/provenance is deterministic and bounded; truncation is explicit and cannot exceed the existing cap; no additional store reads.
- Consolidation failures are caught as an outcome, logged with a bounded safe class, and never fail the overall dream/wake path; skips are distinguishable from failures. No new locks/timeouts.

## 8. Migration and compatibility

No schema migration. Portable bundle shape gains an episode field: new readers import legacy bundles (missing field → `archive`, non-searchable), and older readers refuse new-shape bundles via checksum fail-closed; document in `architecture/memory.md`. If a format-version bump proves necessary instead, stop and record the needed ADR rather than silently changing compatibility. Registry/roadmap corrections are documentation-only.

## 9. Focused and broad tests

- Store: folder fallback/isolation; retention round-trip/search eligibility; legacy bundle import; checksum refusal for old-shape reader; existing portable suite.
- Server: episode context provenance/truncation/inspector; dream skip/success/failure outcomes; M030 fallback refusal and verified per-step evidence tests; existing bot memory tests.
- Broad: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --all-targets --locked -- --test-threads=1`.

## 10. Verification commands

```bash
cargo test -p eggui-store -- --test-threads=1
cargo test -p eggui-server -- --test-threads=1
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
```

## 11. Docs

- `architecture/memory.md`: retention_class portable compatibility (legacy missing → archive; old-reader checksum refusal), episode provenance contract, M030 narrowed acceptance.
- `plans/closure/bots/032-status.md`: requirements-to-evidence matrix, commands/results, known limits.
- Correct M030 closure/plan acceptance wording and `plans/subsystems/bot-memory-roadmap.md`, `plans/subsystems/memory-roadmap.md`, `plans/registry.md` (including M029 reconciliation).

## 12. Acceptance

1. Persistent agent with NULL `folder_id` attached to a bot resolves that bot's folder episode scope and finds its qualifying episodes; sibling agents, another bot, and mismatched folders see none.
2. Portable round-trip preserves hot/warm/cold/archive and search eligibility; archive remains unretrievable; legacy bundles import with fail-closed archive default; new-shape bundles are refused by old readers via checksum; contract documented.
3. M030 acceptance is explicitly narrowed to the verified-work-item path; fallback drafts remain refused with `steps_unmapped`; distinct per-step evidence tests and rejection of missing/foreign/stale evidence pass; admission is not weakened.
4. Recent-episode tail and inspector identify exactly the sent episodes with stable reference, timestamp, and source within the existing byte cap; truncation remains visible; reference framing is safe.
5. Dream consolidation returns distinct skip/success/failure outcomes with bounded safe logging; skip vs failure tests pass; no raw DB details leak.
6. M029's stale 5-result claim is withdrawn in registry/plan note; current 8-result behavior remains.
7. Full Rust gates pass; closure record written.

## 13. Stop conditions

- Stop if the folder fallback cannot be fixed without widening scope beyond the bot's own folder.
- Stop if carrying `retention_class` requires a schema migration or a portable format-version bump/ADR; record instead of forcing.
- Stop if resolving M030's gap would require weakening admission/evidence checks or inventing evidence.
- Stop if episode provenance would exceed the existing section cap or require a second retrieval.
- Stop if dream outcome changes alter scheduling, wake behavior, or add model calls.

## 14. Closure evidence and handoff

Write `plans/closure/bots/032-status.md` with commits, requirement-to-evidence matrix, exact commands/results, compatibility evidence (legacy import + old-reader checksum refusal), M030 acceptance correction, and known limits. Update registry/roadmaps/M030 closure. Handoff: any future portable format bump or M030 per-step fallback evidence capture requires a separate plan.
