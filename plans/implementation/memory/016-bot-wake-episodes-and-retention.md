# Memory M016 — Bot-wake episodes, quotas and retention

Status: **ready**. [ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md)
accepted 2026-11-23. Repository baseline `264a15c`, schema 46.
Source roadmap: [bot-memory-roadmap](../../subsystems/bot-memory-roadmap.md).
Related: [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md),
[M015](015-owner-context-and-bot-memory-primacy.md).
Research: [2026-11-23 long-running bot memory](../../research/2026-11-23-long-running-bot-memory-and-self-improving-harness.md).
Primary class: capability and quality.

## 1. Objective

Give a bot a durable, bounded record of its own autonomous work, and bound the
growth of its memory over months. A completed bot wake writes one deterministic
episode. A maintenance pass rolls daily episodes into a summary node and demotes
older rows to cold. A per-bot policy caps items, episodes, nodes and bytes.
Over-quota triggers consolidation and demotion, never deletion. The bot's
context still carries only hot and warm material.

## 2. Readiness and dependencies

HARD: ADR-0031 accepted.

INTERFACE: `memory_episodes` and `memory_summary_nodes` (schema 43),
`finish_bot_wake`, the five-minute bot maintenance pass, the 180-day memory
eligibility rule, and the bot context builder. M015 may run in parallel; the
episode writer does not depend on the two-section split.

SOFT: M017 consumes the episodes for the long-horizon benchmark.

OPERATIONAL: store and server tests; a restart test for the maintenance pass; a
browser gate for the episode and retention views.

## 3. Inspected current-state evidence

- `finish_bot_wake` updates `bot_wakes` and writes no episode
  (`crates/eggui-store/src/lib.rs:7041`).
- `insert_wake_episode` reads `agent_wakes`, not `bot_wakes`, and is called only
  from `finish_agent_wake` (`crates/eggui-store/src/agent_memory.rs:373`,
  `crates/eggui-store/src/agents.rs:1379`).
- `memory_episodes` already has `agent_id`, `scope`, `folder_id`,
  `conversation_id`, `source` (including `wake`), title, summary, timestamps and
  a 4 KiB summary check (`crates/eggui-store/migrations/0043_agent_memory.sql`).
  A bot root is an agent, so a bot-wake episode fits the existing table.
- `memory_episodes` and `memory_summary_nodes` have no retention class, no
  quota and no prune path. `memory_embeddings` has delete triggers, but nothing
  deletes an episode in normal operation.
- Memory M013's 180-day rule applies only to `memories`; episodes and nodes are
  not covered (`plans/closure/memory/013-status.md`).
- The five-minute bot pass owns lease reclamation, compaction and the dream due
  check; it is the natural place for a quota and rollup pass
  (`architecture/bots.md`, "Wake leases and threshold dreaming").

## 4. Invariants and non-goals

Invariants:

- One completed `bot_wakes` row writes at most one episode, keyed by the wake
  id. A replay, retry or restart does not duplicate it.
- A failed, cancelled, skipped or interrupted wake writes no completed episode.
- The episode is written in the same transaction as the wake's terminal state.
- The episode belongs to the bot's root agent and the bot's hidden folder. It
  never belongs to another bot or a project.
- The episode summary is capped at 4 KiB and carries the trigger, reason,
  outcome, tool labels and token cost.
- Quotas and retention demote; they never delete, re-scope or rewrite a row.
- A cold row is excluded from ordinary bot context but remains visible to the
  owner, the manager, export and a history query.
- Pinned, profile, owner-edited and sensitive memories are never demoted by
  this pass. An episode or summary node referenced by an active playbook is
  never demoted.
- The global pause, conversation memory flag and folder `off` still omit the
  memory block. The quota pass may still run; it writes no user-visible memory.
- No retrieval-version change; no embedding; no provider call in the writer.

Non-goals:

- Deleting old episodes, nodes or memories.
- A new memory scope or a shared team memory.
- A model call to summarize a wake.
- A new scheduler or a new wake trigger.
- Changing the 180-day memory eligibility rule.
- Exporting harness profiles or evaluation runs (M018/M019 own that boundary).

## 5. Expected changes

### Storage (schema 48, additive)

```sql
CREATE TABLE bot_memory_policy (
  bot_id TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
  quota_items INTEGER NOT NULL DEFAULT 5000 CHECK(quota_items > 0),
  quota_episodes INTEGER NOT NULL DEFAULT 20000 CHECK(quota_episodes > 0),
  quota_nodes INTEGER NOT NULL DEFAULT 2000 CHECK(quota_nodes > 0),
  quota_bytes INTEGER NOT NULL DEFAULT 52428800 CHECK(quota_bytes > 0),
  warm_episode_days INTEGER NOT NULL DEFAULT 90 CHECK(warm_episode_days > 0),
  cold_episode_days INTEGER NOT NULL DEFAULT 365 CHECK(cold_episode_days >= warm_episode_days),
  updated_at_ms INTEGER NOT NULL
);

ALTER TABLE memory_episodes ADD COLUMN retention_class TEXT NOT NULL DEFAULT 'warm'
  CHECK(retention_class IN ('hot','warm','cold','archive'));
ALTER TABLE memory_summary_nodes ADD COLUMN retention_class TEXT NOT NULL DEFAULT 'warm'
  CHECK(retention_class IN ('hot','warm','cold','archive'));

CREATE INDEX memory_episodes_folder_time
  ON memory_episodes(folder_id, ended_at_ms DESC);
CREATE INDEX memory_summary_folder_level
  ON memory_summary_nodes(folder_id, level, updated_at_ms DESC);
```

A row for every existing bot is inserted with the defaults, or the store treats
a missing row as the defaults. The quota values are proposed defaults, not
measured constants; the plan must record the chosen values and the reason.

### Server

- `insert_bot_wake_episode(transaction, bot_wake_id, now)` reads the completed
  wake, the bot's root agent and folder, and inserts one episode with the key
  `episode:{root_agent_id}:wake:{bot_wake_id}`. It is called from
  `finish_bot_wake` only when the new state is `completed`.
- The episode body is deterministic: `Wake completed. Trigger: <trigger>.
  Reason: <reason>. Outcome: <state>. Tools: <labels>. Tokens: <n>.` Each field
  is bounded; the summary is capped at 4 KiB. No model call.
- A rollup pass runs on the five-minute bot maintenance pass. It groups
  completed episodes by local day and bot; when a day has more than
  `EPISODE_ROLLUP_THRESHOLD` episodes, it writes one level-1 summary node
  `Daily wake rollup: <date>` and demotes the day's individual episodes to
  `cold` after `warm_episode_days`. The rollup is idempotent by
  `(agent_id, level, title, version)`.
- A quota pass counts items, episodes, nodes and bytes per bot folder. Over
  quota: run the existing consolidation for memories; demote the oldest
  non-protected episodes and nodes to `cold`; if still over, record a
  `memory_quota_exceeded` diagnostic and stop. It never deletes.
- The bot context reads only `retention_class IN ('hot','warm')` episodes and
  nodes. The manager, export and a history query read all classes.
- `GET /api/v1/bots/{id}/memory` (or the existing bot memory route) returns the
  policy, counts by class, the last rollup and the last quota outcome.
- `PATCH /api/v1/bots/{id}` accepts the quota and retention fields with bounded
  ranges.

### Web

- The bot Memory tab gains an "Episodes" list with a class filter and a
  "Retention" section showing the policy, current counts and the last rollup.
- The context inspector shows the episode/summary tail and the class it came
  from.
- A cold row is visibly labelled and remains inspectable; no destructive action
  is offered.

## 6. Ordered work packages

1. **Policy table and defaults.** Migration, store read/write, missing-row
   fallback, PATCH validation. Tests.
2. **Bot-wake episode writer.** Transactional insert in `finish_bot_wake`,
   idempotency key, 4 KiB cap, failed/cancelled/skipped exclusion. Tests.
3. **Retention classes.** Add the column, default `warm`, context filter,
   manager/export bypass. Tests.
4. **Rollup.** Daily grouping, level-1 node, idempotency, demotion. Tests.
5. **Quota pass.** Counts, consolidation hook, demotion order, protected rows,
   `memory_quota_exceeded` diagnostic. Tests.
6. **API and web.** Policy route, counts, episode list, retention section,
   context inspector. Regenerate the client schema/types.
7. **Docs.** `architecture/memory.md`, `architecture/bots.md`, terminology for
   "bot wake episode" and "retention class".

## 7. Crash, cancel, error and concurrency semantics

The episode insert is in the wake's terminal transaction. A crash leaves either
the old wake state with no episode or the new state with one episode; the
idempotency key makes a retry safe. The rollup and quota pass take the existing
per-bot maintenance lock; a concurrent pass exits without writing. A quota
failure is recorded and does not fail the wake, the dream or chat. A cold row is
excluded from context but still visible to the owner, the manager and export. No process holds a
transaction across a provider call.

## 8. Migration and compatibility

Schema 48 is additive. Existing episodes and nodes default to `warm`, so the
first context after upgrade still sees them. A missing `bot_memory_policy` row
uses the defaults. No table rebuild. A rollback ignores the new columns and
reads all episodes as before; no row was deleted. Export/import: episodes and
nodes already travel in formats 9–10; the retention class travels as an additive
field in the next format, and an older import defaults to `warm`.

## 9. Focused tests

- A completed bot wake writes one episode with the trigger, reason, outcome,
  tool labels and cost; a second call with the same wake id writes none.
- A failed, cancelled, skipped or interrupted wake writes no episode.
- The episode's `agent_id` is the root agent and `folder_id` is the bot folder.
- Another bot's episode is not visible in this bot's context.
- A daily rollup with more than the threshold episodes writes one node and is
  idempotent.
- A quota overrun demotes the oldest unprotected episodes/nodes to `cold` and
  never deletes a row; a playbook-referenced episode and a pinned memory are not
  demoted.
- A cold episode is absent from the context and present in the manager and
  export.
- A restart during the rollup leaves either the old or the new node, never a
  partial one.
- The 180-day memory rule is unchanged.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui bots::wakes -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui memory -- --test-threads=1
npm --prefix web run check
npm --prefix web run build
npm --prefix web test
```

The browser gate covers the episode list, the class filter, the retention
section and the context inspector with a cold row present.

## 11. Documentation

`architecture/memory.md` gains bot-wake episodes, retention classes, quotas and
the rollup. `architecture/bots.md` replaces "the bot's own history is not
episodic" with the writer and the rollup. `plans/001-terminology-and-domain-model.md`
adds **bot wake episode** (a deterministic, bounded record of one completed bot
wake) and **retention class** (hot/warm/cold/archive; a retrieval eligibility
label, not a deletion state).

## 12. Acceptance criteria

1. Every completed bot wake has exactly one episode; no other terminal state
   writes one.
2. Episodes and nodes carry a retention class; ordinary context reads hot/warm
   only; the manager and export read all classes.
3. The rollup is idempotent and bounded.
4. Over-quota demotes without deleting; protected rows are never demoted.
5. The policy is per bot, bounded and visible; a missing row uses defaults.
6. A crash or restart does not duplicate an episode or leave a partial rollup.
7. The full store/server/web gates pass; the browser gate covers the new views.

## 13. Stop conditions

Stop if the writer needs a model call, a new wake trigger, a new scheduler or a
delete. Stop if the quota pass cannot bound growth without touching protected
rows. Stop if the episode insert cannot be made transactional with the wake
finish. Do not lower the 180-day memory rule to make a quota test pass.

## 14. Closure and handoff

Closure record: `plans/closure/memory/016-status.md`. It must show the writer,
the rollup, the quota demotion, the no-deletion invariant and the restart test.
Handoff: M017 consumes the episode stream for the long-horizon benchmark; M020
may attach a playbook to an episode or a task result.
