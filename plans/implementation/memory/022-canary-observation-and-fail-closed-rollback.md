# Memory M022 — Canary observation and fail-closed rollback (corrective)

Status: **ready**. [ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md)
accepted 2026-11-23. Repository baseline `07e4f87`, schema 51. No schema.
Source roadmap: [bot-memory roadmap](../../subsystems/bot-memory-roadmap.md).
Corrective of: [M019](019-self-improving-memory-harness.md).
Related: [M018](018-memory-harness-profiles.md), [M016](016-bot-wake-episodes-and-retention.md).
Research: [2026-11-24 memory line gap review](../../research/2026-11-24-memory-line-gap-review.md).
Primary class: correctness.

## 1. Objective

Make the canary an independent observation of the applied profile instead of a
replay of the shadow gate, and make a failed or impossible rollback fail closed.
A candidate that passes shadow must be able to fail the canary, and an applied
profile must never remain active past its canary deadline without a recorded,
trusted decision.

## 2. Readiness and dependencies

HARD: M019 implemented (the candidate lifecycle, canary window and atomic
settlement exist). M018 implemented (model-keyed profiles and the resolver).

INTERFACE: `runs.memory_snapshot_json`, `bot_wakes`, `memory_episodes`,
`memory_harness_candidates`, `memory_harness_edits`, `memory_harness_runs`,
`bot_memory_profiles`, and the existing `settle_memory_harness_canary` store
transaction.

SOFT: M025 adds maintenance visibility; it can run in parallel.

OPERATIONAL: the server and store suites, a deterministic canary fixture, and a
browser check of the Harness panel's canary row.

## 3. Inspected current-state evidence

- The canary calls `hard_evaluation_report` with the same `EVALUATION_SET` and
  `EVALUATION_SEED` as the shadow gate, so a shadow-passing config passes
  identically (`crates/eggui-server/src/bots/memory_harness_development.rs:206-315`,
  especially `:291-297`).
- `settle_memory_harness_canary` is one immediate transaction that marks the
  profile `reverted`, restores a valid `previous` profile or the default, and
  records the edit (`crates/eggui-store/src/memory_harness_development.rs:237-269`).
- Both settlement call sites discard the result: the model/disable branch at
  `crates/eggui-server/src/bots/memory_harness_development.rs:241-250` and the
  metric branch at `:309-315`.
- The resolver trusts `profile.status == "active"` and never checks an expired,
  unsettled canary (`crates/eggui-server/src/bots/memory_harness.rs:302-378`).
- `runs.memory_snapshot_json` is written per run
  (`crates/eggui-store/src/lib.rs:4393-4430`) and carries the composition
  status, item ids, scores, rendered bytes, owner-context status and
  `own_memory_bytes` (`crates/eggui-server/src/bots/context.rs:1146-1160`).
- `memory_harness_runs.metrics_json` is bounded at 64 KiB; the candidate and
  edit rows already hold `canary_until_ms`, status, `evaluation_context_json`
  and `evidence_json` (migrations `0049` and `0050`).
- The maintenance pass calls `process_canaries` after the development pass
  (`crates/eggui-server/src/bots/mod.rs:34-65`); there is no new scheduler.

## 4. Invariants and non-goals

Invariants:

- The canary is independent of the shadow gate: it uses a distinct evaluation
  set/seed and a production health sample the shadow gate never sees.
- A canary decision is recorded once and is idempotent; a second pass does not
  duplicate a run or an edit decision.
- No provider call, no network, no model judge, no new scheduler.
- A small or missing production sample is `unmeasured`, never a pass and never
  a revert.
- A settlement failure is retried; after the deadline the resolver fails closed
  to a valid `previous` profile or the default.
- The default profile is always available; a failed overlay never blocks memory.
- The canary reads snapshots and counters, never memory content, prompts or
  provider text.
- `MEMORY_RETRIEVAL_VERSION` and the M004 gate are unchanged.

Non-goals:

- A labelled retrieval-quality measurement or a model judge.
- New telemetry storage, a new service, a new queue or a new wake trigger.
- Changing the M018 bounded config space or the shadow gate's hard metrics.
- Auto-applying anything beyond the M018 config space.
- Rewriting or deleting a profile, candidate, edit or memory row.

## 5. Expected changes

### Canary sample

Add a distinct canary evaluation set and seed (for example
`m019-canary-hard-v1` with a different seed and hard-negative distribution)
beside the shadow set. `hard_evaluation_report` takes the set/seed as a
parameter; the shadow gate keeps `m019-heldout-hard-v1`. The canary report
records both set ids, the seed and the case count. The canary set is never used
to select a candidate.

### Production health sample

Add one bounded, read-only store query, for example
`bot_memory_canary_samples(bot_id, from_ms, to_ms, limit)`. It returns, per
completed bot run in the window, the run id, `created_at_ms`, whether a memory
snapshot exists, the snapshot status, item count, `rendered_bytes`,
`own_memory_bytes`, owner-context status and truncation. It joins `runs` to the
bot through `runs.agent_id -> agents.bot_id` and the bot's root conversation,
and is capped at 200 rows. It reads `memory_snapshot_json` only.

Compute in the server, for the canary window and the equal-length pre-apply
baseline window:

| Signal | Definition | Regression trigger |
|---|---|---|
| `snapshot_present_rate` | runs with a snapshot / completed runs | falls by more than 10 points |
| `memory_omitted_rate` | snapshot status not `ok` / snapshots | rises by more than 10 points |
| `zero_item_rate` | `ok` snapshots with no bot items / `ok` snapshots | rises by more than 10 points |
| `owner_context_failure_rate` | owner status `unavailable` / snapshots with the channel enabled | rises by more than 5 points |
| `truncated_rate` | snapshots with any truncated section / snapshots | rises by more than 5 points |
| `mean_rendered_bytes` | mean of `rendered_bytes` | falls by more than 25% |

The thresholds are named constants with a rationale in the code and the docs;
they are not tuned per bot. A window with fewer than 20 snapshots is
`unmeasured`; the canary extends once by the same window, then settles
`kept` with `canary_result = "unmeasured"` rather than reverting on noise. The
sample and both windows are stored in the canary run's `metrics_json` and the
edit's `evidence_json`, both bounded.

### Settlement and fail-closed

- Handle the `settle_memory_harness_canary` result at both call sites:
  `Ok(true)` is settled, `Ok(false)` is already settled or not applicable,
  and `Err` writes a bounded `settlement_pending` marker into the edit's
  `evaluation_context_json` and returns.
- The next maintenance pass retries the settlement from the stored candidate
  state. After three failed passes or 48 hours past `canary_until_ms`, call the
  same atomic settlement with `regressed = true` and an explicit reason.
- Add a resolver fallback `canary_unsettled`: if the active profile's
  `canary_until_ms` is at or before now and the applied candidate is still
  `applied`, resolve to a valid `previous` profile for the same model key,
  else the default. The fallback is read-only and is recorded in the resolved
  settings and the run snapshot. It does not rewrite rows; the next successful
  settlement clears it.

### Server and web

- `process_canaries` computes the fixture report and the production sample,
  records both in the canary run, and passes a single `regressed` decision to
  the settlement.
- The Harness panel shows the canary sample size, the observed and baseline
  rates, the decision and the `unmeasured` reason. The existing decision log
  renders the stored context; no new route is required.
- The manual rollback route is unchanged.

### Documentation

`architecture/memory.md` states that the canary is an independent fixture plus
a production health sample, that it is not a labelled recall measurement, and
that a settlement failure resolves to the previous profile or the default.

## 6. Ordered work packages

1. **Independent fixture.** Parameterise the evaluation set/seed; add the canary
   set; test that a shadow-passing config can fail the canary set.
2. **Production sample.** Add the bounded store query and the six signals; test
   the empty, small and full windows.
3. **Decision.** Combine the fixture and sample into one `regressed` value with
   named thresholds and the `unmeasured` path.
4. **Settlement.** Handle all three results, add the retry marker and the
   deadline escalation.
5. **Resolver.** Add `canary_unsettled` and the read-only fallback.
6. **Web and docs.** Canary row, reasons, architecture note.
7. **Evidence.** Record the canary sample, a revert, an `unmeasured` window and
   an injected settlement failure.

## 7. Crash, cancel, error and concurrency semantics

The maintenance pass is the only writer and holds the existing per-bot claim, so
two passes cannot settle the same candidate concurrently. The settlement is one
immediate transaction; a crash leaves either the applied state with its pending
marker or the settled state, never a partial profile swap. A failed production
query yields `unmeasured`, not a revert. A failed settlement is retried; the
resolver's fallback is a read and cannot corrupt state. A model change or disable
during the window keeps the existing immediate revert path.

## 8. Migration and compatibility

Correction (recorded 2026-11-24 at closure): this milestone did add one
migration, `0053_canary_unmeasured_outcome.sql`, because the pre-existing
`memory_harness_edits.canary_result` constraint from `0050` allowed only
`pending`, `passed` and `regressed`. The `unmeasured` outcome this plan
requires in section 5 was therefore unsatisfiable against the M019 schema. The
migration rebuilds the table with the same columns and constraints plus
`unmeasured`, and every existing row keeps its value.

No other product schema and no other migration. Existing candidates, edits, runs and
profiles remain readable. A candidate applied before this plan has no production
sample; its canary is evaluated on the independent fixture only and recorded as
such. A rollback remains available. An older client ignores the new canary
fields.

## 9. Focused tests

- A config that passes the shadow set fails the canary set and is reverted.
- A production window with a higher omitted rate reverts; an equal window does
  not.
- A window with fewer than 20 snapshots is `unmeasured` and does not revert.
- A store error on settlement is retried; after the deadline the resolver
  returns the previous profile and records `canary_unsettled`.
- A model change and a disable still revert immediately.
- Two maintenance passes settle once; the second is a no-op.
- The sample query never reads prompt text or memory content.
- The canary makes no provider call and writes no memory row.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-core -- --test-threads=1
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui memory_harness -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui bots::memory -- --test-threads=1
cargo clippy --offline -p eggui-store -p eggui-server --all-targets -- -D warnings
npm --prefix web run check
npm --prefix web run build
npm --prefix web run test
```

The browser gate covers the canary row with a passed, a reverted and an
`unmeasured` window.

## 11. Documentation

`architecture/memory.md` gains the canary observation and fail-closed rules.
`plans/subsystems/bot-memory-roadmap.md` records the corrective plan and the
closure dependency. No terminology change beyond "canary sample".

## 12. Acceptance criteria

1. A shadow-passing candidate can fail the canary and is reverted.
2. A production health regression is detected from existing snapshots with a
   documented threshold and a minimum sample.
3. A small sample is `unmeasured`, never a pass or a revert.
4. A settlement failure is retried and cannot leave an unverified active
   profile past the deadline; the resolver fails closed.
5. The decision is recorded once, idempotently, with the sample and the reason.
6. No provider call, network, new scheduler, new table, memory-content read or
   memory-row write.
7. The full store/server/web gates pass.

## 13. Stop conditions

Stop if the production sample needs a new table, a provider call or a model
judge. Stop if the canary thresholds cannot be justified without labels; keep
the signal `unmeasured` instead. Stop if the resolver fallback would hide a
valid active profile or rewrite a row. Do not lower the shadow gate to make the
canary pass.

## 14. Closure and handoff

Closure record: `plans/closure/memory/022-status.md` with the independent
fixture evidence, the production sample windows, a reverted candidate, an
`unmeasured` candidate, an injected settlement failure and the resolver
fallback. Handoff: M019 can close after this plan; M025 surfaces the maintenance
outcome that the canary report cites.
