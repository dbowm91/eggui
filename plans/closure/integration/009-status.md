# Integration M009 Closure — Adaptive regular web-search budgets and filtered results

Status: **closed with known limits** (2026-11-08)

Plan: [Integration M009](../../implementation/integration/009-adaptive-web-search-budgets.md)

ADR: [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)

Roadmap: [integration roadmap](../../subsystems/integration-roadmap.md)

Implementation state: uncommitted `main` working tree at closure; no commit or push was performed for this documentation pass.

Baseline: Integration M007 closed; schema version 10 before this line.

## Scope

M009 replaced the fixed four-search/six-fetch/eight-round regular-search profile with a run budget and made budget exhaustion a normal committed outcome. Delivered:

- `ResearchBudget` with Standard/Thorough tiers, deadline, provider requests, tool calls, searches, fetches, reserved finalization, subagent share, and tier-bounded result/excerpt caps.
- Standard: 3 minutes, 16 provider requests, 14 tool calls, 6 searches, 8 fetches, 2 reserved finalization. Thorough: 10 minutes, 60/50/20/30, 2 reserved finalization.
- One automatic escalation, a Settings maximum tier, a visible escalation activity, synthesis at 80% of the deadline, and answer-with-gaps at 100%.
- Deterministic relevance filtering with quality metadata, exact-target preference, labelled lookalike fallback, blocklist, canonical-URL dedupe, domain diversity, and a filter trace.
- Structured resolvers for crates.io, PyPI, npm, GitHub, GitLab, Codeberg, Gitea, Forgejo, Wikipedia/Wikidata, arXiv, DOI/Crossref, and official documentation hosts, with a curated allowlist and Settings extensions.
- `web_search` options (`intent`, `freshness`, domains, `context_size`) and a bounded query portfolio.
- `web_fetch` accepting one to five URLs and per-URL partial failures.
- Reserved finalization with `tool_choice: "none"`, one forced no-tools retry, accumulated-text fallback, `Completed.gaps`, and a committed `generation_incomplete` part on failed runs.
- `gaps` rendering, tier/filter-trace work activity, and Settings controls. No composer tier picker and no clarification gate.

M009 itself added no schema migration. The later M010 bundle table raised the line to schema 11.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Standard/Thorough budgets satisfy `provider_requests >= tool_calls + reserved_finalization` | `ResearchBudget::standard`/`thorough` in `crates/eggui-server/src/web_search.rs`; `standard_and_thorough_budgets_satisfy_the_arithmetic_invariant`, `allows_tools_stops_at_the_provider_and_tool_boundaries` |
| One-step escalation with a Settings cap and visible activity | `apply_thorough_escalation` in `crates/eggui-server/src/main.rs`; `escalation_is_a_single_step_to_thorough_values`; `settings_round_trip_subagent_controls_and_validate_ranges`; `web_search_max_tier` default/persistence tests in `crates/eggui-store/src/lib.rs` |
| Real wall-clock deadline; synthesis at 80%; answer-with-gaps at 100% | `BudgetClock` in `web_search.rs`; `budget_clock_reports_synthesis_and_deadline_boundaries`; deadline commit path in `dispatch_run`; `finalization_instruction_is_present_and_completed_events_carry_gaps` |
| Deterministic filter keeps exact targets and drops measured noise | `filter_evidence` in `web_search.rs`; `filter_keeps_the_exact_target_and_drops_the_measured_noise`, `filter_falls_back_when_nothing_survives`, `filter_never_resurrects_blocklisted_or_weak_cards`, `filter_dedupes_canonical_urls_and_enforces_domain_diversity` |
| No silent empty result; filter trace and queries tried | `no_relevant_evidence` payload in `execute_tool_calls`; `research_tool_messages_frame_untrusted_data_and_report_empty_evidence`; `FilterTrace::reason_summary` |
| Quality metadata preserved in the payload | `evidence_metadata_line`; `metadata_payload_surfaces_quality_and_uncertainty_labels` |
| Resolver registry and safe host allowlist | `extract_resolver_targets`, resolver URL builders, and `DEFAULT_RESOLVER_HOSTS` in `web_search.rs`; `resolver_extraction_accepts_packages_repositories_and_urls`, `resolver_extraction_ignores_invalid_names`, `resolver_hosts_are_allowlisted_and_extendable`, `registry_json_parsers_extract_repository_urls`, `reference_url_builders_validate_their_inputs`; `resolver_domain_setting_normalizes_and_rejects_invalid_hosts` |
| `web_fetch` accepts one to five URLs with per-URL failures | `parse_web_fetch_args` and the `web_fetch` path in `main.rs`; `parse_web_fetch_args_accepts_one_to_five_urls_and_dedupes`, `multi_url_payloads_are_truncated_with_a_marker`; e2e search suite |
| Finalization keeps the answer and never loses it to a fixed round cap | Finalization branch in `dispatch_run`; `finalization_instruction_is_present_and_completed_events_carry_gaps`; store partial-commit tests; e2e 29-test suite |
| `Completed.gaps` and portable `gaps`/`generation_incomplete` parts | `GenerationEventKind::Completed` in `crates/eggui-core/src/lib.rs`; `completed_event_parses_legacy_json_without_gaps`; store `completed_event_with_gaps_persists_a_bounded_gaps_part`, `failed_event_with_partial_text_commits_generation_incomplete` |
| No clarification gate for regular search | `dispatch_run` proceeds directly to the provider/tool loop; no clarification event, part, or state exists in the regular path |
| Tier and filter trace in the UI; neutral gaps notice | `WorkPanel.svelte`, `MessageItem.svelte`, `SettingsPage.svelte`; web component tests and the 29-test browser suite |
| Deep research unchanged | `DEEP_RESEARCH_BUDGET` and `deep_research.rs` retain 16 searches, 24 fetches, 20 provider requests, and the existing planner/fanout/verifier/PDF path; browser suite passes |
| No new terminal run status | Existing `completed`/`cancelled`/`failed`/`interrupted` statuses; gaps are event/part data |

## Verification

Run on the working tree after the M011 coverage-escalation test landed:

```text
cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  218 passed (eggui-core 10, eggui-integrations 25, eggui-server 133,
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

The passing workspace suite includes budget arithmetic and tool boundaries, escalation-once, Settings caps, deadline/synthesis boundaries, filter exact-target/noise/blocklist/dedupe behavior, resolver extraction and URL builders, host allowlisting, multi-URL fetch parsing and truncation, metadata preservation, `Completed.gaps`, and partial `generation_incomplete` commits. These tests are part of the 218-passing workspace suite; no separate filtered Rust run was performed for this record.

## Live verification

After the final merge, the server was restarted on `127.0.0.1:4184`. `GET /api/v1/healthz` returned `{"version":1,"status":"ok"}`, `PRAGMA user_version` returned `11`, and `research_bundles` existed. `GET /api/v1/settings` returned the new tier, deadline, resolver-domain, and subagent keys.

A live run used the real `ocg` connection and `muse-spark-1.3-contributor` with the prompt `review our cargo-cleanme github project`:

- The deterministic resolver produced `rsv_aa8f0388aef8b974` for `https://github.com/dbowm91/cargo-cleanme` from the crates.io registry record before the first search.
- The run escalated to Thorough and called `research` with four independent aspects.
- Four bundles were stored (11, 9, 5, and 3 sources); the main answer cited the resolver and bundle sources, listed visible gaps, and completed in about 5 minutes 53 seconds (459 events, 7,515 characters).
- The first two attempts exposed a real defect: the 4,000-character registry fetch truncated the crates.io JSON, so strict JSON parsing discarded the repository link. A bounded field-scan fallback now extracts `repository`/`homepage` from truncated JSON; the third run passed and the fallback has a regression test.

This is one live multi-aspect task, not the ten-task evaluation matrix described by the plan. No live latency percentiles, gap-rate corpus, or screenshots are claimed.

## Known limits

- No dedicated browser test exercises a four-aspect parallel bundle.
- The fanout merge/failure matrix and the worker deadline/cancel paths are unit/fixture tested, not live-load tested.
- The live run covers one multi-aspect task, not the full ten-task evaluation matrix.
- Repository reads are telemetry-only; repository content is not injected into the main context.
- No screenshots were captured for this line.
- Resolver precision, latency, and live gap rates have not been measured on a live corpus, so no metrics are reported.

## Recommendation

**Closed with known limits.** The adaptive budget, deterministic filtering, resolvers, multi-URL fetch, finalization, gaps, and partial-commit behavior meet the plan and pass the stated gates. The remaining limits are live-evaluation and browser-coverage gaps, not implementation or trust-boundary failures. The live resolver, four-aspect fanout, bundle persistence, and final answer were verified after restart; broader live evaluation remains the main limit.
