# Agents 004 — closure record

> **Reconciliation note (2026-12-20).** This record was written on the parallel audit line at schema 53. In the reconciliation merge its migrations were renumbered after Space migration 0071 (`0047`→`0072`, `0048`→`0073`, `0049`→`0074`, `0050`→`0075`, `0051`→`0076`, `0052`→`0077`, `0053`→`0078`); the merged schema is 78. Historical schema and migration numbers below refer to the original audit-line tree.

Status: **closed** (retry, question and continuity evidence recorded 2026-12-17; corrective evidence recorded 2026-12-18 by [Agents 005](005-status.md)).

Plan: [Agents 004](../../implementation/agents/004-long-horizon-continuity-and-wake-resilience.md). Architecture: [Agents](../../../architecture/agents.md).

Repository baseline: commit `8fd8325` (`docs(plans): integrate local client contract`), branch `feat/auto-20261217-5706c8ba`. Schema version: `SCHEMA_VERSION = 53`. Migrations present: `0047_memory_awareness.sql`, `0048_memory_retrieval_v5.sql`, `0049_memory_unified_index.sql`, `0050_memory_lifecycle.sql`, `0051_run_tool_evidence.sql`, `0052_wake_continuity.sql`, `0053_memory_awareness_upper_index.sql`. `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off (`0`).

Migration delivered: `0052_wake_continuity.sql`.

## Requirement → evidence

| Requirement | Executed evidence | Limit / result |
|---|---|---|
| Transient wake failures retry without retrying excluded failure classes; scheduling remains fair and bounded. | Migration `0052_wake_continuity.sql`; retry server path has an updated `crates/eggui-server/src/bots/wakes.rs` test. | Exact test name/result and retry-selector invocation were not supplied; broad server run caveat below. |
| Durable bot question answers are one-shot, expire, clear the sidebar marker and queue a notification wake. | Store/question route coverage supplied; browser test **a durable bot question is answered in the card, queues a notification wake and clears the sidebar marker** passed as part of the combined 4-test run. | Ordinary-chat questions remain in-memory; no child-question bridge. |
| Double-answer and expiry errors remain accessible. | Browser tests **a second tab sees the accessible double-answer error after the first answers** and **an expired durable question keeps the card open with an accessible expired error**. | Error card intentionally remains visible for correction/retry messaging. |
| Compaction preserves durable per-span summary nodes and fails open if extraction cannot cover a span. | Migration 0052 and `crates/eggui-server/src/bots/compaction.rs` implementation; broad store/server validation supplied. | No per-span cold marking. |

## Implementation files

- `crates/eggui-store/migrations/0052_wake_continuity.sql`, `src/continuity.rs`, and `src/lib.rs`.
- `crates/eggui-server/src/bots/wakes.rs`, `src/bots/compaction.rs`, and `src/main.rs`.
- Existing `web/src/lib/components/chat/QuestionCard.svelte`; e2e `web/e2e/agents-004-durable-questions.spec.ts`.

## Executed validation

| Command / gate | Observed result |
|---|---|
| `cargo fmt -p eggui-store -- --check` | Passed. |
| `cargo clippy -p eggui-store --all-targets --locked -- -D warnings` | Passed. |
| `cargo test -p eggui-store --locked` | Passed on the final schema-53 tree: 266 unit tests, 11 `memory_awareness_retrieval` integration tests, 9 `memory_lifecycle` integration tests. |
| `cargo test --workspace --all-targets -- --test-threads=1` | Passed on the final schema-53 tree: 1,256 passed, 0 failed, 7 ignored across 7 test binaries (22 core, 0 empty, 31 integrations, 917 server / 7 ignored, 266 store unit, 11 awareness retrieval, 9 lifecycle). Supersedes the earlier pre-M015 server-only run that recorded one failure. |
| `npm exec --yes --package=node@22 -- npm --prefix web run check` | Passed on the final tree: 0 errors, 0 warnings. |
| `npm exec --yes --package=node@22 -- npm --prefix web run test` / `... run build` | Final unit suite passed: 102 files, 1,054 tests; build passed (`✓ built in 5.87s`, existing >500 kB chunk warning). |
| Browser | Combined A003/A004 e2e files passed 4 tests in 28.6s; exact Playwright invocation not supplied. A004 contributes the three named question tests above. |

Artifacts in `plans/closure/agents/004/screenshots/`: `004-question-card-pending.png`, `004-question-answered-sidebar-cleared.png`, `004-question-double-answer-error.png`, `004-question-expired-error.png`, `004-question-notification-wake.png`, `004-question-card-aria.yml`, `004-question-sidebar-aria.yml`. Supplied visual review: pending prompt/options/freeform controls and sidebar marker; answer clears both; double-answer and expiry have accessible errors; notification wake row is visible.

## Agents 005 corrective evidence

The 2026-12-18 corrective pass fixed the audit defects in this record:

- **Real wake failures classify and retry correctly.** Provider timeout, rate-limit, unreachable and upstream HTTP 5xx failures map to shared transient codes; auth, policy, malformed, unsupported, response-too-large and missing-connection failures are terminal. The runner passes structured failure metadata and owner-local day bounds into settlement, and `finish_bot_wake` enforces the owner's daily wake cap before inserting a retry. Tests: provider taxonomy `status_taxonomy_is_distinct_and_unknown_payloads_are_not_text`; store tests `wake_retry_helpers_classify_and_bound_reasons`, `transient_wake_failure_schedules_a_linked_bounded_retry` and `retry_respects_daily_cap_and_bot_eligibility`; server test `a_restart_keeps_a_heartbeat_extended_wake_and_enqueues_one_retry`. The four-attempt bound, 60 s / 5 min / 30 min / 2 h backoff, one-open-wake guard, fairness and concurrency remain unchanged.
- **Compaction span markers follow the extraction job.** Job done/failed transitions update the linked span in the same transaction; a failed or unextractable span is eligible for the bounded sweep, which respects the three-attempt cap and never deletes a span. Tests: `compaction_span_tracks_done_and_failed_jobs`, `extraction_jobs_and_compaction_nodes_cover_exact_spans` and `failed_span_sweep_retries_within_cap_and_skips_unextractable_without_model`.
- **No-wake answers are visible to the owner.** `answerQuestion` returns `QuestionAnswerResult`; `QuestionCard.svelte` shows an accessible non-error notice only when `wake_scheduled === false`, and keeps the answer stored. The old test that ignored optional `wake_scheduled` was replaced by the true/false/undefined cases (`announces a saved answer only when wake_scheduled is $label`), and the browser test **a paused bot saves the answer, announces that no wake was scheduled, and clears the card accessibly** passed.

The original retry, question and continuity evidence above remains the historical delivery record; the corrective focused tests and final broad gates are recorded in [Agents 005](005-status.md) (workspace **1,256 passed, 0 failed, 7 ignored**; web **102 files, 1,054 tests**; Playwright **10 passed**). M015 months-scale replay/evaluation is closed at [015-status](../memory/015-status.md) and measured the durable per-span replay. Known limits: no per-span cold marking, no child question bridge, and ordinary-chat questions retain the existing in-memory path. The validation rows above record the final schema-53 tree; earlier delivery evidence remains the historical 2026-12-17 record and the final-tree broad gates are recorded here and in [Agents 005](005-status.md).
