# Memory M027 — Playbook replay admission v2 (corrective)

Status: **ready**. [ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md)
accepted 2026-11-23. Repository baseline `07e4f87`, schema 51. No SQL schema.
Source roadmap: [bot-memory roadmap](../../subsystems/bot-memory-roadmap.md).
Corrective of: [M020](020-procedural-memory-and-replay-admission.md).
Related: [M016](016-bot-wake-episodes-and-retention.md), ADR-0027.
Research: [2026-11-24 memory line gap review](../../research/2026-11-24-memory-line-gap-review.md).
Primary class: correctness.

## 1. Objective

Replace lexical step coverage with per-step stored evidence and an explicit
with/without outcome comparison, while keeping admission deterministic,
provider-free and non-executing. Every active playbook must map each declared
step to a stored object in its own scope and a recorded expected outcome.

## 2. Readiness and dependencies

HARD: M020 implemented (playbooks, evidence refs, admission, run history).

INTERFACE: `PlaybookEvidenceRef`, `evidence_json`, `evidence_text`,
`memory_playbook_runs`, `memory_episodes`, task results and owner
instructions, and the client DTO mirror.

SOFT: M024 types the playbook surface; it already covers the existing DTOs.

OPERATIONAL: the store and server suites and the agent Memory panel.

## 3. Inspected current-state evidence

- `step_covered` admits a step when at least half of its words appear in the
  task-result body (`crates/eggui-store/src/memory_playbooks.rs:238-243`).
- Admission takes the first `task_result` evidence, requires all steps to be
  covered by that one body and the recorded outcome not to be a failure, and
  records `method: "stored_verified_outcome_check"`
  (`crates/eggui-store/src/memory_playbooks.rs:306-320`).
- The M020 plan requires the recorded steps to be executed against a stored task
  or M017 fixture, with and without the candidate, and the outcome compared; the
  first pass must be deterministic and model-free
  (`plans/implementation/memory/020-procedural-memory-and-replay-admission.md`,
  "Expected changes / Server").
- `PlaybookEvidenceRef` has only `kind` and `id`
  (`crates/eggui-store/src/memory_playbooks.rs:13-17`; the client mirror is
  `crates/eggui-core/src/client_api_dtos.rs:1898-1902`).
- `evidence_json` is bounded at 8192 bytes and stores the refs
  (migration `0051`).
- `memory_playbook_runs` records `outcome`, `evidence_json` and an idempotency
  key (`(playbook_id, run_id)`), and `replay_result_json` holds the result
  (migration `0051`).
- Drafts are not retrieved; active retrieval is limited to two playbooks and
  2 KiB (`crates/eggui-server/src/bots/context.rs`).

## 4. Invariants and non-goals

Invariants:

- A playbook is admitted only when every step has its own stored evidence in the
  same agent folder and the recorded outcome matches.
- The check is deterministic, provider-free and does not execute a step, call a
  tool or read the network.
- A step without evidence keeps the playbook `draft`; it is never admitted on
  lexical similarity alone.
- A foreign, missing or failing evidence object refuses admission.
- Admission is idempotent; a second call does not duplicate a run or a counter.
- Active playbooks keep their status; a new version must carry v2 evidence.
- No shared team playbook, no cross-agent evidence, no promotion copy.
- No SQL schema; the evidence shape is additive JSON.

Non-goals:

- Executing the steps, invoking a model, a tool or a workspace.
- A code-execution skill library or a new permission.
- Auto-promoting a draft or rewriting an active playbook in place.
- Changing the retrieval budget or the two-playbook cap.

## 5. Expected changes

### Evidence shape

Extend `PlaybookEvidenceRef` additively:

```rust
pub struct PlaybookEvidenceRef {
    pub kind: String,          // task_result | episode | owner_instruction
    pub id: String,
    #[serde(default)]
    pub step: Option<usize>,   // 0-based step index
    #[serde(default)]
    pub expected: Option<String>, // bounded 200, the recorded outcome token/JSON
}
```

Existing rows parse with `None` and remain valid drafts. The client mirror and
the generated schema gain the two optional fields.

### Admission

Replace the lexical check with:

1. **Step mapping.** Every index in `0..steps.len()` has at least one ref with
   `step == Some(index)`. A missing index refuses admission with
   `steps_unmapped`.
2. **Resolution.** Each step ref resolves through `evidence_text` to a stored
   object in the playbook's agent and folder. A missing or foreign object refuses
   with `evidence_unresolved`.
3. **Expected outcome.** `expected` is required for a step ref. A step ref must
   be a `task_result` (or an owner instruction that carries an explicit expected
   outcome); an `episode` may be cited as supporting evidence but cannot satisfy
   a step. For a `task_result`, `expected` is a JSON object whose keys and scalar
   values must be a subset of the stored JSON (for example `{"success":true}` or
   `{"outcome":"completed"}`). A mismatch refuses with `outcome_mismatch`.
4. **Without-candidate baseline.** The stored task result without step mapping
   is the baseline. A stored `success:false` or a failing outcome token refuses
   with `fixture_failed`.
5. **With-candidate result.** Admission succeeds only when all steps map, all
   expected values match and the baseline is non-failing. Record
   `{"method":"per_step_stored_evidence_v1","steps_total":N,"steps_mapped":N,
   "with_outcome":"success","without_outcome":"success","fixture_id":"...",
   "admitted":true,"provider_called":false,"executed":false,"reason":"..."}`
   in `replay_result_json` and in the run's `evidence_json`.
6. **Idempotency.** The run's idempotency key is derived from the playbook id,
   the evidence JSON and the result; a retry inserts no second run and does not
   double the counters.
7. **Status.** A pass marks `active` and `last_verified_at_ms`; a fail leaves
   `draft` with the reason. Active playbooks are not re-admitted by this change.

### Server and web

- The admission route returns the mapped/unmapped counts and the reason; the
  draft UI shows "N of M steps have stored evidence" and the first missing step.
- The Playbooks section marks a legacy draft as "Needs per-step evidence" and
  does not present it as usable.
- A superseding version can add the step refs; the old version is
  `superseded`, never rewritten.

### Documentation

`architecture/memory.md` states that replay admission is per-step stored
evidence with a with/without outcome comparison, not execution; the terminology
entry for "replay admission" is updated.

## 6. Ordered work packages

1. **Evidence shape.** Add the optional fields to the store and client types;
   keep legacy rows parsing.
2. **Mapping and resolution.** Implement step mapping, resolution and expected
   matching; keep `evidence_text` as the single resolver.
3. **Admission.** Replace the lexical path, record the structured result and
   keep idempotency.
4. **Server and web.** Return the counts and reason; render the missing step.
5. **Tests and docs.** Legacy, mapped, missing, foreign, mismatched, failing and
   idempotent cases.

## 7. Crash, cancel, error and concurrency semantics

Admission is one immediate transaction; a crash leaves the playbook `draft`
with no run or a committed run, never a partial activation. The run insert is
idempotent. Two concurrent admissions serialize; the second sees `active` and
returns the idempotent result. No provider, tool or network call is made, so
there is no timeout or partial execution.

## 8. Migration and compatibility

No SQL schema. Existing `evidence_json` rows parse with `step: None` and
`expected: None`; they stay drafts unless they were already active. Active
playbooks keep their status and are not re-verified retroactively. An export
with the old refs imports unchanged. A v2 admission is required for a new
version; the old version is superseded, not rewritten.

## 9. Focused tests

- All steps mapped with matching expected values admits and marks `active`.
- One unmapped step stays `draft` with `steps_unmapped` and the missing index.
- A foreign or missing evidence id is refused.
- A mismatched expected value stays `draft`.
- A stored failing outcome stays `draft`.
- A legacy ref without `step` stays `draft` (no automatic promotion).
- A second admission is idempotent and does not double the counters.
- No provider call, no tool call and no network access in the test.
- An active playbook from before the change is still active and retrievable.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-core -- --test-threads=1
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui playbook -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui memory -- --test-threads=1
cargo clippy --offline -p eggui-store -p eggui-server --all-targets -- -D warnings
npm --prefix web run check
npm --prefix web run build
npm --prefix web run test
```

The browser gate covers a draft with a missing step, a successful admission and
a legacy draft.

## 11. Documentation

`architecture/memory.md` procedural-memory section and the "replay admission"
terminology entry. The M020 closure record records the v2 method.

## 12. Acceptance criteria

1. No playbook is admitted on lexical step coverage alone.
2. Every active v2 playbook has per-step stored evidence and a recorded expected
   outcome.
3. A missing, foreign, mismatched or failing evidence case stays `draft`.
4. Admission is deterministic, provider-free and non-executing.
5. Active playbooks are not rewritten; a new version is superseded.
6. No SQL schema and no permission/tool change.
7. The full gates pass.

## 13. Stop conditions

Stop if a step cannot be mapped to stored evidence; keep the playbook `draft`
rather than loosening the check. Stop if the check requires executing a step, a
tool, a workspace or a model; that is a separate ADR. Stop if a legacy active
playbook would be demoted or rewritten.

## 14. Closure and handoff

Closure record: `plans/closure/memory/027-status.md` with the mapped, missing,
foreign, mismatched, failing, legacy and idempotent cases and the non-execution
evidence. Handoff: M020 can close after this plan; a future execution replay is
a separate ADR and is not authorized here.
