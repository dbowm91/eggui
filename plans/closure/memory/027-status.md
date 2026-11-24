# Memory M027 — closure record

Status: **closed.** Implementation commit: `d2dc68e` (per-step stored-evidence admission v2). Browser evidence recorded by `663ed5e` and extended in this closure, which covers a successful admission, not only draft states. The closure adds migration `0054` (schema 54) for the playbook owner cascade described under M020; the admission path itself changes no schema.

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
| 6. No schema or permission/tool change | Evidence shape is additive JSON in `crates/eggui-store/src/memory_playbooks.rs` and `crates/eggui-core/src/client_api_dtos.rs`; commit `d2dc68e` adds no migration or tool. The closure adds migration `0054` for the playbook owner cascade (see the M020 record); it changes no evidence shape, permission or tool |
| 7. Store/server, Clippy and web gates pass | Store: 295 passed, 0 failed; server bin: 928 passed, 0 failed, 5 ignored; core: 23 passed; Clippy clean; cargo fmt clean; web check 0 errors/0 warnings, build passes, web tests 1,047 passed across 103 files |

## Browser evidence

`npx playwright test e2e/bot-memory-line.spec.ts` → 5 passed. Screenshots:
[01-playbook-draft-step-evidence.png](027/screenshots/01-playbook-draft-step-evidence.png)
and [02-playbook-admitted.png](027/screenshots/02-playbook-admitted.png).

The gate covers three states in the browser: partial and legacy drafts stay
unpromoted, and a draft is admitted on per-step evidence and a distinct
baseline. The admission is built from public APIs only — a lead agent, a task
group, two task items whose results are stored and waived, a playbook, and the
admission route — so no fixture route and no fabricated decision is involved.
The panel then shows the playbook as active with its step coverage and
success count.

## Acceptance and limits

Successful admission is now covered by the browser as well as the store suite.
An earlier version of this record said the browser could not create a stored,
verified task result; that was wrong: `POST /api/v1/task-items/{id}/waive`
marks an item done and verified, which is exactly the stored outcome the
admission resolves. The admission stays deterministic and non-executing: it
matches stored outcomes, reports `provider_called=false` and `executed=false`,
and never runs a playbook step.

## Handoff

M027 closes M020's stored-evidence admission gap; executing playbook steps remains outside this milestone.
