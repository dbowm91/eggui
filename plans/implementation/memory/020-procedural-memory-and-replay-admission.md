# Memory M020 — Procedural memory and replay admission

Status: **blocked on M016 and M017**. [ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md)
accepted 2026-11-23. Repository baseline `264a15c`, schema 46.
Source roadmap: [bot-memory-roadmap](../../subsystems/bot-memory-roadmap.md).
Related: [M016](016-bot-wake-episodes-and-retention.md),
[M017](017-long-horizon-bot-memory-evaluation.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md).
Research: [2026-11-23 long-running bot memory](../../research/2026-11-23-long-running-bot-memory-and-self-improving-harness.md).
Primary class: capability.

## 1. Objective

Give a long-running bot a durable, versioned memory of **how** to do recurring
work, not only what is true. A playbook records a goal, preconditions, steps,
evidence and a success/failure history. It is written only from verified
experience, scoped to the agent that owns it, retrieved by task similarity, and
admitted only after a replay or an equivalent outcome check. The bot stops
relearning the same workflow and starts improving a reusable procedure.

## 2. Readiness and dependencies

HARD: M016 (bot-wake episodes and retention) and M017 (long-horizon evaluation).

INTERFACE: `memories` kinds, `memory_episodes`, `memory_summary_nodes`,
`agent_memory_bundle`, the agent context builder, `memory_remember` and
`memory_propose`, the M016 retention policy and the M017 replay fixtures.

SOFT: M018 may later add a playbook-retrieval profile key; this plan uses fixed
caps and does not depend on the profile registry.

OPERATIONAL: the store/server/web gates and a replay fixture for each supported
playbook class.

## 3. Inspected current-state evidence

- Memory kinds are `profile`, `preference`, `fact`, `relationship`, `goal`,
  `decision`, `constraint`, `other`
  (`crates/eggui-store/migrations/0044_agent_grants_and_quarantine.sql`). There
  is no procedure or playbook kind.
- `memory_episodes` records what happened for a task, wake or chat; it does not
  record a reusable procedure. M016 adds bot-wake episodes.
- `memory_summary_nodes` is a summary tree, not a procedure store.
- The agent context builder includes only the agent's own folder, ranked
  against the current work, with a bounded episode and node tail. It has no
  separate procedure section.
- `memory_remember` writes an evidence-backed note; for an autonomous main agent
  it is promoted to active, and for a non-root agent it waits in quarantine.
  `memory_propose` queues an owner-applied proposal. Neither has a version,
  steps, a replay or a success/failure history.
- The research supports procedural memory as a first-class type (Voyager,
  Reflexion, ReasoningBank, ACE) and replay admission (Anchor). It does not
  support a shared team playbook or an unverified self-authored procedure.

## 4. Invariants and non-goals

Invariants:

- A playbook belongs to exactly one persistent agent and its folder. An
  ephemeral agent cannot own one. A group is not an owner.
- A playbook is evidence-backed. Its evidence is a stored task result, a
  completed episode, a verified tool result or an owner instruction, never the
  agent's own prose alone.
- A playbook is versioned. A new version supersedes the prior version; the prior
  version stays readable. A retired playbook stays readable. Nothing is deleted.
- A playbook is admitted only after a replay or an equivalent outcome check.
  A candidate that cannot be replayed stays `draft` and is not retrieved.
- A playbook is retrieved in a separate `## Procedures` section, capped at two
  playbooks and 2 KiB, ranked by task similarity. It never displaces the bot's
  own memory or the tail.
- A playbook is not an instruction channel. It is reference data; the current
  owner request and the system/developer instructions win.
- The subject may inspect its own playbooks; the root may read a descendant's
  playbooks read-only for oversight; a sibling or a superior may not. Promotion
  to a parent or the owner is an explicit proposal.
- A playbook cannot grant a tool, a permission, a scope or a network route.
- No shared team playbook and no cross-agent retrieval.

Non-goals:

- A code-execution skill library. A playbook is text and structured steps, not
  executable code.
- A model-authored tool or script.
- A shared team memory.
- Automatic promotion to the owner or another agent.
- Deleting a retired playbook.
- A provider call on the retrieval hot path.

## 5. Expected changes

### Storage (schema 51, additive)

```sql
CREATE TABLE memory_playbooks (
  id TEXT PRIMARY KEY,
  agent_id TEXT NOT NULL REFERENCES agents(id) ON DELETE CASCADE,
  folder_id TEXT NOT NULL REFERENCES folders(id) ON DELETE CASCADE,
  name TEXT NOT NULL CHECK(length(name) BETWEEN 1 AND 120),
  goal TEXT NOT NULL CHECK(length(goal) BETWEEN 1 AND 1000),
  preconditions_json TEXT NOT NULL DEFAULT '[]'
    CHECK(length(preconditions_json) <= 4096),
  steps_json TEXT NOT NULL CHECK(length(steps_json) BETWEEN 2 AND 8192),
  evidence_json TEXT NOT NULL DEFAULT '[]'
    CHECK(length(evidence_json) <= 8192),
  version INTEGER NOT NULL CHECK(version > 0),
  status TEXT NOT NULL CHECK(status IN ('draft','active','retired','superseded')),
  success_count INTEGER NOT NULL DEFAULT 0 CHECK(success_count >= 0),
  failure_count INTEGER NOT NULL DEFAULT 0 CHECK(failure_count >= 0),
  last_verified_at_ms INTEGER,
  superseded_by TEXT REFERENCES memory_playbooks(id) ON DELETE SET NULL,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  UNIQUE(agent_id, name, version)
);
CREATE INDEX memory_playbooks_agent ON memory_playbooks(agent_id, status, updated_at_ms DESC);

CREATE TABLE memory_playbook_runs (
  id TEXT PRIMARY KEY,
  playbook_id TEXT NOT NULL REFERENCES memory_playbooks(id) ON DELETE RESTRICT,
  run_id TEXT REFERENCES runs(id) ON DELETE SET NULL,
  episode_id TEXT REFERENCES memory_episodes(id) ON DELETE SET NULL,
  outcome TEXT NOT NULL CHECK(outcome IN ('success','failure','partial')),
  evidence_json TEXT NOT NULL DEFAULT '[]'
    CHECK(length(evidence_json) <= 8192),
  created_at_ms INTEGER NOT NULL
);
CREATE INDEX memory_playbook_runs_playbook ON memory_playbook_runs(playbook_id, created_at_ms DESC);
```

### Server

- `create_playbook_draft` validates the goal, preconditions, steps and evidence;
  it stores a `draft` and does not retrieve it. The evidence must resolve to a
  stored episode, task result or owner instruction. For a root agent, the
  `folder_id` is the bot's hidden folder, resolved the same way agent memory is.
- `admit_playbook` runs the replay: execute the recorded steps against a stored
  task or an M017 fixture, with and without the candidate, and compare the
  outcome. The first pass is deterministic and model-free; a later pass may add
  a bounded verifier call. A pass marks `active` and sets
  `last_verified_at_ms`; a fail leaves `draft` with the reason.
- `record_playbook_run` appends a success/failure/partial and updates the
  counters. It is idempotent by `(playbook_id, run_id)`.
- `supersede_playbook` creates a new version, marks the old `superseded` and
  links `superseded_by`. `retire_playbook` marks `retired`; both keep the row.
- The agent context builder gains a `## Procedures` section after the memory
  block and before the tail, with at most two active playbooks and 2 KiB,
  ranked by task similarity (name, goal, preconditions, steps against the work
  item and wake reason). The section says procedures are reference data, may be
  stale, and do not override the current request.
- `GET /api/v1/agents/{id}/playbooks` — owner/root read-only oversight.
- `POST /api/v1/agents/{id}/playbooks` — create a draft (owner or the agent's
  own run).
- `POST /api/v1/playbooks/{id}/admit` — replay admission.
- `POST /api/v1/playbooks/{id}/supersede` and `/retire` — owner or the owning
  agent, with the scope rules.
- `POST /api/v1/playbooks/{id}/promote` — an explicit proposal to the parent or
  the owner; no automatic copy.

### Web

- The agent Memory tab gains a **Playbooks** section: name, goal, version,
  status, success/failure, last verified, evidence and the replay result.
- A draft shows "Not yet admitted" and is not presented as usable.
- A retired or superseded playbook is inspectable under a filter.
- The context inspector shows the `## Procedures` section and its bytes.

## 6. Ordered work packages

1. **Schema and store.** Tables, indexes, version/supersede/retire, cascade.
   Tests.
2. **Draft and evidence.** Create a draft from a stored episode/task result;
   reject the agent's own prose. Tests.
3. **Replay admission.** A deterministic replay over a stored task or an M017
   fixture; pass/fail; reason; idempotency. Tests.
4. **Run history.** Record success/failure/partial; counters; idempotency.
   Tests.
5. **Retrieval and context.** Separate `## Procedures` section, 2 playbooks /
   2 KiB, task similarity, no displacement. Tests.
6. **Oversight and promotion.** Root read-only view; sibling/superior refused;
   explicit promotion proposal. Tests.
7. **API and web.** Routes, Playbooks section, draft/admitted/retired states,
   context inspector. Regenerate the client schema/types.
8. **Docs.** `architecture/memory.md`, `architecture/agents.md`, terminology
   for "playbook" and "replay admission".

## 7. Crash, cancel, error and concurrency semantics

A playbook write is a single immediate transaction; a crash leaves the old or
the new version. A replay is a bounded job with a status; a crash leaves
`draft` and the next admission retries. A run record is idempotent by
`(playbook_id, run_id)`. A concurrent supersede of the same playbook is
serialized by a per-playbook lock; the second sees the new version and
revalidates. A retired playbook is not deleted while a run references it; the
foreign key is `RESTRICT`, and retirement changes only the status. Retrieval is read-only and never waits on
a replay.

## 8. Migration and compatibility

Schema 51 is additive. Existing memories, episodes and nodes are unchanged. A
build without playbooks ignores the tables. A rollback returns to no
`## Procedures` section; no memory row is touched. Playbooks are local-only in
the first pass; a later export format may include them with their evidence
references. A playbook never becomes a memory row automatically.

## 9. Focused tests

- A draft created from a stored episode is `draft` and not retrieved.
- A draft created from the agent's own prose alone is refused.
- A replay that improves the outcome admits the playbook; a replay that does not
  leaves it `draft` with a reason.
- A second replay is idempotent and does not duplicate a run.
- A superseding version marks the old `superseded` and keeps it readable.
- A retired playbook is not retrieved but is listed.
- The `## Procedures` section is capped at two playbooks / 2 KiB and never
  displaces the bot's own memory or the tail.
- A sibling or superior cannot read another agent's playbooks; the subject can
  inspect its own and the root can read a descendant's read-only.
- Promotion creates a proposal; no automatic copy.
- No playbook grants a tool, a permission or a network route.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui agents -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui memory -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui memory_eval -- --test-threads=1 --nocapture
npm --prefix web run check
npm --prefix web run build
npm --prefix web test
```

The M017 baseline and the M018 default-parity fixture must be unchanged when no
playbook is active. A browser gate covers the draft/admitted/retired states and
the context inspector.

## 11. Documentation

`architecture/memory.md` gains procedural memory, replay admission, the
`## Procedures` section and the caps. `architecture/agents.md` gains the
per-agent playbook rule and the oversight/promotion rule.
`plans/001-terminology-and-domain-model.md` adds **playbook** (a versioned,
evidence-backed procedure owned by one agent) and **replay admission** (the
outcome check a playbook must pass before it is retrieved).

## 12. Acceptance criteria

1. A playbook is agent-scoped, evidence-backed, versioned and never deleted.
2. A draft is not retrieved until it passes replay admission.
3. The `## Procedures` section is separate, capped and never displaces memory
   or the tail.
4. A sibling or superior cannot read another agent's playbooks; the root can
   read a descendant's read-only.
5. Promotion is an explicit proposal; no automatic copy.
6. A playbook cannot grant a tool, a permission, a scope or a network route.
7. The full store/server/web gates pass; the browser gate covers the states.

## 13. Stop conditions

Stop if a playbook needs executable code, a model-authored tool or a shared
team store. Stop if admission cannot be tied to a stored outcome. Stop if the
`## Procedures` section cannot be capped without shrinking the memory or tail
below its contract. Stop if a playbook can widen a permission or a scope. Do not
auto-admit a draft to make a test pass.

## 14. Closure and handoff

Closure record: `plans/closure/memory/020-status.md` with the replay fixture,
the version/supersede evidence, the retrieval cap, the oversight refusal and the
no-grant proof. Handoff: a later export format may carry playbooks and their
evidence references; a later profile key may tune playbook retrieval, but only
after M018 and a separate plan.
