# Agents 003 — closure record

> **Reconciliation note (2026-12-20).** This record was written on the parallel audit line at schema 53. In the reconciliation merge its migrations were renumbered after Space migration 0071 (`0047`→`0072`, `0048`→`0073`, `0049`→`0074`, `0050`→`0075`, `0051`→`0076`, `0052`→`0077`, `0053`→`0078`); the merged schema is 78. Historical schema and migration numbers below refer to the original audit-line tree.

Status: **WP1–WP4 closed; WP5 remains ADR-gated** (evidence recorded 2026-12-17; corrective evidence recorded 2026-12-18 by [Agents 005](005-status.md)).

Plan: [Agents 003](../../implementation/agents/003-autonomous-memory-write-path-and-learning-loop.md). Architecture: [Agents](../../../architecture/agents.md).

Repository baseline: commit `8fd8325` (`docs(plans): integrate local client contract`), branch `feat/auto-20261217-5706c8ba`. Schema version: `SCHEMA_VERSION = 53`. Migrations present: `0047_memory_awareness.sql`, `0048_memory_retrieval_v5.sql`, `0049_memory_unified_index.sql`, `0050_memory_lifecycle.sql`, `0051_run_tool_evidence.sql`, `0052_wake_continuity.sql`, `0053_memory_awareness_upper_index.sql`. `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off (`0`).

Migration delivered: `0051_run_tool_evidence.sql`.

## Requirement → evidence

| Requirement | Executed evidence | Limit / result |
|---|---|---|
| Root `memory_remember` resolves its own bot folder; evidence input is exactly one of `item_id` or `evidence_id`; write budget is 4 calls/run. | Migration `0051_run_tool_evidence.sql`; implementation in `crates/eggui-server/src/agents.rs` and `crates/eggui-store/src/agent_grants.rs`; supplied schema/policy evidence. | `memory_remember` handler has no direct server unit coverage; do not treat the broad server count as specific handler coverage. |
| Root task-result evidence is the only auto-promote tier; tool evidence and non-root writes are quarantined; closing prompt directs evidence-grounded writes to `memory_remember`. | Prompt/tool path in `crates/eggui-server/src/bots/brief.rs` and `src/agents.rs`; root task vs tool/non-root policy retained. | No separate named handler test was supplied; WP5 auto-apply is not implemented and requires a new ADR. |
| Bulk apply/reject is transactional and UI exposes stale rollback, expiry and keyboard-accessible batches. | Store batch covered; server routes browser-covered. Browser suite passed: **proposal batches apply, roll back a stale item, reject and show expiry state with keyboard access**. | Stale batch rollback preserved the companion proposal; no proposal auto-applies. |

## Implementation files

- `crates/eggui-store/migrations/0051_run_tool_evidence.sql`, `src/agent_grants.rs`, and `src/proposal_batch.rs`.
- `crates/eggui-server/src/agents.rs`, `src/main.rs`, and `src/bots/brief.rs`.
- `web/src/lib/components/bots/BotMemoryProposals.svelte`; e2e `web/e2e/agents-003-memory-proposals.spec.ts`.

## Executed validation

| Command / gate | Observed result |
|---|---|
| `cargo fmt -p eggui-store -- --check` | Passed. |
| `cargo clippy -p eggui-store --all-targets --locked -- -D warnings` | Passed. |
| `cargo test -p eggui-store --locked` | Passed on the final schema-53 tree: 266 unit tests, 11 `memory_awareness_retrieval` integration tests, 9 `memory_lifecycle` integration tests. |
| `cargo test --workspace --all-targets -- --test-threads=1` | Passed on the final schema-53 tree: 1,256 passed, 0 failed, 7 ignored across 7 test binaries (22 core, 0 empty, 31 integrations, 917 server / 7 ignored, 266 store unit, 11 awareness retrieval, 9 lifecycle). Supersedes the earlier pre-M015 server-only run that recorded one failure. |
| Server schema route inventory | Passed; supplied result reports `221/178` bulk proposal routes (paired-count interpretation not specified). |
| `npm exec --yes --package=node@22 -- npm --prefix web run check` | Passed on the final tree: 0 errors, 0 warnings. |
| `npm exec --yes --package=node@22 -- npm --prefix web run test` / `... run build` | Final unit suite passed: 102 files, 1,054 tests; build passed (`✓ built in 5.87s`, existing >500 kB chunk warning). |
| Browser | `web/e2e/agents-003-memory-proposals.spec.ts` plus `web/e2e/agents-004-durable-questions.spec.ts` passed 4 tests in 28.6s; exact Playwright invocation not supplied. A003 test title: **proposal batches apply, roll back a stale item, reject and show expiry state with keyboard access**. |

Artifacts in `plans/closure/agents/003/screenshots/`: `003-proposals-pending.png`, `003-proposals-applied-batch.png`, `003-proposals-stale-rollback.png`, `003-proposals-rejected-batch.png`, `003-proposals-expired.png`, `003-proposals-aria.yml`. Supplied visual review: pending/eligible counts and expired row; valid apply toast with count reduced; stale target error with companion still pending; reject completion; expired/stale reason visible.

## Agents 005 corrective evidence

The 2026-12-18 corrective pass fixed the audit defects in this record:

- **Successful-tool evidence only.** Tool dispatch now records an explicit success/refusal/failure/cancelled outcome per call, and evidence is attached only for `Success`. Disabled or unavailable tool blocks, JSON error payloads, provider errors, refused capability calls and cancelled calls add no evidence row or id. Duplicate call ids reuse an id only when the redacted excerpt is byte-identical; a different excerpt does not reuse it. Tests: `tool_result_evidence_is_success_only_and_duplicate_excerpt_bound`, `tool_result_evidence_obeys_row_and_byte_caps`, `memory_remember_refuses_a_quote_from_an_error_payload` and `stopping_a_coding_turn_cancels_it_and_keeps_the_workspace_usable`; the 32-row / 48 KiB per-run caps and 4 KiB excerpt remain.
- **Protected bulk proposals now agree with the panel.** The bulk request accepts optional `confirm_protected`; the route passes it through instead of hard-coding `false`; and `BotMemoryProposals.svelte` computes the protected count, asks for a count-bearing explicit confirmation and sends `confirm_protected: true` only after confirmation. The store still applies or rejects the whole batch in one immediate transaction. Tests: `bulk_apply_route_requires_and_passes_protected_confirmation`, `proposal_batches_validate_before_apply_and_reject`, the component test **requires a protected-count owner confirmation before sending a mixed bulk apply**, and the browser test **protected proposals require a count-bearing confirmation before a mixed batch applies**.
- **Compaction span markers now follow the job.** A job completion updates its span to `done`, a failure updates it to `failed`, and a bounded sweep retries only failed/unextractable spans, respecting the three-attempt cap. Tests: `compaction_span_tracks_done_and_failed_jobs`, `extraction_jobs_and_compaction_nodes_cover_exact_spans` and `failed_span_sweep_retries_within_cap_and_skips_unextractable_without_model`.

The original WP1–WP4 evidence above remains the historical delivery record; the corrective focused tests and the final broad gates are recorded in [Agents 005](005-status.md) (workspace **1,256 passed, 0 failed, 7 ignored**; web **102 files, 1,054 tests**; Playwright **10 passed**). WP5 auto-apply remains deferred pending a new ADR. M015 months-scale evaluation is closed at [015-status](../memory/015-status.md); M004 remains unauthorized and v5 is not a default flip.
