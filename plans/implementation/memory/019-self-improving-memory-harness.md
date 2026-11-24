# Memory M019 — Autonomous memory harness development

Status: **blocked on M018**. [ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md)
accepted 2026-11-23. Repository baseline `264a15c`, schema 46.
Source roadmap: [bot-memory-roadmap](../../subsystems/bot-memory-roadmap.md).
Related: [M017](017-long-horizon-bot-memory-evaluation.md),
[M018](018-memory-harness-profiles.md),
[M021](021-memory-write-path-unification.md), ADR-0025, ADR-0027.
Research: [2026-11-23 long-running bot memory](../../research/2026-11-23-long-running-bot-memory-and-self-improving-harness.md).
Primary class: capability.

## 1. Objective

Make memory-harness development a default-on, autonomous subsystem. It observes
failure logs, proposes bounded configuration changes, predicts their effect,
evaluates them in shadow mode, applies a passing candidate **without owner
approval**, monitors a canary window and reverts automatically on regression.
The work is managed through the existing task groups and agents. The bot sees a
bounded log of the engineering decisions so it can learn what works. The owner
can pause development (the current harness stays active), disable it (the bot
reverts to the default harness) or roll back to the previous profile or the
default. The active harness is keyed to the model identity.

## 2. Readiness and dependencies

HARD: M018 (model-keyed profiles, enabled/paused controls, resolver and
evaluation runner) and M017 (the long-horizon baseline).

INTERFACE: `bot_memory_profiles`, `memory_harness_profiles`,
`memory_harness_runs`, `resolve_memory_harness`, the bot model binding, the
run snapshot, the existing `task_groups`/`task_items`/`agents` APIs, the
bot maintenance pass and the bot budget ledger.

SOFT: M021 (one memory-write path) should land before the loop is evaluated; a
second write path would make the failure log ambiguous.

OPERATIONAL: the M017 Standard run, a deterministic optimizer fixture, a group
fixture and a browser gate for the Harness panel.

## 3. Inspected current-state evidence

- M018 provides the immutable default, the per-bot overlay, the model key, the
  enabled/paused controls and the evaluation runner. None exists at the baseline.
- The bot model binding is explicit (`bots.model_connection_id`, `bots.model_id`)
  and a wake refuses without it. The model key can be derived from the binding.
- The existing autonomy line provides persistent leads, task groups, work items,
  task events, agent wakes, budgets and the owner queue. A standing group can
  manage the improvement work without a new scheduler.
- The current run snapshot records memory item ids, scores, weights, components
  and the rendered block; extraction diagnostics and memory tool activity are
  durable. These are the failure signals the subsystem can group.
- There is no `memory_harness_edits` table, no candidate lifecycle, no canary,
  no automatic rollback and no bot-visible harness decision log.
- SIM (arXiv 2611.18856) records a rationale, a predicted outcome, an observed
  outcome and the evaluation context per edit, grouped by recurring problem.
  EvolveMem (arXiv 2605.13941) diagnoses from failure logs and applies guarded
  changes with revert-on-regression. Harness² (arXiv 2610.14224) separates the
  per-task experiment from the durable experience library and warns that a
  behavioural difference is not correctness.

## 4. Invariants and non-goals

Invariants:

- Development is **enabled by default**. No owner approval is required for a
  change the bot makes to its own memory system.
- The owner can **pause** development (the current active harness stays in use),
  **disable** it (the bot resolves to the default harness), or **roll back** to
  the previous profile or the default. These are controls, not approvals.
- Every candidate is evaluated in shadow mode on a held-out window before it is
  applied. A regression on a hard metric rejects it automatically.
- Every applied candidate enters a canary window. A regression during the
  canary reverts automatically to the previous profile or the default.
- The previous profile is always retained. Rollback never deletes a profile or
  a memory row.
- A profile is model-keyed. It applies only to the model key it was developed
  under. A model change resolves to the default and starts a new line; a
  cross-model transfer is a separate evaluated experiment, not an automatic
  apply.
- The subsystem is managed through one standing task group with a persistent
  lead and one work item per experiment. The root applies because it owns the
  bot's harness. No new scheduler, no new wake trigger and no separate queue.
- The bot sees a bounded `## Harness development` section (at most 2 KiB and
  the last five decisions) and a read-only `memory_harness_log` tool. The full
  record is for the owner. The section is reference data, not instructions, and
  never displaces memory, the tail or the current task.
- The subsystem is off the chat/wake hot path. It runs on the bot maintenance
  pass and the standing group's wakes, is charged to the bot's ledger under the
  existing maintenance work source, and has a bounded daily budget.
- Auto-apply is limited to M018's bounded config space. It never changes code,
  schema, tools, permissions, scopes, provider choice, network policy, memory
  content or another agent's memory. M021 owns the bot's own memory writes.
- The default profile is always available. A disabled, paused, invalid,
  model-mismatched, reverted or failed overlay never blocks memory access.
- The M004 gate and `MEMORY_RETRIEVAL_VERSION = 4` are unchanged.

Non-goals:

- Code-level self-modification or a model-authored schema, tool or permission.
- An owner approval queue for individual changes.
- Auto-apply outside the config space.
- A cross-model harness transfer without an explicit evaluated experiment.
- A new scheduler, a separate improvement service or a shared team memory.
- Unbounded experiments or unbounded prompt growth.
- Changing the default weights to fit a benchmark.

## 5. Expected changes

### Storage (schema 50, additive)

M018 already adds `memory_harness_profiles` with `model_key`,
`bot_memory_profiles` with `enabled`, `paused`, `active_profile_id`,
`previous_profile_id` and `model_key`, and `memory_harness_runs` with
`model_key` and `kind`.

M019 adds:

```sql
CREATE TABLE memory_harness_edits (
  id TEXT PRIMARY KEY,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  profile_id TEXT REFERENCES memory_harness_profiles(id) ON DELETE SET NULL,
  previous_profile_id TEXT REFERENCES memory_harness_profiles(id) ON DELETE SET NULL,
  model_key TEXT NOT NULL CHECK(length(model_key) BETWEEN 1 AND 240),
  group_id TEXT REFERENCES task_groups(id) ON DELETE SET NULL,
  item_id TEXT REFERENCES task_items(id) ON DELETE SET NULL,
  problem_key TEXT NOT NULL CHECK(length(problem_key) BETWEEN 1 AND 200),
  rationale TEXT NOT NULL CHECK(length(rationale) BETWEEN 1 AND 2000),
  predicted_outcome TEXT NOT NULL CHECK(length(predicted_outcome) BETWEEN 1 AND 2000),
  observed_outcome TEXT CHECK(observed_outcome IS NULL OR length(observed_outcome) <= 2000),
  evaluation_context_json TEXT NOT NULL DEFAULT '{}'
    CHECK(length(evaluation_context_json) <= 8192),
  evidence_json TEXT NOT NULL DEFAULT '{}' CHECK(length(evidence_json) <= 16384),
  decision TEXT NOT NULL CHECK(decision IN
    ('proposed','applied','kept','reverted','rejected','expired')),
  canary_result TEXT CHECK(canary_result IS NULL OR canary_result IN
    ('pending','passed','regressed')),
  created_at_ms INTEGER NOT NULL,
  applied_at_ms INTEGER,
  settled_at_ms INTEGER
);
CREATE INDEX memory_harness_edits_bot ON memory_harness_edits(bot_id, created_at_ms DESC);
CREATE INDEX memory_harness_edits_problem ON memory_harness_edits(problem_key, created_at_ms DESC);

CREATE TABLE memory_harness_candidates (
  id TEXT PRIMARY KEY,
  bot_id TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
  base_profile_id TEXT NOT NULL REFERENCES memory_harness_profiles(id) ON DELETE CASCADE,
  candidate_config_json TEXT NOT NULL CHECK(length(candidate_config_json) <= 8192),
  model_key TEXT NOT NULL CHECK(length(model_key) BETWEEN 1 AND 240),
  group_id TEXT REFERENCES task_groups(id) ON DELETE SET NULL,
  item_id TEXT REFERENCES task_items(id) ON DELETE SET NULL,
  problem_key TEXT NOT NULL CHECK(length(problem_key) BETWEEN 1 AND 200),
  rationale TEXT NOT NULL CHECK(length(rationale) BETWEEN 1 AND 2000),
  predicted_outcome TEXT NOT NULL CHECK(length(predicted_outcome) BETWEEN 1 AND 2000),
  status TEXT NOT NULL CHECK(status IN
    ('candidate','evaluating','applied','kept','reverted','rejected','expired')),
  evaluation_run_id TEXT REFERENCES memory_harness_runs(id) ON DELETE SET NULL,
  applied_profile_id TEXT REFERENCES memory_harness_profiles(id) ON DELETE SET NULL,
  previous_profile_id TEXT REFERENCES memory_harness_profiles(id) ON DELETE SET NULL,
  canary_until_ms INTEGER,
  created_at_ms INTEGER NOT NULL,
  expires_at_ms INTEGER NOT NULL,
  settled_at_ms INTEGER
);
CREATE INDEX memory_harness_candidates_bot
  ON memory_harness_candidates(bot_id, status, created_at_ms DESC);
```

The standing group is an ordinary `task_groups` row (title `Memory harness`)
owned by the root, with a persistent lead `Harness engineer` and one work item
per experiment. No new group or item table is added.

### The autonomous loop

1. **Observe.** On the bot maintenance pass, read the last M017/M018 artifacts,
   run snapshots, extraction diagnostics and memory tool activity. Group
   failures by problem key: `paraphrase_miss`, `stale_fact`,
   `contradiction`, `context_overflow`, `owner_context_overflow`,
   `duplicate`, `review_load`, `procedural_repeat`.
2. **Propose.** Create one to three candidates, each a validated diff over M018's
   config space, with a rationale, a predicted effect and the model key. Store a
   `memory_harness_candidates` row and a `memory_harness_edits` row with
   `decision='proposed'`. The evaluation and apply steps update the edit, so a
   rejected candidate is still a visible SIM record.
3. **Evaluate.** Run the candidate against the base on a held-out window through
   M018's runner. A regression on a hard metric marks the candidate and the edit
   `rejected` and stores the observed outcome. No owner action.
4. **Apply.** A passing candidate creates a `memory_harness_profiles` row with
   `status='active'`, sets the bot's `previous_profile_id` to the old active,
   sets `active_profile_id` to the new profile, and records `applied` with a
   `canary_until_ms`. This is one immediate transaction.
5. **Canary.** On each subsequent run, compare the canary metrics with the
   base. A hard regression reverts to `previous_profile_id` (or the default),
   marks the edit `reverted` and the candidate `reverted`, and records the
   observed outcome. A clean window marks the edit and candidate `kept`.
6. **Record.** The bot sees the bounded section and the log tool; the owner sees
   the full record, the canary status and the rollback controls.

The loop runs on the daily maintenance window, at most once per bot per day,
without owner action, only when development is enabled and not paused, the bot
has remaining budget, memory is not globally paused, and the model key is
present. It is charged to the bot ledger under `maintenance` and has a daily cap
(for example 2% of the bot's daily allowance, or a fixed 10,000,000 tokens,
whichever is lower; the plan records the chosen value).

### Group management

- On first enable, `ensure_memory_harness_group(bot)` creates the standing
  group, the persistent lead and the first work item in one transaction. It is
  idempotent by `(bot_id, title)`.
- The lead observes and proposes; the root applies because it owns the harness.
  The lead cannot change the root's profile directly.
- Each experiment is a work item with the candidate id, the problem key, the
  predicted effect and the evaluation run. The lead reports; the root verifies
  and applies. The existing task events are the audit trail.
- Pausing development pauses new work items and wakes for the group; the active
  harness stays. Disabling development pauses the group and resolves the bot to
  the default. Re-enabling resumes the group only after a model-key and
  evaluation compatibility check.
- The group and its lead are bounded by the root's existing slot and token
  budgets. No new scheduler.

### Bot-visible decisions

- The bot context gains a `## Harness development` section after the memory
  sections and before the tail, capped at 2 KiB and five decisions. Each line:
  `- <time> · <problem> · <change> · predicted <x> · observed <y> · <status> · model <key>`.
- A read-only `memory_harness_log` tool returns up to 20 decisions, 8 KiB, with
  the same fields and the evaluation summary. It is available only to the bot's
  main agent and the group lead; it is not a write tool.
- The section and tool are reference data. They cannot grant a tool, a
  permission or a scope, and they never override the current owner request.

### Settings and controls

- `memory_harness_development = 1` and
  `memory_harness_development_paused = 0` by default, for new and existing bots.
- Disabling sets `enabled = 0`; the resolver returns the default. The developed
  profiles and edits are retained but inactive.
- Pausing sets `paused = 1`; the active overlay stays in use, but no new
  candidate is proposed, evaluated or applied.
- Re-enabling sets `enabled = 1`; if the last active profile's model key still
  matches and its last evaluation is still valid, it becomes active again;
  otherwise the bot starts from the default.
- Rollback restores `previous_profile_id` or the default after the same check.
  It is available to the owner and to the subsystem on a canary regression.

### API and web

- `GET /api/v1/bots/{id}/memory-harness` — state, active/previous profile,
  model key, enabled/paused, canary, last decisions.
- `PATCH /api/v1/bots/{id}/memory-harness` — enabled/paused only; owner only.
- `POST /api/v1/bots/{id}/memory-harness/rollback` — previous or default;
  owner only.
- `GET /api/v1/bots/{id}/memory-harness/log` — the full decision log, owner
  only.
- `GET /api/v1/bots/{id}/memory-harness/runs/{id}` — evaluation metrics.
- There is **no** apply/reject route. The subsystem applies.
- The bot Memory tab shows the controls, the current and previous profile, the
  model key, the canary, the decisions with predicted vs observed, and the
  rollback. It states that changes apply automatically and that disabling
  reverts to the default.

## 6. Ordered work packages

1. **Schema and store.** Edits, candidates, indexes, status transitions,
   expiry, group/item links. Tests.
2. **Model key and settings.** Derive the key from the bot binding; enabled and
   paused defaults; resolver integration; disable/pause/re-enable tests.
3. **Standing group.** Idempotent group, lead and first item; pause/resume;
   budget and slot bounds. Tests.
4. **Failure log reader.** Bounded query over M017/M018 artifacts and run
   snapshots; deterministic problem keys. Tests.
5. **Candidate generator.** Category -> config delta, at most three, validated
   by M018. Tests for each category and a no-op category.
6. **Shadow evaluation and auto-apply.** Held-out run, hard-metric regression
   rejection, active profile creation, previous pointer, transaction. Tests.
7. **Canary and rollback.** Canary window, automatic revert, manual rollback,
   disable -> default, pause keeps active. Tests.
8. **Bot-visible log.** `## Harness development` section, `memory_harness_log`
   tool, caps, identity gate. Tests.
9. **Web.** Controls, current/previous, model key, canary, decisions,
   predicted/observed, rollback. Browser gate.
10. **Docs.** `architecture/memory.md`, `architecture/bots.md`,
    `architecture/agents.md`; terminology for "memory harness development",
    "candidate", "canary" and "harness decision".

## 7. Crash, cancel, error and concurrency semantics

The candidate, evaluation and apply steps are durable rows. A crash during
evaluation leaves `evaluating`; startup marks the candidate and the edit
`rejected` with a recovery reason or requeues once. Apply is one immediate transaction: create the active
profile, set the previous pointer, update the bot state and record the edit. A
crash leaves the old or the new profile. Canary evaluation is idempotent per
`(candidate_id, run_id)`; a duplicate does not double-charge. A manual rollback
and a canary rollback are serialized by a per-bot lock; the second sees the new
state and revalidates. A model change during a canary cancels the canary and
resolves to the default. The subsystem never holds a transaction across an
evaluation or a provider call.

## 8. Migration and compatibility

Schema 50 is additive. The migration inserts `enabled = 1` and `paused = 0`
for every existing bot, so the new behavior is on by default. Existing profiles
are none; the bot starts from the default. Existing runs have no model key or
canary fields; the client treats them as absent. A rollback ignores the tables
and returns to the default; memory is untouched. Harness profiles, candidates,
edits and runs are local-only and are not in the portable bundle. Disabling
development is the compatibility path for an owner who does not want the new
behavior.

## 9. Focused tests

- A new and an existing bot have development enabled and not paused by default.
- The subsystem creates one standing group, one persistent lead and one work
  item; a second call is idempotent.
- A paraphrase-miss fixture creates a candidate with a rationale and a
  predicted effect; the candidate is validated by M018.
- A candidate that regresses a hard metric is rejected automatically and never
  applied.
- A passing candidate is applied without an owner action; the bot's active and
  previous profiles are correct; memory rows are byte-identical.
- A canary regression reverts to the previous profile and marks the edit
  `reverted`; a clean canary marks it `kept`.
- Disabling development resolves the bot to the default; the developed profile
  is retained but inactive.
- Pausing development keeps the active overlay and stops new candidates.
- Re-enabling restores the last active profile only after the model-key and
  evaluation check; a mismatch starts from the default.
- A model change resolves to the default and starts a new line; the old profile
  is not applied.
- The bot's `## Harness development` section is capped and contains the last
  decisions; the `memory_harness_log` tool is read-only and identity-gated.
- The subsystem does not run while development is disabled or paused, while
  memory is globally paused, or without budget.
- No owner approval route exists; the owner can only enable, pause, roll back
  or inspect.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui memory -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui agents -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui memory_eval -- --test-threads=1 --nocapture
npm --prefix web run check
npm --prefix web run build
npm --prefix web test
```

The M017 baseline and the M018 default-parity fixture must be unchanged when
development is disabled. A browser gate covers the controls, the canary, the
decision log and the rollback.

## 11. Documentation

`architecture/memory.md` gains the autonomous loop, the model key, the canary,
the automatic rollback, the standing group and the bot-visible decision log.
`architecture/bots.md` gains the enabled/paused controls and the disable ->
default rule. `architecture/agents.md` gains the standing group and the lead's
role. `plans/001-terminology-and-domain-model.md` adds **memory harness
development** (the default-on autonomous subsystem), **memory harness
candidate** (a bounded config change under evaluation), **canary** (the
post-apply observation window) and **harness decision** (the recorded problem,
change, prediction and observation).

## 12. Acceptance criteria

1. Development is enabled by default for new and existing bots; the owner can
   pause, disable and roll back, but is not an approval gate.
2. A candidate is evaluated in shadow mode, applied automatically on a pass,
   monitored in a canary and reverted automatically on a regression.
3. The previous profile is retained; rollback restores it or the default; no
   memory row is changed.
4. Disabling reverts to the default; pausing keeps the active harness; a model
   change falls back to the default.
5. The standing group, persistent lead and work items exist and are idempotent;
   no new scheduler or queue is added.
6. The bot sees a bounded decision section and a read-only log tool; the owner
   sees the full record.
7. Auto-apply is limited to M018's config space; code, schema, tools,
   permissions, scope and memory content are never auto-applied. M021 owns the
   bot's own memory writes.
8. The subsystem is budgeted, off the hot path and inactive when disabled or
   paused.
9. The full store/server/web gates pass; the browser gate covers the controls
   and the canary rollback.

## 13. Stop conditions

Stop if a change needs code, schema, a tool, a permission or a scope. Stop if a
candidate cannot be evaluated on a held-out window or cannot be canaried. Stop
if apply or rollback touches a memory row. Stop if the subsystem can run while
disabled or paused, on the hot path, without budget, or without a model key.
Stop if an owner approval is required for an individual change. Do not add a
cross-model auto-transfer or a separate scheduler.

## 14. Closure and handoff

Closure record: `plans/closure/memory/019-status.md` with the default-on
evidence, the auto-apply, the canary revert, the disable/pause/model-change
matrix, the group/work-item evidence, the bot-visible log and the no-approval
proof. Handoff: M020 may use the same group and canary primitives for playbook
experiments; a future plan may add a cross-model transfer experiment, but it is
not part of this line.
