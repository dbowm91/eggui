# Integration M010 Closure — Bounded web-search subagent and evidence bundles

Status: **closed with known limits** (2026-11-08)

Plan: [Integration M010](../../implementation/integration/010-web-search-subagent-and-evidence-bundles.md)

ADR: [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)

Roadmap: [integration roadmap](../../subsystems/integration-roadmap.md)

Implementation state: uncommitted `main` working tree at closure; no commit or push was performed for this documentation pass.

Baseline: Integration M009 closed; schema version 11 with migration 0011.

## Scope

M010 added the bounded `research` worker to regular chat and a durable, portable evidence bundle. Delivered:

- `ResearchBundle`, `BundleClaim`, `BundleSource`, `BundleCoverage`, `ProviderFailure`, and `BundleUsage` types with validation caps.
- Migration 0011 `research_bundles` (`id`, `run_id`, `conversation_id`, `question`, `aspect`, `tier`, `bundle_json`, `created_at_ms`) with conversation/run indexes and cascade on conversation delete.
- One sequential worker per `research` call: planner, deterministic resolver/search/filter, `batch_fetch`, optional `repo_map`/`repo_fetch`, assessor, zero to two gap rounds, and synthesizer.
- Worker phases `plan`, `search`, `filter`, `read`, `assess`, and `synthesize`; failures report `error`. The worker's text and reasoning are not appended to the main run.
- Planner/assessor/synthesizer bounded non-tool calls at 8 KiB/20 s, 16 KiB/30 s, and 32 KiB/60 s, with one retry per provider call.
- Bundle bounds: 2,000-character summary, 12 claims, 12 sources, 500-character excerpts, eight coverage entries, 12 gaps, 16 queries tried, and eight provider failures. The injected tool result is 8,000 characters; stored JSON is 48 KiB; the portable `research_bundle` part is 8,000 characters.
- Source-ID validation: unknown IDs are dropped and counted; claims without a valid source are rejected. Claim conflicts remain visible and also feed bounded gaps.
- `no_relevant_evidence` with the queries tried when no source survives.
- `research` is advertised only when web search is enabled and ready, the conversation's search switch is on, and `web_search_subagent_enabled` is on. It is absent in incognito and in deep research.
- Worker model defaults to the run's model; Settings may specify a model ID or `connection:model` with a visible fallback.
- A compact `ResearchBundleCard` with summary, tier, elapsed, source count, coverage, gaps, claims/conflicts, and a source disclosure; the worker transcript and raw pages never enter the main transcript.
- The `research_bundles` table is not exported; the message part is the portable projection.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Schema 11 migration and bundle persistence | `crates/eggui-store/migrations/0011_research_bundles.sql`; `SCHEMA_VERSION = 11`; `schema_ten_upgrades_to_research_bundles_and_reports_eleven`; `research_bundles_insert_get_list_and_cascade_from_conversation_delete`, `research_bundles_list_for_conversation_delete_and_cascade` |
| Bundle type validation and size bounds | `ResearchBundle::validate` in `crates/eggui-core/src/lib.rs`; `research_bundle_validate_applies_caps_and_trims_empty_values`, `bundle_validation_caps_fields_and_drops_unknown_claim_ids`, `bundle_size_enforcement_keeps_the_json_bounded` |
| Bounded worker loop and cited bundle | `search_worker.rs`; `worker_returns_a_cited_bundle_for_a_repository_target`, `repository_targets_map_to_a_validated_locator`, `fetch_ranking_prefers_exact_and_authoritative_sources` |
| Planner/assessor/synthesizer fallbacks and retry | `planner_rejects_malformed_empty_and_oversized_responses`, `worker_falls_back_when_assessor_and_synthesizer_responses_are_malformed`, `worker_retries_one_transient_provider_failure_in_the_same_budget_slot` |
| Worker deadline and cancellation | `worker_deadline_caps_match_the_tier_contract`, `worker_deadline_returns_a_partial_bundle_with_gaps`, `cancelled_worker_returns_no_bundle_and_persists_nothing` |
| `research` tool gating and bounded arguments | `research_tool_is_available_only_for_enabled_regular_web_search`, `research_tool_rejects_invalid_arguments_disabled_and_exhausted_workers`, `research_arguments_and_tool_message_are_bounded`, `research_argument_parser_accepts_single_multi_and_depth_shapes`; `incognito_never_receives_tool_definitions` |
| Source-ID validation, conflicts, and empty evidence | Synthesizer/assessor parser tests; `research_tool_messages_frame_untrusted_data_and_report_empty_evidence`, `research_tool_message_includes_claim_conflicts`; `reconcile_part_claim_sources_drops_stale_ids_and_orphan_claims` |
| Portable bundle part and export boundary | `completed_run_appends_a_bounded_research_bundle_part`; `research_bundles_are_not_exported_but_bundle_parts_round_trip`; `ResearchBundle::to_message_part` |
| Bundle card and source disclosure | `web/src/lib/components/chat/ResearchBundleCard.svelte`, `MessageItem.svelte`, `message-parts.ts`; web component tests and the 29-test browser suite |
| No memory, actions, shell, cloning, or recursion | Worker tool list and loop in `search_worker.rs`; `WorkerRequest`/`WorkerBudget`; no memory or action call exists in the worker path |
| Deep research unchanged and separate | `DEEP_RESEARCH_BUDGET` and `deep_research.rs` unchanged; deep runs keep the two-function surface and never receive `research` |
| No new terminal run status | Existing statuses plus `Completed.gaps` and `generation_incomplete` |

## Verification

Run on the working tree after the M011 coverage-escalation test landed:

```text
cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  217 passed (eggui-core 10, eggui-integrations 25, eggui-server 132,
  eggui-store 50); 0 failed

npm --prefix web run check
  0 errors, 0 warnings

npm --prefix web run test
  10 files, 93 tests passed

npm --prefix web run build
  passed; the existing Vite chunk-size advisory remains

EGGUI_E2E_PORT=4185 npm --prefix web run test:e2e
  29 tests passed
```

## Focused test summary

The passing workspace suite includes migration 10-to-11, bundle insert/get/list/delete and cascade, bundle validation and size rejection, export exclusion with message-part round-trip, worker repository-target bundle production, planner/assessor/synthesizer fallbacks, one provider retry, worker deadline and cancellation, `research` gating and bounded arguments, unknown source-ID dropping, conflict reporting, and the portable bundle part. These tests are part of the 217-passing workspace suite; no separate filtered Rust run was performed for this record.

## Known limits

- No dedicated browser test exercises a four-aspect parallel bundle.
- The fanout merge/failure matrix and the worker deadline/cancel paths are unit/fixture tested, not live-load tested.
- No live multi-aspect provider run has been completed for this line.
- Repository reads are telemetry-only; repository content is not injected into the main context.
- No screenshots were captured for this line.
- Citation integrity is proven against supplied source IDs; it does not prove every synthesized claim is true.
- Bundle summaries can lose nuance or reflect injected source text; the worker frames external text as untrusted data but cannot eliminate that risk.
- Live verification pending restart.

## Recommendation

**Closed with known limits.** M010 delivers the bounded worker, cited bundle, migration, portable part, card, gating, fallbacks, and cancellation behavior required by the plan, with all gates passing. The remaining limits are live multi-aspect evidence and browser coverage, not contract or trust-boundary failures. Live checks should be appended after a server restart before treating this record as final.
