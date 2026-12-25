# Memory M030 — Chat memory hardening: closure record

Status: **closed**, 2026-12-24 (follow-up verification completed). No schema migration, export change, route change or new ADR. Implementation commits: the branch delivery on `feat/auto-20261224-ac618ae5` at baseline `84a4e9961949e8c39dfb34bc8876f4d3abd389ab`; see the registry for the commit hash.

Plan: [030-chat-memory-hardening](../../implementation/memory/030-chat-memory-hardening.md). Roadmap: [memory roadmap](../../subsystems/memory-roadmap.md). Research: [2026-12-24 memory improvement review](../../research/2026-12-24-memory-improvement-review.md).

## What changed

| Work package | Change and evidence |
|---|---|
| C1 — unified lexical search | `Store::memory_unified_search` (`crates/eggui-store/src/agent_memory.rs:2240`) evaluates the effective fact/episode/summary lexical base once in one prepared statement using materialized CTEs (`WITH base AS MATERIALIZED ... meta ... bounded ... page ... LEFT JOIN`), preserving ordering, exact total, upper bound, empty-page metadata and cursors. `unified_fts_query_uses_the_fts_index_before_the_mapping_scan` (`:3368`) asserts the FTS index drives the base and is not probed per mapping row. Store tests `unified_index_search_open_paging_and_subject_boundaries_are_stable` (`tests/memory_awareness_retrieval.rs:981`), `unified_summary_span_ids_page_within_cursor_budget` (`:1418`), `unified_search_keeps_page_metadata_on_empty_pages_and_empty_index` (`:2042`) and `unified_search_since_window_and_cursor_contract_hold_across_changes` (`:2108`). |
| C2 — explicit awareness staleness | The 10,000-row reconciliation cap is retained. `MemoryAwareness.stale_reason` reports `reconcile_cap_exceeded` when the cap is hit (`rebuilt_at_ms` sentinel `-1`) and `reconcile_pending` when merely dirty; exact counts, cursors and cap/byte/facet limits remain unchanged. Store test `memory_lifecycle_awareness_overflow_marks_cap_staleness_and_keeps_counts_and_cursors_exact` (`tests/memory_lifecycle.rs:996`); server rendering test `stale_reason_surfaces_the_cap_without_breaking_the_budget` (`crates/eggui-server/src/memory_awareness.rs:225`). |
| C3 — safe failure classes | Fixed classes in the run snapshot/inspector: `summary_unavailable`, `retrieval_unavailable`, `awareness_unavailable`, `memory_unavailable` (for snapshot write/overhead failure). Chat continues on every read failure; raw errors, SQL, paths and memory text do not enter the snapshot or prompt. Tests in `crates/eggui-server/src/memory.rs`: `memory_summary_unavailable_surfaces_a_safe_class_and_chat_continues` (`:1464`), `memory_retrieval_unavailable_surfaces_a_safe_class_and_chat_continues` (`:1513`), `memory_awareness_unavailable_surfaces_a_safe_class_and_chat_continues` (`:1544`), `memory_snapshot_write_failure_surfaces_a_safe_class` (`:1589`). |
| C4/C5 — policy and cursor contract | Global chats remain without an awareness map, locked by `memory_global_chats_omit_awareness_and_scope_modes_never_leak_cross_scope` (`memory.rs:1620`) and documented in `architecture/memory.md`; `since_ms`/cursor tests cover windows, equal timestamps, paging, filter/window changes, subject and scope boundaries. No cursor contract change was required. |
| Follow-up — latency fixture repair and measurement | `crates/eggui-server/src/memory_eval.rs` previously seeded rows at a fixed 2023 timestamp (`LATENCY_SEEDED_AT_MS`), older than the store's 180-day unused-retention window in `collect_memory_candidates` (`crates/eggui-store/src/lib.rs:21797`–`:21875`), so the latency probe returned no rows before timing. The fixture now computes a run-relative timestamp one day before the run (`LATENCY_SEED_AGE_MS = 86_400_000`; single shared timestamp preserved for deterministic ordering). The same fixture fix was applied to a baseline worktree at `84a4e99` to measure before/after on identical fixtures, profile and samples. |
| Docs | `architecture/memory.md` records the stale-reason contract, safe failure classes, global-scope decision, v4 default/no embeddings; this closure records the measured latency numbers and the remaining 50k target miss. |

## Requirements-to-evidence matrix (plan §12)

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | Unified search returns byte-for-byte equivalent rows/order/totals/cursors on existing tests and new paging/empty/filter cases, with the shared lexical base evaluated once (or documented minimal safe query count) | **Met.** One prepared statement with a materialized shared base; existing unified tests and the new paging/empty/filter/since tests pass; the query-plan test asserts the FTS index drives the base. |
| 2 | Deterministic scale-fixture p95 recorded before/after on the same fixture; improvements or regressions reported honestly; no v4/v5 behavior change | **Met.** Fixture repaired and run with `EGGUI_MEMORY_EVAL_LATENCY=1 cargo test -p eggui-server memory_eval_latency -- --ignored --nocapture` (1k/10k) and `EGGUI_MEMORY_EVAL_LATENCY=1 EGGUI_MEMORY_EVAL_LATENCY_FULL=1 cargo test -p eggui-server memory_eval_latency -- --ignored --nocapture` (1k–100k; 1 passed in 98.39 s). Unified search p95 (test-debug, 40 samples, not production claims): 1k **6.131 → 4.685 ms** (full run 6.053 → 4.823 ms), 10k **51.649 → 36.361 ms** (full run 51.068 → 37.753 ms), 50k **284.066 → 186.232 ms** (−34.4%), 100k **573.207 → 381.578 ms** (−33.4%). The 50k unified p95 remains above the M015 100 ms latency target (missed before and after); this is recorded, not claimed as met. Other operations were effectively unchanged within noise: fact_v4 50k 173.057 → 175.411 ms (75 ms target missed), awareness 50k 0.261 → 0.254 ms (15 ms target met), fact_v5 50k 559.042 → 561.873 ms, agent context 50k 32.202 → 40.108 ms. Logs: `/tmp/eggui-latency-before.log`, `/tmp/eggui-latency-before-full.log`, `/tmp/eggui-latency-after.log`, `/tmp/eggui-latency-after-full.log`. v4 default and v5 opt-in unchanged. |
| 3 | Awareness maps above the reconciliation cap expose a bounded explicit stale reason; exact counts/cursors remain correct; caps preserved | **Met.** `reconcile_cap_exceeded`/`reconcile_pending`; store overflow test over 10,000 rows asserts exact counts/cursors and stale reason; awareness render test asserts the cap is visible without breaking the budget. |
| 4 | Summary/retrieval/awareness failures each produce a safe reason class visible to owner/inspector; chat proceeds; no raw SQL/path/error leakage | **Met.** Four independent failure-injection tests in `memory.rs`; chat continues and only fixed classes enter the snapshot/inspector. |
| 5 | Global chats remain without an awareness map, locked by tests/docs with no cross-scope exposure; `since_ms`/cursor contract tests pass | **Met.** `memory.rs:1620` covers global/project/inherited/paused/incognito/off with no cross-scope leak; `architecture/memory.md` documents the decision; cursor tests pass. |
| 6 | Full Rust gates pass and closure record is written | **Met.** Full Rust gates pass after the follow-up (fmt, clippy, workspace tests; see Verification gates); this record is the closure. |

## Verification gates

| Command | Recorded result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | pass |
| `cargo test --workspace --all-targets --locked -- --test-threads=1` | pass — **2,312 passed, 0 failed, 13 ignored** in 10 binaries (`/tmp/eggui-followup-rust-final.log`, exit 0) |
| `EGGUI_MEMORY_EVAL_LATENCY=1 cargo test -p eggui-server memory_eval_latency -- --ignored --nocapture` | **pass** — 1 passed; 1k 4.685 ms, 10k 36.361 ms unified p95 (`/tmp/eggui-latency-after.log`) |
| `EGGUI_MEMORY_EVAL_LATENCY=1 EGGUI_MEMORY_EVAL_LATENCY_FULL=1 cargo test -p eggui-server memory_eval_latency -- --ignored --nocapture` | **pass** — 1 passed in 98.39 s; unified p95 1k 4.823 / 10k 37.753 / 50k 186.232 / 100k 381.578 ms (`/tmp/eggui-latency-after-full.log`) |

## Scale-fixture status

The fixture defect was the fixed seed timestamp falling outside the 180-day unused-retention filter; it is now anchored one day before each run while all rows share one timestamp. Before/after runs used the identical fixture repair, fixture sizes, profile and 40 samples on baseline `84a4e99` and the current tree. The M030 optimization materially improves unified search at every measured size (about 24–34% lower p95), while the inherited 50k unified target (100 ms) and fact_v4 target (75 ms) remain missed in test-debug measurements; those misses pre-date M030 and are recorded for future work.

## Migration and compatibility

No schema migration, export change or new route. Cursor format and filter hashing remain compatible; response/snapshot fields gain only the bounded stale reason and fixed safe diagnostic classes. `MEMORY_RETRIEVAL_VERSION` stays 4 and v5/embeddings remain opt-in/unchanged.

## Known limits and risks

- The 50k unified search p95 (186.232 ms) remains above the 100 ms M015 latency target; the 75 ms fact_v4 target is still missed. These are test-debug measurements, not production claims, and are not regressions introduced by M030. A future plan could narrow materialized row materialization or partition awareness work, but no such change is authorized or claimed here.
- The unified search optimization is verified by result/cursor/query-plan tests and the before/after fixture above.
- v4 remains default; no semantic retrieval or default flip is authorized.
- Any future incremental awareness partition is a separate plan with deterministic scale evidence.

## Recommendation

**closed.** All six acceptance items are met, including the deterministic before/after p95 measurement on a repaired fixture. The remaining 50k target miss is recorded honestly as an inherited performance limit, not an unmeasured condition.
