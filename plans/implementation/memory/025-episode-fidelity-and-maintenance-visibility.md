# Memory M025 — Episode fidelity and maintenance visibility (corrective)

Status: **ready**. [ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md)
accepted 2026-11-23. Repository baseline `07e4f87`, schema 51. Schema 52
(additive).
Source roadmap: [bot-memory roadmap](../../subsystems/bot-memory-roadmap.md).
Corrective of: [M016](016-bot-wake-episodes-and-retention.md).
Related: [M012](../bots/012-continuity-durability-and-wake-recall.md),
[M024](024-client-contract-coverage-for-bot-memory.md).
Research: [2026-11-24 memory line gap review](../../research/2026-11-24-memory-line-gap-review.md).
Primary class: quality and observability.

## 1. Objective

Give a completed wake episode the tool labels M016 requires, and make the last
rollup and quota outcome visible to the owner. Add the quota/retention form the
API already supports. Nothing is deleted, re-scoped or rewritten.

## 2. Readiness and dependencies

HARD: M016 implemented (episodes, retention classes, rollup, quota pass).

INTERFACE: `runs` and `run_events` (`tool_activity` labels),
`bot_wakes.run_id`, `memory_episodes`, `bot_memory_policy`,
`BotMemoryMaintenanceOutcome`, and the policy route.

SOFT: M024 types the policy response; if M024 has not landed, this plan adds the
DTO for `last_maintenance` in the same pass.

OPERATIONAL: the store suite, migration replay, the server memory tests and the
Memory panel browser check.

## 3. Inspected current-state evidence

- `insert_bot_wake_episode` writes a deterministic summary with the literal
  `Tools: not recorded.` (`crates/eggui-store/src/agent_memory.rs:573-645`),
  although the wake's `run_id` is available in the same row.
- The store already extracts up to three distinct `tool_activity` labels for a
  set of runs: `bot_wake_tool_labels`
  (`crates/eggui-store/src/lib.rs:6656-6690`). The wake brief's outcomes section
  uses it.
- `run_events.event_json` stores `{"event":{"type":"tool_activity","label":...}}`
  and JSON1 extracts it (`crates/eggui-store/src/lib.rs:6673`).
- `BotMemoryMaintenanceOutcome` carries `items`, `episodes`, `nodes`,
  `bytes`, `rollups`, `demoted_episodes`, `demoted_nodes` and
  `quota_exceeded` (`crates/eggui-store/src/bot_memory_maintenance.rs:30-43`).
- The maintenance pass calls the store and discards the outcome
  (`crates/eggui-server/src/bots/mod.rs:55-65`).
- `GET /api/v1/bots/{id}/memory-policy` returns the policy only
  (`crates/eggui-server/src/bots/mod.rs:1010-1024`); the panel shows quotas and
  episodes but no last run (`web/src/lib/components/bots/BotMemoryPanel.svelte:238-280`).
- Quota edits exist only through PATCH with bounds
  (`crates/eggui-server/src/bots/mod.rs:1041-1095`); the web has no form.
- The schema-39 downgrade fixture drops every new table before replay
  (`crates/eggui-store/src/agents.rs:1859`); a new table must be added there.

## 4. Invariants and non-goals

Invariants:

- A completed wake writes at most one episode, keyed by the wake id, in the
  terminal transaction.
- The episode summary is deterministic, capped at 4 KiB, and carries the
  trigger, reason, outcome, tool labels and token cost.
- Tool labels are server-written display strings, deduplicated, at most three,
  never model text; a missing or failed query yields `Tools: not recorded.`,
  never a failed wake.
- The maintenance outcome is one idempotent row per bot, written in the same
  transaction as the pass; a failed pass writes no outcome.
- The policy response remains bounded; no memory content is exposed.
- Quotas and retention still demote, never delete; the form accepts only the
  PATCH bounds.
- No retrieval-version change and no provider call.

Non-goals:

- Deleting episodes, nodes or memories.
- A new scheduler, a new maintenance trigger or a new retention class.
- Persisting the full per-run episode history beyond the last outcome.
- Changing the 180-day rule or the M004 gate.

## 5. Expected changes

### Schema 52 (additive)

`crates/eggui-store/migrations/0052_bot_memory_maintenance_visibility.sql`:

```sql
CREATE TABLE bot_memory_maintenance (
  bot_id TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
  ran_at_ms INTEGER NOT NULL,
  items INTEGER NOT NULL DEFAULT 0,
  episodes INTEGER NOT NULL DEFAULT 0,
  nodes INTEGER NOT NULL DEFAULT 0,
  bytes INTEGER NOT NULL DEFAULT 0,
  rollups INTEGER NOT NULL DEFAULT 0,
  demoted_episodes INTEGER NOT NULL DEFAULT 0,
  demoted_nodes INTEGER NOT NULL DEFAULT 0,
  quota_exceeded INTEGER NOT NULL DEFAULT 0 CHECK(quota_exceeded IN (0,1)),
  updated_at_ms INTEGER NOT NULL
);
PRAGMA user_version=52;
```

The table holds the last pass only. It is upserted inside
`run_bot_memory_maintenance` before `commit`; a crash or rollback writes
nothing. Add the table to the schema-39 downgrade fixture.

### Episode labels

Add a transaction-scoped helper in `agent_memory.rs` that runs the same bounded
query as `bot_wake_tool_labels` for one `run_id`:

```sql
SELECT json_extract(event_json,'$.event.label') FROM run_events
WHERE run_id=?1 AND json_extract(event_json,'$.event.type')='tool_activity'
ORDER BY sequence
```

Trim, drop empty and duplicate labels, take at most three, join with `", "`,
cap the joined text at 120 bytes. Render:

- labels present: `Tools: web search, workspace read.`
- none: `Tools: none recorded.`
- query error: `Tools: not recorded.` (the episode still writes).

### Server and web

- `run_bot_memory_maintenance` upserts the outcome before commit.
- Add a `BotMemoryMaintenance` DTO (or extend the M024 policy DTO) and return
  `last_maintenance` from `GET /api/v1/bots/{id}/memory-policy`. A missing row
  is `null` and renders "No maintenance pass yet."
- The Memory panel shows the last run time, rollups, demoted episodes/nodes and
  whether the quota was exceeded, with the eligible bytes.
- Add a quota/retention form with the six PATCH fields, inline validation for
  the same bounds, a save action and an error state that keeps the previous
  values. The form uses the typed `patchBotMemoryPolicy` call.
- The episode list shows the tool labels already present in the summary; no new
  field is needed.

### Documentation

`architecture/memory.md` updates the episode body and states that the last
maintenance outcome is stored per bot and shown in the panel.

## 6. Ordered work packages

1. **Schema.** Add the table and the downgrade-fixture drop; test migration
   replay and schema 52.
2. **Labels.** Add the helper and the episode body; test labels, none, cap and a
   failed query.
3. **Outcome.** Upsert in the maintenance transaction; test idempotency and a
   rolled-back pass.
4. **Route and DTO.** Return `last_maintenance`; extend M024's DTO or add one.
5. **Web.** Last-run block, quota form, error and empty states.
6. **Docs and evidence.** Architecture note and closure evidence.

## 7. Crash, cancel, error and concurrency semantics

The episode and the wake terminal state share one transaction; a crash writes
neither. The maintenance outcome shares the pass transaction; a concurrent pass
serializes on the existing immediate transaction and the last writer wins. The
label query is read-only and bounded; a failure degrades to `not recorded`.
The form is a normal PATCH; a failed save leaves the stored values unchanged.

## 8. Migration and compatibility

Schema 52 is additive. Existing episodes and policies are unchanged. An older
import without the table still opens; the policy response returns `null` for
`last_maintenance`. The schema-39 downgrade fixture must drop
`bot_memory_maintenance` before replay. No export format change is required;
the table is local operational state.

## 9. Focused tests

- A completed wake with `tool_activity` labels renders up to three, deduped.
- A wake with no tool activity renders `Tools: none recorded.`
- A label query failure renders `Tools: not recorded.` and still writes the
  episode.
- The episode summary stays within 4 KiB.
- A maintenance pass upserts the outcome; a second pass updates it; a failed
  pass writes nothing.
- `GET /memory-policy` returns `last_maintenance` and `null` before the first
  pass.
- The form rejects zero, negative and over-bound values and keeps the old values
  on a server error.
- Migration replay from schema 39 succeeds.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-core -- --test-threads=1
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui memory -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui client_api_contract -- --test-threads=1
cargo clippy --offline -p eggui-store -p eggui-server --all-targets -- -D warnings
npm --prefix web run check
npm --prefix web run build
npm --prefix web run test
```

The browser gate covers the last-run block and a quota edit round-trip.

## 11. Documentation

`architecture/memory.md` episode and retention sections; the registry and
roadmap record schema 52.

## 12. Acceptance criteria

1. A completed wake episode carries the trigger, reason, outcome, bounded tool
   labels and token cost.
2. A missing label source degrades truthfully and never fails the wake.
3. The last maintenance outcome is persisted once per bot and visible.
4. The quota form edits the same bounded fields as the PATCH route.
5. No deletion, re-scoping or rewrite; no provider call.
6. Schema 52 applies, replays and drops cleanly; the full gates pass.

## 13. Stop conditions

Stop if labels cannot be read inside the terminal transaction without a new
dependency or a second write. Stop if the outcome cannot share the pass
transaction. Stop if schema 52 would rewrite an existing row or require a
retrieval change.

## 14. Closure and handoff

Closure record: `plans/closure/memory/025-status.md` with a labelled episode, a
no-label episode, the last-run block, a quota edit and the migration replay.
Handoff: M022's canary report can cite the maintenance outcome; M019 closure can
use the visible last run.
