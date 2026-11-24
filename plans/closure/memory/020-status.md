# Memory M020 — closure record

Status: **closed with exceptions.**

Implementation commit: `5bc3de8` (`feat(memory): add long-running bot memory and bounded
harness self-improvement`, 70 files).

Plan: [Memory M020](../../implementation/memory/020-procedural-memory-and-replay-admission.md).

## What changed

- Migration 0051 adds agent-scoped playbooks, run history and promotion proposals.
  Playbook rows carry evidence, version/status and replay-result fields; run rows
  have an idempotency key and are retained while referenced by runs.
- The store validates evidence against stored task results, episodes, verified
  tool results or owner instructions in the owning agent/folder scope. Drafts
  remain outside retrieval.
- Admission checks per-step mapped outcomes and a distinct stored baseline; it
  records a result and is idempotent. Versions can be superseded or retired.
- Retrieval renders active, task-ranked playbooks as reference data in a separate
  `## Procedures` section. It is capped at two playbooks and 2 KiB and reserves
  the existing tail budget.
- Promotion creates an explicit proposal rather than copying a playbook. The
  Agent Memory panel displays draft/admitted status, evidence, replay results
  and a filter for retired/superseded playbooks.
- Closure correction: migration `0054_playbook_owner_cascade.sql` makes a
  playbook's runs and proposals cascade with the playbook. The `0051` foreign
  keys were `ON DELETE RESTRICT`, so a bot whose agent owned an admitted
  playbook could not be deleted at all: the delete failed with
  `bot_delete_failed` and left the bot permanently retired. The store test
  `deleting_a_bot_whose_lead_owns_an_admitted_playbook_succeeds` covers it.

## Requirements to evidence

| Acceptance | Evidence |
|---|---|
| 1. Agent-scoped, evidence-backed, versioned and never deleted | `drafts_require_stored_evidence_and_only_verified_task_replay_admits` and `versions_retire_and_run_history_are_auditable_and_idempotent` (`crates/eggui-store/src/memory_playbooks.rs`) cover evidence, versions, supersede and retirement. **Partial:** migration `0051_memory_playbooks.sql:3-4` uses `ON DELETE CASCADE` for agent/folder deletion, so a playbook is removed when its owning agent is removed; it is never deleted while that agent lives. Closure correction: `0054_playbook_owner_cascade.sql` also cascades the playbook's runs and proposals, so the owning agent can actually be deleted. |
| 2. Drafts are not retrieved until admission | `unmapped_step_reports_first_missing_index_and_keeps_draft` and `per_step_matching_stored_outcomes_admit_and_are_idempotent` (`crates/eggui-store/src/memory_playbooks.rs`) cover fail-closed drafts and positive admission. **Partial:** M027 admission matches per-step stored outcomes and a separate baseline; it reports `executed=false` and `provider_called=false`, so it does not execute steps or establish causal improvement as the plan's replay description implies. |
| 3. Separate `## Procedures` section is capped and does not displace memory/tail | `crates/eggui-server/src/playbooks.rs:212-259` limits rendering; `crates/eggui-server/src/bots/context.rs:552-590` inserts it after memory and reserves tail bytes. **Partial:** no procedure-specific composition test asserts the combined cap/no-displacement behavior. |
| 4. Sibling/superior refusal; root read-only access to descendant | The playbook list route checks `can_view_agent_memory` (`crates/eggui-server/src/playbooks.rs:50-73`); `drafts_require_stored_evidence_and_only_verified_task_replay_admits` checks root-to-lead visibility and denies lead-to-root visibility (`crates/eggui-store/src/memory_playbooks.rs:1212-1223`). The store policy is self or root-descendant access (`crates/eggui-store/src/agent_memory.rs:254-274`). |
| 5. Promotion is a proposal, not a copy | `versions_retire_and_run_history_are_auditable_and_idempotent` asserts a parent proposal is created and the root's playbook list remains empty (`crates/eggui-store/src/memory_playbooks.rs:1317-1335`). |
| 6. A playbook cannot grant tools, permissions, scope or network routes | Playbooks are text-only; `render_playbooks` labels them reference data and says they never grant tools/permissions/scope/network (`crates/eggui-server/src/playbooks.rs:212-259`). The API exposes playbook records/actions, not capability grants. |
| 7. Full store/server/web gates pass; browser covers draft/admitted/retired states and context inspector | **Partial.** The gate block below records the run: core 23 passed, store 295 passed, server 928 passed and 5 ignored, Clippy and rustfmt clean, web check 0 errors/0 warnings, web build pass, web tests 1,047 passed across 103 files, e2e/bots.spec.ts 12 passed and e2e/bot-memory-line.spec.ts 5 passed. `web/e2e/bot-memory-line.spec.ts` covers the draft UI and a successful admission; it does not cover retired-state rendering or `## Procedures` in the context inspector. |

## Commands and results

```sh
cargo test --offline -p eggui-core -- --test-threads=1
# 23 passed; 0 failed

cargo test --offline -p eggui-store -- --test-threads=1
# 295 passed; 0 failed

cargo test --offline -p eggui-server --bin eggui -- --test-threads=1
# 928 passed; 0 failed; 5 ignored

cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings
# clean

cargo fmt --all -- --check
# clean

npm --prefix web run check
# 0 errors, 0 warnings

npm --prefix web run build
# pass

npm --prefix web run test
# 103 files, 1,047 passed

npx playwright test e2e/bots.spec.ts
# 12 passed

npx playwright test e2e/bot-memory-line.spec.ts
# 5 passed
```

These are the whole-line gates at the closure commit plus the closure
corrections, not a per-plan subset. One `e2e/bots.spec.ts` run that started
while the web unit suite was still finishing failed two timing-sensitive cases:
the spent-budget case read the bot's first-run charge before it landed
(`remaining_today` 1000 instead of 0), and the dream case waited 90 s for a
wake the scheduler had not started yet. Both pass when the spec runs on its
own, and the recorded runs above are those alone runs.

## Migration and compatibility

`crates/eggui-store/migrations/0051_memory_playbooks.sql` adds
`memory_playbooks`, `memory_playbook_runs` and `memory_playbook_proposals`; it
sets SQLite `user_version=51`. It does not rewrite existing memory rows.

The current checkout has `SCHEMA_VERSION = 54`
(`crates/eggui-store/src/lib.rs:71`) after later migrations; 51 is the version
introduced by M020, not the current checkout's final schema version.
`0054_playbook_owner_cascade.sql` (54) rebuilds `memory_playbook_runs` and
`memory_playbook_proposals` with `ON DELETE CASCADE` on `playbook_id`; every
existing row keeps its value.

## Known risks and limits

- Agent/folder deletion cascades to playbooks, contrary to an unqualified
  never-delete invariant. Retiring or superseding a playbook retains its row.
  Before closure correction `0054`, the same cascade was blocked by a
  restricted foreign key, so a bot with an admitted playbook could not be
  deleted and stayed retired; that path now works.
- Admission demonstrates matching stored outcomes, not executing steps or that
  the candidate caused an improvement. The accepted fixture can have successful
  stored outcomes both with and without the candidate.
- The context composition has a hard cap and tail reserve in code, but no
  procedure-specific test was found to verify memory/tail non-displacement in
  the composed prompt.
- The browser evidence covers draft and admitted states only. Retired-state
  rendering and the context inspector are not covered by the inspected tests.
- The store, server and web gates pass; the gate block carries the numbers.

## Recommendation

**Closed with exceptions.** The stored-evidence admission, versioning, retrieval
and oversight paths are present, but the exceptions above remain: agent/folder
deletion may remove rows, admission is not an executed replay, composition and
browser coverage is incomplete. M027 documents the per-step stored-evidence
method; it does not turn it into execution.