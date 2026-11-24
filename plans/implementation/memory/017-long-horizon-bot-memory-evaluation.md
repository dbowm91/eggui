# Memory M017 — Long-horizon bot memory evaluation

Status: **ready**. [ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md)
accepted 2026-11-23. Repository baseline `264a15c`, schema 46.
Source roadmap: [bot-memory-roadmap](../../subsystems/bot-memory-roadmap.md).
Related: [M010](010-bot-memory-evaluation-at-scale.md),
[M013](013-active-set-retirement.md), [M015](015-owner-context-and-bot-memory-primacy.md),
[M016](016-bot-wake-episodes-and-retention.md).
Research: [2026-11-23 long-running bot memory](../../research/2026-11-23-long-running-bot-memory-and-self-improving-harness.md).
Primary class: quality.

## 1. Objective

Measure whether a bot's memory still helps after months of autonomous work, not
only whether a single retrieval query finds a planted fact. Build a
deterministic 90-day, 1,000-wake simulation that uses the production
composition, retrieval, extraction, consolidation and retention paths, with a
fake clock and no provider call. Record a baseline before any harness tuning.

## 2. Readiness and dependencies

HARD: ADR-0031 accepted.

INTERFACE: `build_bot_context`, `bot_memory_policy`,
`retrieve_memories_with_policy_parts`, `finish_bot_wake`, the dream and
consolidation jobs, the M015 two-channel composition and the M016 episode and
retention model. The harness can start against the M015/M016 contracts before
both are implemented; the metrics that need episodes are marked optional until
M016 lands.

SOFT: M018 cannot start without the baseline this plan records.

OPERATIONAL: a CI-sized Standard run and an opt-in Long run; no network, no
provider, no live data directory.

## 3. Inspected current-state evidence

- `memory_eval.rs` has a Standard corpus of 163 scenarios / 612 items and a
  Large corpus of 317 scenarios / 4,436 items. It measures recall@5/10, MRR,
  paraphrase recall, per-ability slices and a four-probe bot slice
  (`architecture/memory.md`, "Evaluation").
- The Large corpus measured `paraphrase_recall@5 = 0.864` and
  `paraphrase_miss_rate = 0.091`; the M004 gate remains unauthorized.
- The bot slice queries with a wake's `<trigger>: <reason>` hint and asserts a
  wake brief is never a memory. It is a retrieval probe, not a multi-day
  simulation.
- The realistic loader is opt-in and reads an owner-supplied LongMemEval or
  LoCoMo file; it skips without one and is not a deterministic CI gate.
- Bot composition already has a 68/96 KiB budget, a summary, continuity, wake
  outcomes, a tail and a memory block. The harness must measure those sections,
  not only the memory block.
- `finish_bot_wake` currently writes no episode; M016 adds it. Until then, the
  harness can synthesize the episode stream from the fixture and record that the
  writer is not yet exercised.

## 4. Invariants and non-goals

Invariants:

- The harness is deterministic: a fixed seed, a fake clock, a fixed fixture
  order and no provider call. Two runs on the same build produce the same
  metrics.
- It uses the production composition and retrieval functions, not a copy of the
  scoring logic.
- It writes only to a temporary store, never to the live data directory.
- It records `MEMORY_RETRIEVAL_VERSION`, the profile (or default), the corpus
  seed and the build commit with every result.
- Cross-bot, cross-project and cross-agent leakage must be zero. A non-zero
  leak fails the run, not a warning.
- The M004 gate and the retrieval version are not changed by this plan.
- A metric that cannot be computed without a provider is marked unmeasured, not
  estimated.

Non-goals:

- A live provider extraction-quality measurement.
- A benchmark of the model's answer quality beyond the deterministic fixture.
- A new product schema or a new memory table.
- Changing the rank weights, the block budget or the 180-day rule.
- A public dataset download or a vendored corpus.
- Authorizing M014 or hybrid retrieval.

## 5. Expected changes

### Harness

Add a `LongHorizon` scenario family to `memory_eval.rs` (or a sibling module
behind the same test binary). It has:

- **A cast.** Two bots, one lead, one persistent subagent and one ephemeral
  subagent. Each has its own folder where the contract says so.
- **A timeline.** 90 simulated days, at least 1,000 bot wakes and 200 owner
  turns. The clock advances in minutes; the scheduler's due checks are called
  directly, not slept.
- **Events.** Goal creation, progress, completion and abandonment; repeated
  failures and recovery; owner corrections; contradictions; stale facts;
  interrupted runs; a compaction; a dream; a consolidation; a quota demotion.
- **Probes.** At fixed checkpoints, a question with a known answer, a temporal
  question, a contradiction question, an abstention question and a
  cross-bot/lead isolation probe.

The runner calls the production composition and retrieval, then records the
sections and the selected items. It does not call a provider. A synthetic
"outcome" is a deterministic label attached to each wake; it is not a model
judgement.

### Metrics

| Metric | Definition |
|---|---|
| `recall@5`, `recall@10`, `mrr@10` | The target item is in the top k, or its reciprocal rank. |
| `stale_hit_rate` | A superseded or expired fact is used for a current question. |
| `contradiction_resolution` | The current fact wins over the older one when both are eligible. |
| `abstention` | No eligible item is injected when the question has no answer. |
| `context_bytes` | The composed prompt's sections and total, per profile. |
| `p95_latency_ms` | Retrieval and composition latency on the fixture. |
| `growth` | Items, episodes, nodes and bytes per bot at each checkpoint. |
| `duplicate_rate` | Near-duplicate active items after consolidation. |
| `review_load` | Proposals, quarantines and owner decisions per simulated week. |
| `leakage` | Any item from another bot, project, agent or the owner channel in the wrong section. Must be zero. |

### Reports

A printed block and a JSON artifact with the corpus seed, commit, profile,
retrieval version, per-slice `n`, metric values and the wall-clock time. The
Standard run must finish inside the CI budget (target: under 60 seconds on the
development machine); the Long run is opt-in and records its own time.

## 6. Ordered work packages

1. **Scenario schema and seed.** Define the cast, timeline, events and probes;
   make the generator deterministic. Test that two generations are identical.
2. **Runner.** Drive the fake clock, the wake lifecycle and the production
   composition/retrieval. Test a small 7-day run.
3. **Metrics.** Implement the table above; test each metric on a hand-built
   fixture with a known answer.
4. **Isolation probes.** Two bots, a lead and a persistent subagent; assert zero
   leakage and that the ephemeral agent has no memory.
5. **Report artifact.** JSON and a readable block; record the build and profile.
6. **Baseline.** Run the Standard corpus on the current default profile and
   record the numbers before any tuning. Do not change weights to improve them.
7. **Docs.** Add the harness to `architecture/memory.md` and the memory
   roadmap; state what it does not measure.

## 7. Crash, cancel, error and concurrency semantics

The harness is a test, not a service. It uses a temporary directory and drops
it at the end. A failed run leaves no live row. There is no provider call, no
network, no scheduler thread and no wall-clock sleep. A panic fails the test.
The fake clock is monotonic; a scenario that needs a real timeout is out of
scope.

## 8. Migration and compatibility

No product schema and no migration. The harness is test-only and does not change
the live database. A build that lacks M016 still runs the retrieval slices and
marks the episode metrics `unmeasured`. The artifact is local test output, not
an export.

## 9. Focused tests

- The same seed produces the same scenario and the same metrics twice.
- A planted fact is recalled at the expected checkpoint.
- A superseded fact is not used for a current question; a temporal question may
  return it with a historical label.
- A contradiction resolves to the current fact.
- An unanswerable question injects no fabricated item.
- A second bot's and a lead's memory never appear in the first bot's context.
- An ephemeral subagent has no memory block.
- The Standard run finishes inside the CI budget; the Long run is ignored by
  default.
- The artifact records the retrieval version and the profile.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-server --bin eggui memory_eval -- --test-threads=1 --nocapture
cargo test --offline -p eggui-server --bin eggui long_horizon -- --test-threads=1 --nocapture
cargo test --offline -p eggui-store -- --test-threads=1
```

The Standard `memory_eval` numbers must be unchanged by the new harness. If the
new harness changes them, it is sharing mutable state with the old corpus and
the plan stops.

## 11. Documentation

`architecture/memory.md` gains a "Long-horizon bot evaluation" subsection with
the cast, timeline, metrics, CI budget and the explicit unmeasured items.
`plans/subsystems/bot-memory-roadmap.md` records the baseline. The M004 gate
text is unchanged.

## 12. Acceptance criteria

1. A deterministic 90-day, 1,000-wake run exists and uses the production
   composition/retrieval paths.
2. The metrics table is reported per slice with `n`, seed, commit, profile and
   retrieval version.
3. Leakage is zero; an ephemeral agent has no memory.
4. The Standard run fits the CI budget; the Long run is opt-in.
5. A baseline is recorded before any harness tuning.
6. The existing Standard and Large `memory_eval` numbers are unchanged.
7. No product schema, provider call, network access or live-data write.

## 13. Stop conditions

Stop if the harness needs a provider call, a network download, a live data
directory or a change to the scoring code to produce a number. Stop if the
Standard run cannot fit the CI budget after one optimization pass. Stop if a
leak appears: fix the leak before recording a baseline. Do not tune the default
profile to make the baseline look better.

## 14. Closure and handoff

Closure record: `plans/closure/memory/017-status.md` with the baseline table,
the command and the artifact path. Handoff: M018 uses this harness as its
evaluation runner; M019 uses its failure log as the optimizer input.
