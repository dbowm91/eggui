# Memory M027 — closure record

Status: **closed.** Implementation commit: `d2dc68e` (per-step stored-evidence admission v2). Browser evidence recorded by `663ed5e`; it covers draft states, not successful admission. No SQL schema change.

Plan: [Memory M027](../../implementation/memory/027-playbook-replay-admission-v2.md).

## Implementation scope

- Evidence references carry optional step index and expected outcome; legacy references remain readable but cannot admit a draft.
- Admission resolves each mapped reference in the same agent/folder scope, compares stored outcomes, and returns structured mapped/unmapped counts, reason and replay result. It is provider-free and does not execute steps.
- The without-candidate baseline is the stored task result that carries no step mapping. A step-mapped result is the with-candidate evidence and can never stand in for that baseline: a draft with only step-mapped evidence stays a draft with `fixture_failed`.
- The client mirror and Playbooks panel expose step coverage and legacy-draft status; `architecture/memory.md` describes replay admission as stored evidence, not execution.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| 1. Lexical coverage alone does not admit a playbook | `unmapped_step_reports_first_missing_index_and_keeps_draft` and `legacy_evidence_without_step_does_not_promote` (`crates/eggui-store/src/memory_playbooks.rs`) |
| 2. Successful v2 admission requires per-step evidence, matching stored outcomes and a distinct without-candidate baseline | `per_step_matching_stored_outcomes_admit_and_are_idempotent` asserts both step mappings, expected values, the unmapped baseline, stored outcomes and active status; `a_step_mapped_result_cannot_stand_in_for_the_without_candidate_baseline` refuses a step-mapped result used as its own baseline (`crates/eggui-store/src/memory_playbooks.rs`) |
| 3. Missing, foreign, mismatched and failing evidence stays draft | `missing_and_foreign_step_evidence_are_unresolved`, `mismatched_expected_value_keeps_draft`, and `stored_failing_baseline_keeps_draft` (`crates/eggui-store/src/memory_playbooks.rs`) |
| 4. Admission is deterministic, provider-free and non-executing | `per_step_matching_stored_outcomes_admit_and_are_idempotent` asserts `provider_called=false`, `executed=false`, structured outcomes and one idempotent run (`crates/eggui-store/src/memory_playbooks.rs`) |
| 5. Existing active rows remain active; new versions supersede without rewriting | `previously_active_legacy_playbook_stays_active_and_retrievable` and `drafts_require_stored_evidence_and_only_verified_task_replay_admits` (`crates/eggui-store/src/memory_playbooks.rs`) |
| 6. No schema or permission/tool change | Evidence shape is additive JSON in `crates/eggui-store/src/memory_playbooks.rs` and `crates/eggui-core/src/client_api_dtos.rs`; commit `d2dc68e` adds no migration or tool |
| 7. Store/server, Clippy and web gates pass | Store: 293 passed, 0 failed; server bin: 927 passed, 0 failed, 5 ignored; Clippy clean; web check 0 errors/0 warnings, build passes, web tests 1,046 passed across 103 files |

## Browser evidence

`npx playwright test e2e/bot-memory-line.spec.ts` → 3 passed. Screenshot: [01-playbook-draft-step-evidence.png](027/screenshots/01-playbook-draft-step-evidence.png). The browser verifies partial and legacy drafts remain unpromoted.

## Acceptance and limits

Successful admission is covered by the store suite, not the browser: the browser gate cannot create a stored, verified task result in an agent's own folder. The browser evidence therefore does not claim successful admission; it demonstrates only mapped/missing step display and legacy-draft handling.

## Handoff

M027 closes M020's stored-evidence admission gap; executing playbook steps remains outside this milestone.
