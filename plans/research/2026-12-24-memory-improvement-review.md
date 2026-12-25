# Memory Improvement Review — 2026-12-24

Status: research review only; no product code changed. Reviewed the current checkout at `84a4e99`. The candidates below are intentionally small, evidence-led slices, not new memory subsystems.

**2026-12-24 implementation note:** the resulting plans are implemented and recorded in the closure records linked from [the registry](../registry.md). Bots M032 B3 resolved the M030 fallback-evidence item by narrowing acceptance item 1 to verified-work-item captures while keeping fallback refusal explicit (`steps_unmapped`); Bots M030 is now **closed**. Memory M030 remains **conditionally closed** because its acceptance item 2 scale-fixture p95 measurement is unmeasured (the opt-in fixture fails before timing).

## Executive shortlist

**Chat memory — highest-value next work**
1. Reduce the measured 50k fact and unified-search p95 misses without changing the default retrieval version.
2. Address awareness-map staleness beyond the existing 10,000-row reconciliation cap.
3. Preserve a safe, actionable reason when chat memory or summary reads are unavailable.
4. Decide and test whether global-scope chats should receive a global-only awareness map.

**Bot/agent memory — highest-value next work**
1. Fix the persistent-agent episode folder fallback and test isolation.
2. Preserve episode retention classes through portable export/import.
3. Resolve M030’s conditional fallback: capture verified per-step evidence or explicitly narrow acceptance.
4. Give recent episode context stable provenance within its existing byte cap.

## Current state and decision gates

- The roadmap marks Memory M028 episode retrieval **closed** and M029 retention/scope/count corrections **ready** (`plans/subsystems/memory-roadmap.md:46-47`). M029’s plain-chat count assertion is stale: the current tool contract defaults `memory_search` to 8 (`crates/eggui-server/src/main.rs:13817-13824`), and the handler uses that default for unified search (`crates/eggui-server/src/main.rs:21873-21884`). Do not re-propose the old 5-result fix.
- `since_ms` is already part of unified-search contract and filter hash (`crates/eggui-server/src/main.rs:13822`; `crates/eggui-store/src/agent_memory.rs:2104-2105,2214-2219,2268-2275`). Treat it as existing behavior, not a missing feature.
- Memory M011–M017 are closed. The 50k `test-debug` p95 is 183.452 ms for fact v4 vs 75 ms target and 302.100 ms for unified search vs 100 ms target; awareness snapshot p95 is 3.815 ms vs 15 ms target. These are fixture measurements, not production latency claims (`plans/closure/memory/015-status.md:230-238`).
- Awareness reconciliation is bounded at 10,000 rows; closure records stale maps at 50k and 100k while exact counts remain available (`plans/closure/memory/015-status.md:238`; `plans/closure/memory/017-status.md:201-207`).
- M004 remains unauthorized and v5 remains default-off; M014 embeddings are blocked (`plans/subsystems/memory-roadmap.md:3,45,52,55-57`). No candidate authorizes embeddings or a retrieval-version flip.
- At review time M030 was conditionally closed: fallback captured tool-call steps had no per-step evidence and admission refused them (`plans/closure/bots/030-status.md:3-8,80-91`). Bots M032 B3 resolved this by narrowing acceptance item 1 to the verified-work-item path and keeping fallback refusal explicit and intentional; the M030 closure records **closed** on 2026-12-24.

## Chat-memory candidates

### C1 — Reduce large-corpus lexical search latency (P1)

**Evidence.** The 50k fact-v4 and unified-search p95s exceed their recorded targets in test-debug evaluation (`plans/closure/memory/015-status.md:230-238`). Unified search builds and executes the shared lexical query and computes totals before paging (`crates/eggui-store/src/agent_memory.rs:2214-2248,2268-2288`).

**Bounded slice.** Profile the existing query and indexes on deterministic 1k/10k/50k fixtures; change only the measured hot path. Keep v4 as default and v5 candidate off.

**Acceptance.** Retain correctness/scope/cursor results and report before/after p95 on the same fixture. Do not call test-debug numbers production performance.

### C2 — Keep awareness maps useful above the reconciliation cap (P1)

**Evidence.** Awareness is stale by design over 10,000 rows at 50k/100k (`plans/closure/memory/015-status.md:238`; `plans/closure/memory/017-status.md:205-206`). Chat reserves bounded awareness bytes and snapshots only when awareness is allowed (`crates/eggui-server/src/memory.rs:517-569`).

**Bounded slice.** Add a bounded incremental/partitioned freshness path, or narrow the stale contract if that cannot be done safely. Preserve byte/facet caps; do not simply raise the full-reconcile limit.

**Acceptance.** Deterministic tests show new/deleted items and change cursors become visible over the cap, with exact scope isolation and bounded work/memory.

### C3 — Make unavailable chat-memory reads diagnosable without leaking store details (P2)

**Evidence.** Conversation/project summary reads discard errors with `.ok().flatten()` (`crates/eggui-server/src/memory.rs:477-488`). Retrieval errors become only `status_snapshot("unavailable", ...)` (`:493-509`); awareness snapshot errors are converted to absence (`:554-569`).

**Bounded slice.** Record a safe reason class in the run snapshot/inspector (e.g. retrieval unavailable vs awareness unavailable vs summary unavailable). Do not persist SQL text, paths, or raw errors.

**Acceptance.** Inject each failure independently; chat proceeds, the owner can see the reason, and sensitive details do not enter the prompt or snapshot.

### C4 — Evaluate global-scope awareness parity (P2; policy check first)

**Evidence.** The chat awareness gate requires a project folder (`folder.is_some()`) as well as search/open being enabled (`crates/eggui-server/src/memory.rs:517-519`), so global chats do not receive a map even when global memory is applicable.

**Bounded slice.** Confirm intended product behavior first. If desired, render only the effective global scope in global chats, using current byte cap and cursor rules. This is an extension, not a privacy-defect claim.

**Acceptance.** Global-only, project-only, inherited-global, paused, incognito, and off-mode tests prove no cross-scope content is exposed.

### C5 — Lock down temporal-filter and cursor behavior (P3; test-first)

**Evidence.** `since_ms` is accepted by the tool and participates in the filter-bound cursor (`crates/eggui-server/src/main.rs:13822-13824`; `crates/eggui-store/src/agent_memory.rs:2104-2105,2261-2275`). This review found no current semantic defect to change.

**Bounded slice.** Add focused store tests for `since_ms` with paging, equal timestamps, changed filters, and subject/scope changes. Fix only a failing contract case.

**Acceptance.** A cursor cannot continue under a different temporal filter or subject; pages stay within the requested time window and effective scope.

## Bot/agent-memory candidates

### B1 — Correct the persistent-agent episode-folder fallback (P1)

**Evidence.** The fallback query joins `folders bf ON bf.id=b.id` and then uses `COALESCE(a.folder_id,bf.id)` (`crates/eggui-store/src/agent_memory.rs:408-417`). The ready M029 plan describes the same folder-binding defect (`plans/implementation/memory/029-episode-retention-scope-and-retrieval-count.md:1-4,13-16`).

**Bounded slice.** Resolve the fallback through the bot’s actual folder relationship and add a persistent-agent test where the agent row lacks a folder id. Preserve per-agent/per-folder predicates on episode search (`crates/eggui-store/src/agent_memory.rs:453-468`).

**Acceptance.** The intended agent sees its own scoped episodes; sibling agents, another bot, and mismatched folders see none.

### B2 — Round-trip episode retention class in portable memory (P1)

**Evidence.** Export selects episode columns without `retention_class` (`crates/eggui-store/src/portable.rs:252`); import inserts the same reduced set (`crates/eggui-store/src/portable.rs:1440-1443`). Retention controls search eligibility (`plans/subsystems/memory-roadmap.md:46-47`).

**Bounded slice.** Rebase the ready M029 portability slice and carry the class through the existing bundle path. Keep the format/checksum compatibility rule explicit; do not silently map missing labels to a more searchable class.

**Acceptance.** Export/import round-trips hot, warm, cold, and archive labels and preserves search eligibility; older-reader behavior matches the documented fail-closed contract.

### B3 — Resolve M030’s fallback evidence gap (P1)

**Evidence.** M030 fallback tool-call steps have no per-step evidence and deterministic admission rejects them as unmapped; closure recommends retaining active/closing status until corrected or acceptance is rewritten (`plans/closure/bots/030-status.md:3-8,80-91`).

**Bounded slice.** Either capture a verified stored evidence reference for each supported fallback step, or narrow M030 acceptance to the verified-work-item path. Keep admission fail-closed; do not weaken evidence checks to make the draft pass.

**Acceptance.** Add a focused test for the chosen behavior, including distinct per-step evidence and rejection of missing, stale, or foreign evidence.

### B4 — Make the recent-episode context tail inspectable (P2)

**Evidence.** The bot tail selects up to 16 hot/warm episodes by recency (`crates/eggui-store/src/agent_memory.rs:352-372,547-550`). Prompt rendering includes sanitized title and summary, while the section detail is only a count (`crates/eggui-server/src/bots/context.rs:511-550`).

**Bounded slice.** Include a compact stable episode reference and timestamp/source in the rendered tail and/or inspector, without adding a second retrieval or increasing the section cap.

**Acceptance.** The inspector identifies exactly the episodes sent; truncation remains visible; model-facing text treats the episode as reference material, not instruction.

### B5 — Distinguish skipped and failed dream maintenance (P2)

**Evidence.** On completed dreams, consolidation success is logged, but `consolidate_bot_memory` returns `.ok()` and collapses store errors to `None` (`crates/eggui-server/src/bots/dream.rs:228-259,299-338`). Cold-maintenance failures do warn, so consolidation has less visibility than its adjacent step (`:240-256`).

**Bounded slice.** Return a small outcome enum for policy skip, success, and store failure; log or expose only bounded counts and a safe failure class. No new autonomous behavior or model call.

**Acceptance.** Test paused/off/incognito skip, successful consolidation, and store failure; only the failure is reported failed, with no raw database details.

## Separate implementation slices

### Chat memory

1. **Capacity and freshness:** C1 query/index correction plus C2 bounded awareness freshness. Run the same deterministic scale matrix and keep retrieval v4 default.
2. **Run legibility:** C3 safe failure classes and C5 filter/cursor contract tests. No prompt change or raw error persistence.
3. **Optional policy extension:** C4 only after confirming global-map intent; enforce global-only scope and existing caps.

### Bot/agent memory

1. **M029 correctness:** B1 folder fallback and B2 retention round-trip, each with regression tests and explicit bundle compatibility behavior. Reconcile M029’s stale count claim rather than implementing it.
2. **Evidence quality:** B3 choose a fail-closed M030 resolution; B4 add bounded provenance to recent episode context.
3. **Maintenance visibility:** B5 distinguish skip/success/failure without changing dream scheduling or memory policy.

## Non-goals and blocked items

- No M014 embedding implementation, vector service, model-driven retrieval/query rewrite, or M004 gate bypass. The current lexical default stays unchanged.
- No v5 default flip: M015/M017 retain latency misses and v5 recall concerns; latency remediation alone is not retrieval-quality authorization.
- No LongMemEval/LoCoMo owner-data claim. The owner dataset was not supplied (`plans/closure/memory/015-status.md:275-276`).
- No automatic playbook promotion/execution, cross-bot shared memory, unbounded episode injection, or deletion-based retention shortcut.
- Do not reopen closed M011–M017 or M028 except for new evidence-backed regressions. Do not re-propose the implemented 8-result search default or `since_ms` support.

## Assumptions and limits

- Status is read from current roadmap/closure files and current source, not inferred from old claims in ready plans.
- The 50k latency numbers are deterministic test-debug evidence only; production profiling remains follow-up validation for C1.
- C4 is an optional policy decision, not a confirmed bug. Other candidates have a concrete current-code or closure-record basis.
