# Memory M015 — Long-horizon evaluation at months scale

Status: **closed**, 2026-12-17. This plan extended the evaluation harness and
wrote the gate dossier; it has no product schema and no migration. M004 remains
unauthorized and v5 remains default-off. Closure record:
[015-status](../../closure/memory/015-status.md).

Repository baseline: commit `8fd8325` ("docs(plans): integrate local client contract"),
branch `feat/auto-20261217-5706c8ba`, schema 46, `MEMORY_RETRIEVAL_VERSION = 4`.
Migration: none. The evaluation harness and documentation are the only code
changes.

Source roadmap: [memory-roadmap](../../subsystems/memory-roadmap.md).
Applicable ADRs: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md),
[ADR-0011](../../adrs/ADR-0011-incognito-means-memory-off.md),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md),
[ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md).
Process: [planning process](../../003-planning-process.md) §2.

Primary class: evaluation and gate evidence.

## 1. Objective

Measure whether the memory system still works when a bot or agent has run for
months. The current harness reaches 4,436 items and 317 scenarios at
`CorpusScale::Large`; Memory M010 recorded `paraphrase_recall@5 = 0.864`
and `paraphrase_miss_rate = 0.091` there. The audit found no awareness
metric, no agent-artifact slice, no lifecycle slice, no months-long
compaction/wake replay and no latency gate above the large corpus. This plan
adds a deterministic, opt-in `Months` scale and reports:

- awareness coverage and `awareness_then_search_recall@5` from the M011 map;
- facts, episodes and summary nodes through the M013 unified path;
- M014 cold, warm, restore and consolidation slices;
- a months-long compaction and wake replay that measures durable fact survival;
- latency p50/p95/p99 for retrieval, awareness and unified search at 1k, 10k,
  50k and 100k items;
- a written M004 gate decision and a v4/v5 comparison, without changing
  `MEMORY_RETRIEVAL_VERSION = 4`, enabling M004 or adding a dense channel.

## 2. Readiness and dependencies

HARD: Memory M011 closed (map and drill-down tools), Memory M012 closed
(accounting and opt-in v5 candidate), Memory M013 closed (unified objects and
query-conditioned agent context), Memory M014 closed (cold tier, restore and
health). The measured slices need these implementations.

INTERFACE: `memory_eval` in `crates/eggui-server/src/memory_eval.rs`, including
`CorpusScale` (`1854-1885`) and `build_corpus`; the existing
`cargo test -p eggui-server --locked memory_eval` command; the M010
`plans/closure/memory/010-status.md` gate format; the M011 snapshot and
awareness renderer; M012's `memory_retrieval_v5` setting and accounting;
M013's unified index/search/open and agent context; M014's lifecycle pass and
health counts.

SOFT: Agents 003 and Agents 004 improve the write path and compaction replay.
If they have landed at the M015 baseline, the replay uses tool-result evidence
and per-span summaries; if not, the dossier states that the replay measured
the existing overwrite summary node and does not claim per-span survival.
LongMemEval/LoCoMo loaders remain opt-in and unchanged; no dataset is
vendored.

OPERATIONAL: the months and latency runs are opt-in, run on a recorded local
host and may take minutes. No provider or network is used. The M004 dossier is
a written closure record.

## 3. Inspected current-state evidence

- `CorpusScale` has only `Standard` and `Large` at
  `crates/eggui-server/src/memory_eval.rs:1854-1885`. M010's large corpus is
  317 scenarios and 4,436 items; the Standard corpus is 159 scenarios and 606
  items. There is no 50k+ scale, no awareness slice, no agent-artifact slice,
  no lifecycle slice and no latency gate.
- The M004 gate is `paraphrase_recall@5 < 0.80` or
  `paraphrase_miss_rate >= 0.15`. M010 recorded `0.864` and `0.091` at
  4,436 items (historical numbers, not re-measured here), so M004 remains
  unauthorized and no dense channel is enabled.
- The harness is deterministic, provider-free and seeded; the realistic
  LongMemEval/LoCoMo loader is an ignored test that skips when no owner
  dataset path is present. The standard command is
  `cargo test -p eggui-server --locked memory_eval -- --nocapture`.
- M011 supplies exact awareness counts and facets from derived tables, with a
  1.5 KiB bot / 1 KiB chat/agent map. M012 supplies citation accounting,
  candidate caps and an opt-in v5 candidate. M013 supplies the unified index
  and query-conditioned agent context. M014 supplies cold/warm/restore and
  maintenance audit runs. The harness must measure these real paths, not a
  reimplementation.
- The store snapshot records `retrieval_version` and the memory block; the
  bot and agent contexts have bounded bytes (12 KiB and 8 KiB). The existing
  `memory_eval` output reports recall@5/10, MRR@10, paraphrase metrics, scope
  leaks and stale-current hits; it prints per-slice `n` values.

## 4. Invariants and non-goals

Invariants:

- The Standard CI run stays deterministic, provider-free, seeded and unchanged
  in its item/scenario counts and gate meaning. The `Months` scale and latency
  runs are opt-in (`#[ignore]` with an environment switch) and never make CI
  slower or network-dependent.
- Every metric reports its denominator `n`; a metric that cannot be computed
  reports `n/a`, never zero for an absent slice and never a number without
  `n`.
- The harness exercises the production store and retrieval functions
  (including the M011 snapshot, M012 dispatcher, M013 unified search and M014
  lifecycle pass) and does not reimplement scoring or filtering.
- The awareness simulator reads only the composed context and the awareness
  map; it never reads hidden target text or the answer. It models a bounded
  agent policy: with a matching facet it issues one search; with no facet it
  cannot search the hidden topic.
- Scope isolation, fail-open behavior, no model call in retrieval and no dense
  channel are unchanged. The harness never enables M004, never fetches a
  dataset in a test and never vendors benchmark data.
- `MEMORY_RETRIEVAL_VERSION` stays 4 on the default path. A v5 comparison is
  measured only with the opt-in setting and reports both variants separately.
- A gate decision is written text with the exact metric, threshold, `n` and
  baseline commit. A gate miss or pass does not by itself change default code
  or authorize M004; a pass names the new ADR and plan that would be needed.
- No live qualification is reported as a CI gate; no secrets, owner data or
  private transcripts appear in a report or closure record.

Non-goals:

- Product schema changes, new retrieval ranking, a default version flip or
  enabling M004/embeddings.
- Changing the M004 thresholds or re-defining the
  retained corpora.
- Adding a model-as-judge to CI or calling a provider in a
  test.
- Vendoring LongMemEval, LoCoMo or any owner dataset; the existing
  opt-in loader is unchanged.
- Owner UI, API route or export-format changes.


## 5. Expected changes

### 5.1 Months scale and deterministic fixtures

Add `CorpusScale::Months` to the harness-only enum, constructible only by an
opt-in test. It has at least 60,000 stored items and at least 2,000 scenarios,
with at least 430 distractors per focus scope, a fixed seed and deterministic
item ids. The generated history spans at least 180 simulated days and includes
facts, episodes and summary nodes, protected and unprotected rows, superseded
rows, quarantined items and cold candidates. Standard and Large counts and
metrics are unchanged.

Add a deterministic awareness slice shaped like the existing per-ability slices:
for each scenario, a query, a hidden target and its facet topic or entity, with
some targets injected in the base context and some not. Add an agent slice
(goal, acceptance, recent turns and an expected relevant fact, episode or
summary), a lifecycle slice (cold row, warm-by-citation row, restore case and
duplicate case) and a scope-isolation slice.

### 5.2 Metrics

Report, per slice and with `n`:

- `awareness_coverage`: the fraction of hidden-target queries where the map
  contains a facet matching the target's topic or entity.
- `awareness_then_search_recall@5`: the fraction of hidden-target queries
  where the map-only simulator finds a facet, searches with that facet and the
  target is in the top five. A no-map ablation is reported as a lower bound
  and must be zero for hidden targets.
- `hidden_answer_rate`: the fraction of hidden-target queries where the
  deterministic reader answers correctly after a successful search; this is
  reported separately from recall.
- `agent_goal_recall@5`, `agent_summary_recall@5` and
  `newest_100_baseline_recall@5`: agent context selected from goal,
  acceptance and recent terms versus the old fixed newest-100 bundle; also
  report whether the root bot sees its own project summary and whether any
  descendant text appears (must be zero).
- Lifecycle metrics: `cold_search_recall@5`, `warm_on_citation`,
  `restore_success`, `protected_not_cold` and `duplicate_supersession`;
  cold rows in ordinary context must be zero except the labelled exact-match
  exception.
- `durable_fact_survival` at 30, 90 and 180 simulated days and after
  recorded compaction and wake counts (for example 100, 300 and 500 wakes or
  compactions): a fact extracted before a span leaves context must be
  searchable afterwards and the rolling summary must stay within 4 KiB. The
  report states the actual compaction and wake counts and the code baseline.
- Existing metrics continue to be reported: recall@5/10, MRR@10, paraphrase
  recall/miss, scope leaks, stale-current hits and the bot brief-token slice.
  The M004 gate is evaluated with the defined paraphrase slice.

### 5.3 Latency measurement

Add an opt-in latency test over stores at 1k, 10k, 50k and 100k items. For
each size, run a fixed set of queries and record p50, p95 and p99 in
milliseconds for: default fact retrieval, the opt-in v5 retrieval, the M011
awareness snapshot, M013 unified search and agent context build. Record sample
count, warm-up, build profile, CPU and memory, and the seed. Use these
reference targets at 50k until M015 records a decision: fact retrieval p95 at
or below 75 ms, awareness p95 at or below 15 ms, unified search p95 at or
below 100 ms. A miss is recorded, not hidden, and blocks any default flip.

### 5.4 Gate dossier and report

Write a deterministic report struct and, when `EGGUI_MEMORY_EVAL_REPORT` is
set, a JSON file under a caller-supplied local path outside the owner data
directory. It contains the baseline commit, schema, retrieval version, set of
landed plans, seeds, scale counts, every metric with `n`, latency table,
compaction/wake counts, host description and known limits. The closure record
embeds the tables and writes one M004 decision:

- `M004 remains unauthorized` when the measured paraphrase numbers stay inside
  the gate;
- `M004 authorized for a new plan` when the gate is met, naming the new ADR
  and plan still required;
- `M004 requires a different retrieval experiment` when the corpus cannot
  support a decision.

The dossier also compares v4 and v5 and states whether a default flip is
justified; the decision by itself does not flip the default.

## 6. Ordered work packages

- **WP1 — Months fixture and slices.** Add `CorpusScale::Months` behind the
  opt-in switch, the awareness, agent, lifecycle and scope slices, and the
  deterministic generators; prove Standard and Large are unchanged.
- **WP2 — Awareness and agent metrics.** Implement the map-only simulator,
  coverage, `awareness_then_search_recall@5`, hidden answer rate, the
  no-map ablation and the agent goal/summary/baseline metrics.
- **WP3 — Lifecycle and replay metrics.** Measure cold search, warm on
  citation, restore, protection and consolidation, and run the months-long
  compaction/wake replay with durable fact survival checkpoints; record the
  code baseline and the actual counts.
- **WP4 — Latency and report.** Add the opt-in latency matrix and the JSON
  report output; record host, seeds and percentiles without touching the
  owner data directory.
- **WP5 — Gate dossier and closure.** Run the opt-in suites, write the M004
  and v4/v5 decision, update the evaluation section, the roadmap and the
  registry, and record the exact commands and results.

## 7. Crash, cancel, error and concurrency semantics

- A missing or malformed owner dataset still skips or fails only the ignored
  realistic test; it never changes a deterministic slice or fails CI.
- Each opt-in run uses a fresh temporary store; it is read-only over any
  owner-supplied dataset and never writes the owner data directory. A crash
  leaves a temp directory, not owner state; cleanup is best effort.
- A run killed before the report is written produces no report; the closure
  record marks it cancelled and never reports partial numbers as complete.
- The Months and latency runs may be run concurrently in separate temp
  stores; they never share a store or a report path. A crashed run does not
  leave a lock.
- A metric with an empty slice reports `n/a`, not zero; a latency sample that
  fails is excluded and its count is reported. A provider or network call is
  never part of a run; a failure to stay offline stops the run.
- The M004 dossier is written once after all slices complete; a partial run
  cannot produce an authorization decision.

## 8. Migration and compatibility

No schema change and no migration. The harness reads existing store APIs and
the M011–M014 tables only when those plans are present at their baselines.
There is no HTTP route, web client or export-format change. Existing Standard
and Large commands and numbers remain valid; the Months and latency tests are
opt-in. An older build without M011–M014 does not have the new slices and its
existing evaluation output is unaffected.

## 9. Focused tests

- Standard anatomy: the Standard corpus still has the recorded scenario and
  item counts and the same gate values; Large still has its counts; the new
  scale is unavailable unless the opt-in switch is set.
- Awareness: on a small fixture, a hidden target with a matching facet yields
  coverage 1 and `awareness_then_search_recall@5 = 1` for the map-only
  simulator; with the facet removed from the map it yields 0; the simulator
  never reads target text; the no-map ablation is 0 for hidden targets.
  A planted wake-brief or injection token never appears as a facet or target.
- Agent slice: goal terms recall the expected older fact, episode and summary
  over the newest-100 baseline; the root bot sees its project summary; no
  descendant text appears; the metrics report `n`.
- Lifecycle slice: cold search returns a labelled cold row, ordinary context
  excludes it, a citation warms it, restore succeeds or is refused for a
  protected successor, protected rows are never cold, and a duplicate beyond
  the first 500 rows is superseded without deletion.
- Replay: the deterministic months replay runs 30/90/180-day checkpoints and
  the recorded wake/compaction counts, keeps the rolling summary within 4 KiB
  and reports durable fact survival with `n`; a fact never extracted is
  reported as missing, not counted as survived.
- Latency smoke: the 1k and 10k stores produce p50/p95/p99 samples in a
  bounded time and record the host; the 50k and 100k runs are opt-in and
  record their samples. No target miss is silently rounded or dropped.
- Gate dossier: the parsed decision is one of the three allowed strings, it
  carries the exact metric, threshold, `n` and baseline; a missing `n` fails
  the test; M004 is never reported as enabled by the harness.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`cargo test -p eggui-server --locked memory_eval -- --nocapture`;
`EGGUI_MEMORY_EVAL_MONTHS=1 cargo test -p eggui-server --locked
memory_eval_months -- --ignored --nocapture`;
`EGGUI_MEMORY_EVAL_LATENCY=1 cargo test -p eggui-server --locked
memory_eval_latency -- --ignored --nocapture`;
`EGGUI_MEMORY_BENCH_DIR=<path> cargo test -p eggui-server --locked
memory_eval_longmemeval_local -- --ignored --nocapture` when an owner dataset
exists; `npm --prefix web run check`; `npm --prefix web run test`;
`npm --prefix web run build`. No browser gate is required; the harness is
server-side and writes no UI.

## 11. Documentation

Update the Evaluation section of `architecture/memory.md` with the Months scale,
awareness and agent slices, lifecycle metrics, replay checkpoints, latency
targets and the gate decision. Update `plans/subsystems/memory-roadmap.md` and
`plans/registry.md`. The closure record holds the numbers, dataset description
(not the data), host, commands, known limits and the exact M004/v5 decision.

## 12. Acceptance criteria

- Standard and Large remain unchanged and provider-free; Months, lifecycle,
  replay and latency are opt-in and deterministic, and every reported metric
  has `n` or `n/a`.
- The awareness slice measures coverage and
  `awareness_then_search_recall@5` through the real M011 map, with a zero
  no-map ablation and a map-only simulator that never reads target text.
- The agent slice compares query-conditioned context with the newest-100
  baseline and reports root-summary visibility and zero descendant leakage.
- The lifecycle slice measures cold search, warming, restore, protection and
  consolidation; the replay reports durable fact survival at the recorded
  checkpoints with actual wake/compaction counts and the code baseline.
- Latency p50/p95/p99 is recorded at 1k, 10k, 50k and 100k with host and
  sample count; reference targets are compared, not silently enforced as CI.
- A written M004 decision with exact numbers and `n` exists; M004 remains
  unauthorized unless the threshold is met, and even a met threshold requires
  a new ADR and plan; `MEMORY_RETRIEVAL_VERSION` remains 4 and the v5
  setting remains default-off.
- Focused and broad checks pass and are recorded; no product schema, route,
  UI or export change exists.

## 13. Stop conditions

Stop for: a Standard or Large count/metric change; a network fetch or vendored
dataset; a provider or model call in CI; a metric without `n`; a latency
number without host and sample count; a gate decision written without numbers
or based on a partial run; a claim that M004 is authorized without the
threshold and a new ADR; a change to `MEMORY_RETRIEVAL_VERSION`; a write to
the owner data directory; or tests reported without execution.

## 14. Closure and handoff

Closure requires `plans/closure/memory/015-status.md` with the requirements
to evidence matrix, exact commands and results, the Months and latency tables,
the replay baseline and checkpoint counts, the host and seeds, known limits and
the M004/v4-v5 decision. Update `plans/subsystems/memory-roadmap.md` and
`plans/registry.md`. If the gate is met, the closure names the new ADR and
plan needed; this plan itself ends with no default retrieval change.
