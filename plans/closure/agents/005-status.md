# Agents 005 — closure record

> **Reconciliation note (2026-12-20).** This record was written on the parallel audit line at schema 53. In the reconciliation merge its migrations were renumbered after Space migration 0071 (`0047`→`0072`, `0048`→`0073`, `0049`→`0074`, `0050`→`0075`, `0051`→`0076`, `0052`→`0077`, `0053`→`0078`); the merged schema is 78. Historical schema and migration numbers below refer to the original audit-line tree.

Status: **closed** (corrective evidence recorded 2026-12-18).

Plan: [Agents 005](../../implementation/agents/005-agents-003-004-audit-corrective.md). Architecture: [Agents](../../../architecture/agents.md). Corrected predecessors: [Agents 003](003-status.md), [Agents 004](004-status.md).

Repository baseline: commit `8fd8325`, branch `feat/auto-20261217-5706c8ba`. Schema version: `SCHEMA_VERSION = 53`. Migrations present: `0047_memory_awareness.sql`, `0048_memory_retrieval_v5.sql`, `0049_memory_unified_index.sql`, `0050_memory_lifecycle.sql`, `0051_run_tool_evidence.sql`, `0052_wake_continuity.sql`, `0053_memory_awareness_upper_index.sql`. `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off (`0`).

Migration delivered: **none**. The corrective pass uses the existing 0051 evidence table and the 0052 wake/question/span columns.

## Requirement → evidence

| Requirement | Executed evidence | Limit / result |
|---|---|---|
| Real provider/transport/timeout/rate-limit/5xx failures are transient; permanent auth, policy, malformed, missing-secret and missing-connection failures are terminal; retries stay within four attempts and the owner-local daily wake cap. | Shared `eggui_core::provider_failure` codes; provider status taxonomy test `status_taxonomy_is_distinct_and_unknown_payloads_are_not_text`; store tests `wake_retry_helpers_classify_and_bound_reasons`, `transient_wake_failure_schedules_a_linked_bounded_retry` and `retry_respects_daily_cap_and_bot_eligibility`; server passes owner-local day bounds and structured retry classification into `finish_bot_wake`. | Backoff (60 s / 5 min / 30 min / 2 h), four-attempt bound, one-open-wake guard, fairness and concurrency are unchanged. A cap-exhausted bot keeps the failed wake and schedules no retry. |
| Tool-result evidence is attached only to successful tool results; failures, refusals, disabled calls, cancellations and duplicate calls do not store evidence. | Explicit `ToolCallOutcome { Success, Refusal, Failure, Cancelled }` map in `ToolRunState`; `attach_run_tool_evidence` accepts only `Success`; tests `tool_result_evidence_is_success_only_and_duplicate_excerpt_bound`, `tool_result_evidence_obeys_row_and_byte_caps`, `memory_remember_refuses_a_quote_from_an_error_payload` and `stopping_a_coding_turn_cancels_it_and_keeps_the_workspace_usable`. | Evidence remains bounded to 32 rows / 48 KiB per run and a 4 KiB redacted excerpt. Duplicate evidence is reused only when the redacted excerpt is byte-identical; differing text never reuses the old id. |
| Bulk apply and the proposals panel agree on protected proposals: a protected batch requires an explicit count-bearing owner confirmation, applies atomically, and never dead-ends at 409 by construction; reject stays content-free and atomic. | `confirm_protected` on the bulk request/route; panel confirmation names the protected count and sends `confirm_protected: true` only after confirmation; tests `bulk_apply_route_requires_and_passes_protected_confirmation`, `proposal_batches_validate_before_apply_and_reject`, `requires a protected-count owner confirmation before sending a mixed bulk apply` and browser test **protected proposals require a count-bearing confirmation before a mixed batch applies**. | Unconfirmed protected batches return per-item `needs_confirmation` without partial apply; foreign, stale, expired or conflicting items still roll back the whole batch. Single-item protected confirmation is unchanged. |
| Compaction extraction-span markers are truthful as jobs complete or fail and remain bounded and retryable. | Span state updates in the same job-completion/failure transaction; store tests `compaction_span_tracks_done_and_failed_jobs`, `extraction_jobs_and_compaction_nodes_cover_exact_spans` and `failed_span_sweep_retries_within_cap_and_skips_unextractable_without_model`; server span extraction callers are synchronized on job completion/failure. | `queued` while pending/running, `done` only after successful extraction, `failed` after failure, `unextractable` only when no job can be enqueued. The sweep never deletes spans and respects the three-attempt cap. |
| An answered durable question with no scheduled wake shows the owner an accessible non-error notice while keeping the answer stored. | `answerQuestion` returns `QuestionAnswerResult`; `QuestionCard.svelte` renders an accessible notice only when `wake_scheduled === false`; web test `announces a saved answer only when wake_scheduled is $label` (true/false/undefined); browser test **a paused bot saves the answer, announces that no wake was scheduled, and clears the card accessibly**. | True or absent `wake_scheduled` (ordinary chat / old server) shows no notice. Ordinary-chat questions stay in memory; no child-question bridge is added. |
| No Agents 005 migration, route default, export change or Agents 003 WP5 auto-apply. | `SCHEMA_VERSION = 53` (Memory M016 added covering-index migration 0053); `MEMORY_RETRIEVAL_VERSION = 4`; v5 default-off; no new ADR; existing owner-only routes extended only additively with optional `confirm_protected`. | WP5 auto-apply, bulk promote, auto-answering and protected-target auto-apply remain unimplemented and ADR-gated. |

## Implementation files

- `crates/eggui-core/src/lib.rs` (`provider_failure`), `crates/eggui-integrations/src/openai.rs`.
- `crates/eggui-store/src/continuity.rs`, `src/lib.rs`, `src/proposal_batch.rs`, `src/agent_grants.rs`, `src/agents.rs`.
- `crates/eggui-server/src/main.rs`, `src/agents.rs`, `src/bots/mod.rs`, `src/bots/wakes.rs`, `src/bots/compaction.rs`, `src/bots/checks.rs`.
- `web/src/lib/api.ts`, `web/src/lib/app-state.svelte.ts`, `web/src/lib/components/bots/BotMemoryProposals.svelte`, `web/src/lib/components/chat/QuestionCard.svelte` and their unit tests.

## Executed validation

| Command / focused test | Observed result |
|---|---|
| `cargo test -p eggui-store --locked --lib continuity::tests -- --test-threads=1` | Passed: 10 tests. |
| `cargo test -p eggui-server --locked tool_result_evidence` | Passed: 2 tests. |
| `cargo test -p eggui-server --locked memory_remember_refuses_a_quote_from_an_error_payload` | Passed: 1 test. |
| `cargo test -p eggui-server --locked stopping_a_coding_turn_cancels_it_and_keeps_the_workspace_usable` | Passed: 1 test. |
| `cargo test -p eggui-server --locked the_memory_proposal_routes_apply_and_reject_with_confirmation` | Passed: 1 test. |
| `cargo fmt --all -- --check` | Passed. |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | Passed. |
| `cargo test --workspace --all-targets -- --test-threads=1` | Passed: **1,256 passed, 0 failed, 7 ignored**. |
| `npm exec --yes --package=node@22 -- npm --prefix web run check` | Passed: 0 errors, 0 warnings. |
| `npm exec --yes --package=node@22 -- npm --prefix web run test` | Passed: 102 files, **1,054 tests**. |
| `npm exec --yes --package=node@22 -- npm --prefix web run build` | Passed (existing Vite >500 kB chunk warning only). |
| `./node_modules/.bin/playwright test e2e/memory-lifecycle.spec.ts e2e/memory.spec.ts e2e/agents-003-memory-proposals.spec.ts e2e/agents-004-durable-questions.spec.ts` (from `web/`) | Passed: **10 tests**. Includes protected mixed-batch confirmation and the paused-bot no-wake notice. |

## Known limits

- Agents 003 WP5 auto-apply remains deferred until a new ADR defines eligibility, caps, audit, reversal and a kill switch; no code or setting for it was added.
- The focused tests prove the corrected boundaries; they are not a live provider retry campaign. Provider transport was exercised through the existing mock-provider tests and the store's classification/retry tests.
- No commits were made in this work. The full workspace/web/browser checks above ran on the uncommitted working tree.
