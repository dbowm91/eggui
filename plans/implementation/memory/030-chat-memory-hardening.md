# Memory M030 — Chat memory hardening: unified lexical search, bounded awareness freshness, and safe failure classes

Status: **closed** (2026-12-24; [closure record](../../closure/memory/030-status.md)). Functional work and full Rust gates pass; the follow-up repaired the opt-in latency fixture seed timestamp and recorded deterministic before/after p95 (unified search 50k 284.066 → 186.232 ms, 100k 573.207 → 381.578 ms; the 50k 100 ms target remains missed and is recorded honestly). No schema migration; changes committed in this branch delivery.
Repository baseline: `84a4e9961949e8c39dfb34bc8876f4d3abd389ab`.
Source research: [Memory improvement review](../../research/2026-12-24-memory-improvement-review.md); source closures [Memory M015](../../closure/memory/015-status.md) and [Memory M017](../../closure/memory/017-status.md); roadmap [memory roadmap](../../subsystems/memory-roadmap.md).
Process: [planning process](../../003-planning-process.md). No new ADR, no schema migration; retention v4 stays default and v5 off.

## 1. Objective

Harden chat memory without changing retrieval semantics: reduce repeated unified lexical query work, make awareness-map staleness explicit above the 10,000-row reconciliation cap, expose safe diagnostic reason classes when memory/summary reads are unavailable, lock the global-scope awareness decision, and add temporal-filter/cursor contract tests.

Primary class: performance/diagnostics — query execution, staleness legibility, and error classification.

## 2. Readiness and dependencies

- **Hard:** none.
- **Interface:** `crates/eggui-store/src/agent_memory.rs` unified search and awareness functions; `crates/eggui-server/src/memory.rs` chat memory snapshot/retrieval; memory tool contract. No embedding/v5/v4 gate changes.
- **Operational:** deterministic 1k/10k/50k scale fixtures; Rust toolchain; no owner dataset required.

## 3. Inspected current-state evidence

- `unified_base_sql` and `memory_unified_search` (`crates/eggui-store/src/agent_memory.rs:2190-2310`) run the shared base/FTS query for MAX, COUNT(*), and the page query, re-executing the union/FTS three times. Closure M015 records test-debug p95 misses at 50k (fact v4 183.452 ms vs 75 ms target; unified search 302.100 ms vs 100 ms target; awareness snapshot 3.815 ms vs 15 ms target — fixture measurements, not production claims).
- Awareness reconciliation is capped at 10,000 rows; overflow marks the map dirty and returns false (`agent_memory.rs:1829-2110`). Closure M015/M017 record stale maps at 50k/100k while exact counts remain available.
- `crates/eggui-server/src/memory.rs:450-590`: summary reads use `.ok().flatten()`; retrieval errors collapse to `status_snapshot("unavailable", ...)`; awareness snapshot errors become absence. No safe reason class is preserved for the owner/inspector.
- `memory.rs:517-519` gates awareness on `folder.is_some()` plus search/open enabled, so global chats get no awareness map; this is a policy decision, not a confirmed privacy defect.
- `since_ms` and filter-bound cursors already exist (`main.rs:13822-13824`; `agent_memory.rs:2104-2105,2214-2219,2268-2275`); no current semantic defect found, only missing focused contract tests.
- M029's plain-chat 5-result assertion is stale: current `memory_search` defaults to 8 and the handler uses that default (`main.rs:13817-13824,21873-21884`). No 5-result change is authorized here.

## 4. Invariants and non-goals

- Preserve scope/subject/time filtering, ordering, pagination, cursor encoding/validation, exact counts, and returned fields of unified search; `MEMORY_RETRIEVAL_VERSION = 4` remains default and v5 remains off.
- Do not raise the 10,000-row reconciliation cap as the freshness solution. Preserve byte/facet caps and bounded memory/work.
- Do not persist raw SQL, paths, provider details, or error strings in snapshots/prompts; only fixed safe reason classes may surface.
- Keep global-scope awareness behavior unchanged (no map for global chats) and document/test the policy; no cross-scope expansion.
- Do not implement embeddings/M014, automatic playbook promotion, cross-bot sharing, or old 5-result restoration. No schema migration or new ADR.

## 5. Expected changes

- **C1 unified search:** restructure the query so the shared lexical base/FTS is evaluated once where SQLite supports it (e.g., a materialized CTE plus window totals/max, or one prepared statement returning page rows and totals), preserving exact results/cursors and empty-page behavior. If a single statement cannot preserve empty-page metadata, compute totals and page from one consistent base in the smallest safe number of statements and document why. Add/adjust deterministic store tests (including a count/query plan check if practical) and run the existing deterministic scale fixture to record before/after p95 on the same fixture. Do not optimize unrelated fact-v4 query paths without evidence.
- **C2 awareness freshness contract:** retain the 10,000-row cap, but represent overflow staleness explicitly in `MemoryAwareness`/snapshot (e.g., a bounded stale reason such as `reconcile_cap_exceeded`, while exact counts/cursors remain). Surface it in the chat memory snapshot/inspector without leaking internal details. Add deterministic >10,000-row tests proving the stale reason is visible and scope isolation/counts remain exact.
- **C3 safe diagnostics:** add fixed reason classes for unavailable summary, retrieval, and awareness reads (e.g., `summary_unavailable`, `retrieval_unavailable`, `awareness_unavailable`, with a safe failure class only), visible in the existing run snapshot/inspector. Chat must continue on each failure; no raw error/path/SQL text enters prompts or stored snapshot. Add failure-injection tests independently for each read path.
- **C4/C5 policy and contract tests:** keep global chats without an awareness map; add a focused test proving global/project/inherited/paused/incognito/off behavior has no cross-scope leak and document the decision. Add `since_ms` cursor tests: paging within a window, equal timestamps, changed temporal filter, subject/scope changes refusing or scoping the cursor per existing contract; fix only a failing contract case.
- **Docs:** `architecture/memory.md` — note the explicit stale reason contract, safe failure classes, global-scope decision, and that v4 remains default.

## 6. Ordered work packages

1. **WP1 — C1 unified lexical query.** Inspect query plans/current SQL, implement the shared-base/single-query optimization, preserve cursors/totals, add regression tests, run scale fixture and record p95. Keep v4/v5 untouched.
2. **WP2 — C2 explicit awareness staleness.** Add bounded stale reason to awareness/snapshot/inspector and tests over the cap with exact counts/cursors; preserve caps.
3. **WP3 — C3 safe failure classes.** Preserve fixed reason classes for summary/retrieval/awareness failures, wire to snapshot/inspector, add independent failure-injection tests and no-leak assertions.
4. **WP4 — C4/C5 policy and cursor contract.** Add global-scope awareness test/documentation and temporal/cursor contract tests; fix only proven contract failures.
5. **WP5 — Verification and closure.** Run store/server memory tests and full Rust gates; write `plans/closure/memory/030-status.md`; update registry, roadmap, bugs/research references as needed.

## 7. Crash, cancel, error, and concurrency semantics

- Unified search reads one consistent base per call; concurrent writes follow existing SQLite snapshot semantics. Empty result pages still return valid totals/cursors; filter-bound cursors remain integrity-checked.
- Awareness overflow remains fail-safe: stale marker is explicit, counts/cursors remain exact, and no unbounded reconciliation occurs. Snapshot errors remain non-fatal to chat and are classified, never thrown to the model.
- Failure classes are fixed strings; unexpected store errors map to a safe generic class without leaking details. No background work or new locks.

## 8. Migration and compatibility

No schema migration, no export change, no new route. Cursor format and filter hash remain compatible; existing clients see the same search/response fields plus optional safe diagnostic/stale fields in the snapshot/inspector. v4 default and v5 off remain unchanged.

## 9. Focused and broad tests

- Store: unified search results/cursors/paging/empty page/filter changes; awareness over-cap stale reason + exact counts; `since_ms` equal timestamps/subject/scope/filter tests; existing memory suites.
- Server: summary/retrieval/awareness failure injection with safe reason classes and no raw-detail leakage; global/project/inherited/paused/incognito/off awareness tests; chat continues on failure.
- Broad: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --locked -- -D warnings`, `cargo test --workspace --all-targets --locked -- --test-threads=1` (and focused store/server runs).

## 10. Verification commands

```bash
cargo test -p eggui-store agent_memory -- --test-threads=1
cargo test -p eggui-server memory -- --test-threads=1
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
```
Include the exact deterministic scale fixture command/results that produced baseline p95 numbers in the closure record (before/after on the same fixture).

## 11. Docs

- `architecture/memory.md`: stale reason, safe failure classes, global-scope awareness decision, v4 default/no embeddings.
- `plans/closure/memory/030-status.md`: requirement-to-evidence matrix, exact commands/results, scale-fixture p95 before/after, known limits.
- `plans/subsystems/memory-roadmap.md` and `plans/registry.md`: status updates.
- Do not rewrite M029's historical plan except to annotate the stale count claim via the M032 reconciliation.

## 12. Acceptance

1. Unified search returns byte-for-byte equivalent rows/order/totals/cursors on existing tests and new paging/empty/filter cases, with the shared lexical base evaluated once per call (or a documented minimal safe query count with preserved consistency).
2. Deterministic scale-fixture p95 is recorded before/after on the same fixture; improvements or regressions are reported honestly (test-debug numbers are not production claims). No v4/v5 behavior change.
3. Awareness maps above the reconciliation cap expose a bounded explicit stale reason; exact counts and cursors remain correct; cap/byte/facet limits are preserved.
4. Summary/retrieval/awareness failures each produce a safe reason class visible to the owner/inspector; chat proceeds; no raw SQL/path/error details leak into snapshot or prompt.
5. Global chats remain without an awareness map, locked by tests/docs with no cross-scope exposure; `since_ms`/cursor contract tests pass.
6. Full Rust gates pass and closure record is written.

## 13. Stop conditions

- Stop if the unified-query rewrite changes any result, ordering, count, cursor, or filter semantics.
- Stop if awareness freshness would require raising the cap, unbounded work, a schema change, or leaking scope details; narrow the contract instead.
- Stop if failure diagnostics would require persisting raw errors or changing prompts/tool contracts in a breaking way.
- Stop if C4 policy ambiguity arises that would expand global memory exposure; keep current behavior and document it.

## 14. Closure evidence and handoff

Write `plans/closure/memory/030-status.md` with commits, requirements-to-evidence matrix, exact commands/results, scale-fixture measurements (before/after and caveat), and known limits. Update registry/roadmap. Handoff: v5/embeddings remain blocked/gated; any future incremental awareness partition is a new plan with deterministic scale evidence.
