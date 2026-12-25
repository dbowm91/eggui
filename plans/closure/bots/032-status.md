# Bots M032 — Autonomous memory correctness: closure record

Status: **closed**, 2026-12-24. No schema migration or portable format-version bump. Implementation commits: the branch delivery on `feat/auto-20261224-ac618ae5` at baseline `84a4e9961949e8c39dfb34bc8876f4d3abd389ab`; see the registry for the commit hash.

Plan: [032-autonomous-memory-correctness](../../implementation/bots/032-autonomous-memory-correctness.md). Roadmaps: [bots roadmap](../../subsystems/bots-roadmap.md), [bot-memory roadmap](../../subsystems/bot-memory-roadmap.md), [memory roadmap](../../subsystems/memory-roadmap.md). Research: [2026-12-24 memory improvement review](../../research/2026-12-24-memory-improvement-review.md).

## What changed

| Work package | Change and evidence |
|---|---|
| B1 — agent folder fallback | `crates/eggui-store/src/agent_memory.rs:384` / `:412` now joins the bot's folder through `LEFT JOIN folders bf ON bf.bot_id=b.id` (rather than binding the folder to the bot row id), matching sibling queries. Test `persistent_agent_without_its_own_folder_inherits_its_bots_folder_only` (`:3036`) covers a NULL-folder agent, its bot folder and sibling/other-bot/mismatched isolation. |
| B2 — portable retention class | `PortableMemoryEpisode` (`crates/eggui-store/src/portable.rs:190`) carries `retention_class`; export selects it (`:262`), validation accepts only `hot|warm|cold|archive` (`:916`), and import writes the label (`:1455`) with legacy missing values defaulting fail-closed to `archive` (`unwrap_or("archive")`). Tests: `portable_round_trip_preserves_episode_retention_classes_and_archive_stays_unsearchable` (`portable_tests.rs:2484`), `legacy_bundle_without_episode_retention_imports_fail_closed_as_archive` (`:2580`), `a_new_shape_bundle_is_refused_by_an_old_reader_checksum` (`:2625`). Documented in `architecture/memory.md`. |
| B3 — M030 acceptance narrowing | M030 acceptance item 1 is scoped to verified-work-item captures; fallback tool-call captures carry no portable evidence and remain refused by deterministic admission as `steps_unmapped` without weakening checks. Admission tests in `crates/eggui-store/src/memory_playbooks.rs`: `per_step_matching_stored_outcomes_admit_and_are_idempotent` (`:992`), `unmapped_step_reports_first_missing_index_and_keeps_draft` (`:1078`), `missing_and_foreign_step_evidence_are_unresolved` (`:1119`), `mismatched_expected_value_keeps_draft` (`:1202`), `a_step_mapped_result_cannot_stand_in_for_the_without_candidate_baseline` (`:1314`), `a_baseline_that_aliases_a_mapped_step_result_keeps_draft` (`:1351`). Fallback refusal is also covered by `a_run_without_verified_work_items_is_captured_without_a_verified_outcome` in `demonstration_capture.rs`; M030's plan/closure/registry/roadmap wording is corrected in the same working tree. |
| B4 — episode provenance | `crates/eggui-server/src/bots/context.rs:1797`–`:1832` renders a compact stable `episode:<id>` reference, end timestamp and source beside the sanitized title/summary within the existing 2 KiB / five-line section cap and reference-material framing; the inspector detail lists exactly the complete lines that survived truncation. Tests `recent_episodes_carry_reference_provenance_and_exact_inspector_detail` (`:3665`) and `recent_episodes_truncation_is_visible_and_inspector_lists_only_sent_lines` (`:3735`). |
| B5 — dream outcomes | Completed-dream consolidation returns distinct `BotConsolidationOutcome` outcomes (`Skipped(reason)`, `Consolidated(...)`, `Failed(class)`) with bounded safe classes and appropriate logging; scheduling, wake behavior and model calls are unchanged. Test `dream_consolidation_distinguishes_skips_success_and_store_failure` (`crates/eggui-server/src/bots/dream.rs:1168`). |
| M029 reconciliation | Registry and roadmap now record that M029 is superseded in part by M032 (B1/B2); the plain-chat 5-result slice is withdrawn (current `memory_search` defaults to 8 and the handler uses it), and the M029 plan carries a status note. No 5-result code change was made. |

## Requirements-to-evidence matrix (plan §12)

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | Persistent agent with NULL `folder_id` attached to a bot resolves that bot's folder episode scope and finds its qualifying episodes; siblings, another bot and mismatched folders see none | **Met.** `bf.bot_id=b.id` join at `agent_memory.rs:412`; `persistent_agent_without_its_own_folder_inherits_its_bots_folder_only` (`:3036`). |
| 2 | Portable round-trip preserves hot/warm/cold/archive and search eligibility; archive remains unretrievable; legacy bundles import as fail-closed archive; new-shape bundles refused by old readers via checksum; contract documented | **Met.** Export/import fields and validation; tests `portable_tests.rs:2484`, `:2580`, `:2625`; `architecture/memory.md` compatibility note. No format bump. |
| 3 | M030 acceptance narrowed to verified-work-item path; fallback drafts refused with `steps_unmapped`; per-step evidence/admission tests pass; admission not weakened | **Met.** M030 plan/closure/registry/roadmap corrected; six admission tests at `memory_playbooks.rs:992`–`:1351`; fallback refusal test and M030 closure evidence. |
| 4 | Recent-episode tail and inspector identify exactly sent episodes with stable reference, timestamp and source within byte cap; truncation visible; safe framing | **Met.** `context.rs:1797`–`:1832`; tests `context.rs:3665` and `:3735`. |
| 5 | Dream consolidation returns distinct skip/success/failure outcomes with bounded safe logging; skip vs failure tests pass; no raw DB details | **Met.** `dream.rs:1168`; outcome enum and call sites updated; safe classes only. |
| 6 | M029 stale 5-result claim withdrawn in registry/plan note; current 8-result behavior remains | **Met.** `plans/registry.md` M029 entry, `plans/subsystems/memory-roadmap.md` M029 entries and the M029 plan status note; `main.rs:22543` uses `limit.unwrap_or(8)` and the tool schema default is 8 (`:14477`). |
| 7 | Full Rust gates pass; closure record written | **Met.** 2,309 passed, 0 failed, 13 ignored; this record. |

## Verification gates

| Command | Recorded result |
|---|---|
| `cargo fmt --all -- --check` | pass |
| `cargo clippy --workspace --all-targets --locked -- -D warnings` | pass |
| `cargo test --workspace --all-targets --locked -- --test-threads=1` | pass — 2,309 passed, 0 failed, 13 ignored (store 457 passed; server 1,636 passed, 13 ignored; log `/tmp/eggui-rust-final.log`, exit 0) |
| `npm run check` / `npm run test` / `npm run build` / `npm run asset-budget` / `npm run check:client-api-types` (shared final gate; M032 touches no web file) | pass — 0/0 check, 153 files / 1,447 tests, build 6.88s, budget PASS, types exit 0 |

## Migration and compatibility

No schema migration. The portable bundle shape gains one optional episode field without changing the bundle format version ladder (11–13). New readers import legacy bundles (missing field → `archive`, non-searchable); older readers that drop the unknown field recompute a different checksum and refuse the new-shape bundle before writing anything (fail-closed). This incompatibility is stated, not accidental; a future format-version bump with a portable-format ADR remains the named alternative. M030's acceptance wording correction is documentation-only; capture/admission behavior remains fail-closed.

## Known limits and risks

- Older builds refuse new-shape bundles via checksum; forward compatibility is intentionally not promised without a format bump/ADR.
- Legacy bundles missing `retention_class` import all episodes as `archive`, so those episodes are not model-searchable until an owner/export updates them; this is the fail-closed contract.
- M030 fallback tool-call captures still produce no per-step evidence and are refused as `steps_unmapped`; any future fallback evidence capture needs a separate plan. This is intended behavior, not an unmet M030 criterion after B3.
- The memory runtime correctness checks are deterministic Rust tests; no live provider or browser path is needed for B1/B2/B4/B5. Full Rust gates passed; Chromium gates ran as the shared final suite.
- No commits were made before this delivery; the work is committed with this closure record.

## Recommendation

**closed.** All seven acceptance items are met, including the fail-closed compatibility evidence and the M030/M029 record corrections.
