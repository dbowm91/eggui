# Memory M017 — M015 evaluation-integrity corrective pass

Status: **closed** (corrective evidence recorded 2026-12-18).
Corrective pass for [M015](015-long-horizon-evaluation-at-months-scale.md).
M015 remains the evaluation milestone; this plan fixes evidence-integrity
defects in its harness and closure records. Closure record:
[017-status](../../closure/memory/017-status.md).

Repository baseline: commit `8fd8325` with the uncommitted memory and agents
tree, schema 52 at audit open. Memory M016 delivered additive migration
`0053_memory_awareness_upper_index.sql` (schema 53); M017 changes no
schema. `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off.
No product schema, route or UI change is planned here.

Source roadmap: [memory-roadmap](../../subsystems/memory-roadmap.md). Applicable
ADRs: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md)
and [ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md).
Process: [planning process](../../003-planning-process.md) §2 and §5.

Primary class: evaluation correctness and evidence integrity; no product
behavior or retrieval default change.

## 1. Objective

Make the M015 harness report the quantities its plan defines, preserve
partial results instead of turning any miss into an aborted run, compare the
agent context against the actual pre-M013 bundle, reject incompatible report
merges, and make the closure/dossier numbers match the retained evidence.

This plan does not change the M004 gate thresholds, does not authorize M004,
does not flip v5 and does not change `MEMORY_RETRIEVAL_VERSION`.

## 2. Readiness and dependencies

HARD: [Memory M016](016-m011-m014-audit-corrective.md) closed before the
final Months/latency run and final closure numbers, so the report measures
the corrected product. The harness fixes in WP1–WP3 may be developed in
parallel against the existing tree.
SOFT: Agents 005 corrects wake/evidence behavior but does not change the
memory evaluation fixture.
OPERATIONAL: the deterministic Months and full-latency opt-in runs take
minutes; they are run once after M016, not repeatedly during harness edits.

## 3. Inspected evidence and why the original tests missed it

- **Hidden-only denominators include injected targets.**
  `measure_awareness_evidence` seeds 12 targets, puts the first six entities
  in the wake reason (`crates/eggui-server/src/memory_eval.rs:5545-5547`)
  and requires some targets injected and some hidden, but sets
  `coverage_n`, `then_search_n` and `no_map_n` to `targets.len()` =
  12 (`memory_eval.rs:5569-5571`) and increments `hidden_answer_n` for
  every target (`5599`). M015 §5.2 defines these rates over hidden-target
  queries. The report records `12/12` hidden even though six targets were
  injected; the closure repeats "hidden" (`015-status.md:72-78`).
- **Misses abort instead of producing a rate.**
  The awareness slice returns `Err` on a missing facet, failed search or
  miss (`memory_eval.rs:5587,5592-5595`); the agent slice does the same
  for goal, summary and baseline expectations (`memory_eval.rs:5943-5950`
  and following); lifecycle/replay checks also return errors on failure.
  The Months test can therefore only observe perfect metrics or no report.
  A 0.5 rate is unrepresentable. M015 §5.2 asks for a fraction with `n`
  and the Months slice asserts exact 1.0/0 values (`memory_eval.rs:7957-8026`).
  The no-map ablation is structurally zero because
  `awareness_slice_search` returns `None` when the facet is removed; M015
  calls this a lower bound, so it must be labelled as such, not treated as
  independent evidence.
- **Agent baseline is facts only.**
  `measure_agent_evidence` builds the "newest-100 baseline" from
  `list_memories` with a 100 limit (`memory_eval.rs:5945-5975`), a
  facts-only query. The pre-M013 `agent_memory_bundle` included facts,
  episodes and summary nodes, each bounded to 100
  (`crates/eggui-store/src/agent_memory.rs:115-136`). The baseline is
  structurally unable to include the old episode or summary, so `0/3` is
  caused by the comparison query, not by the old bundle's behavior.
- **Report merges do not check provenance.**
  `write_evaluation_report` preserves any existing `latency_matrix` with
  `sample_n > 0` (`memory_eval.rs:5239-5249`), and
  `merge_latency_report` replaces the latency matrix in any existing JSON
  object (`memory_eval.rs:5266-5288`) without checking baseline commit,
  schema, seed, scale, host or build profile. Reusing a path across code
  states can combine a new Months report with an old latency matrix.
- **Final latency percentiles are stale in the closure record.**
  `plans/closure/memory/015-status.md:66-68` records retrieval p50/p95/p99
  as 27,116 / 50,495 / 51,789 us. The final run's
  `months_evidence` log line and report JSON record 24,192 / 45,529 /
  46,467 us (n=2,011; for example
  `/tmp/eggui-m015-months-final.log:415`). The other Months numbers match
  the final report. The table was not refreshed after the final latency
  merge.
- **The v5 FTS diagnostic claim is not retained.**
  `015-status.md:29` says a closure diagnostic reported 9,309 global and
  59,943 project v5 FTS rows, version 5 and ten results per probe; the
  dossier repeats the exact counts (`015-gate-dossier.md:27`). The status
  itself says the diagnostic was not retained as a test. The retained
  `months-final.log` contains the v4/v5 comparison line but no FTS-row,
  version or per-probe top-ten evidence, so the mechanism is not reproducible
  from closure artifacts.

## 4. Invariants and non-goals

Invariants:

- The M004 gate remains `paraphrase_recall@5 < 0.80` or
  `paraphrase_miss_rate >= 0.15`; the decision is still recorded from the
  measured v4 paraphrase slice, with `n`, and never flips the default.
- v5 remains opt-in and default-off; `MEMORY_RETRIEVAL_VERSION` stays 4.
- Standard and Large counts/metrics remain unchanged; the Months fixture
  remains deterministic, provider-free and opt-in; no owner dataset is
  required for CI.
- Every reported metric carries `n` or `n/a`; a miss is recorded, not
  hidden or converted into an error that suppresses the report.
- Latency reference targets are compared and recorded; they are not silently
  enforced as CI pass/fail criteria. All three 50k latency targets remain
  recorded as met or missed; any miss stays visible and blocks a default flip.
- Report paths remain caller-supplied, absolute and outside the owner data
  directory; no live provider, model or network call is introduced.
- The no-map ablation remains explicitly a structural lower bound.

Non-goals:

- Changing any M004 threshold, lowering a target, or flipping the default.
- Tuning v5 ranking constants or adding a new retrieval channel.
- Adding a product schema, route, UI or export-format change.
- Re-running a live owner dataset or a full live model campaign.
- Rewriting M015's historical failure/limit record; correcting stale numbers
  must cite the final evidence.

## 5. Expected changes

### 5.1 Make the slice metrics measure the defined quantities

- In `measure_awareness_evidence`, compute the injected-target set from the
  composed snapshot and the hidden-target set as its complement. Use the
  hidden set as the denominator for `awareness_coverage`,
  `awareness_then_search_recall@5`, `hidden_answer_rate` and the no-map
  ablation. Record `injected_n` and `hidden_n` separately; the total
  `targets.len()` remains the scope-shape check.
- Check the map's totals, in-context count and hidden count against all
  targets and the composed in-context set, but do not count an injected
  target as a hidden-answer success. A hidden target that is not answered
  increments the denominator only; it must not return `Err`.
- Make the agent baseline match a defined pre-M013 or newest-100 bundle:
  call the old `agent_memory_bundle` shape (facts, episodes and summary
  nodes, 100 per artifact) or construct a unified newest-100 set across the
  three artifacts, record which baseline is used in the report, and compare
  expected ids against that set with a top-5 context cutoff consistent with
  the metric. Do not use `list_memories(100)` as the baseline.
- Keep the no-map ablation as a structural lower bound and label it in the
  report and closure; do not present it as an independent reader run.

### 5.2 Record partial slices and keep the report durable

- Replace early-return-on-miss logic in the awareness, agent and
  lifecycle/replay slices with evidence counters. A missing facet, a search
  miss, a top-one answer miss, a summary miss or a failed check increments
  the appropriate denominator and leaves the hit at zero.
- Reserve `Err` for fixture or security invariants: unknown injected ids,
  a wake that injects zero or all targets, a foreign scope leak, an
  unavailable store, malformed fixture state or a report path violation.
- Always write the evaluation report with the actual rates and `n` before
  any acceptance assertion. Exact `1.0`/count assertions may remain in
  focused tests after the evidence struct is built, or in the Months test
  after the report is written, so a failure is visible without erasing the
  partial evidence.
- Do not assert exact expected rates inside the measurement helper itself.
  The helper reports; the caller tests or accepts.

### 5.3 Make the report and closure records reproducible

- Add a report-compatibility check for merges: compare baseline commit,
  schema version, seed, scale and, for latency, host/build profile. Reject a
  mismatched merge with a clear error, or replace an incompatible latency
  matrix only under a recorded known limit; never silently combine evidence
  from different runs. Keep the existing same-run merge test and add
  mismatch, stale-schema and wrong-scale tests.
- Update `plans/closure/memory/015-status.md` retrieval p50/p95/p99 to the
  final run's 24,192 / 45,529 / 46,467 us (n=2,011), and check every other
  Months and latency number against `/tmp/eggui-m015-report.json` and the
  final logs. Update the corresponding dossier and architecture prose if it
  repeats a stale number.
- Retain the v5 diagnostic or soften the claim. Prefer an opt-in diagnostic
  output that records the v5 FTS row counts, the retrieval version and the
  ten-result top lists for the paraphrase probes, or a focused fixture test
  that reproduces them. If no diagnostic is retained, remove the exact
  row/top-ten claims from `015-status.md` and `015-gate-dossier.md` and
  state only the retained v4/v5 recall comparison.
- Keep the report provenance labels distinct: `baseline_commit` names the
  repository baseline `8fd8325`; `schema_version` names the measured tree
  schema. Document the measured tree revision if a commit is later available;
  do not imply the schema-52 tree is commit `8fd8325`.

### 5.4 Rerun on the corrected product

After Memory M016 closes, rerun the focused M015 tests, the opt-in Months
evaluation and the opt-in full latency matrix on the corrected tree. Use the
same seed, 180 simulated days and 40 samples per operation. Record exact
commands, timings, report paths, counts, metrics, gate decision and known
limits. All three 50k latency targets remain recorded as met or missed;
those results continue to block a default flip until separately decided.

## 6. Ordered work packages

- **WP1 — Hidden-target and baseline correctness.** Fix awareness
  denominators, injected/hidden counts and the agent newest-100/all-bundle
  baseline; add focused fixtures with mixed injected/hidden targets and the
  old bundle's episodes/summaries. Prove a miss yields a lower rate rather
  than an early error.
- **WP2 — Partial-report behavior.** Replace fail-fast measurement returns
  with counters for awareness, agent and lifecycle/replay; keep fixture
  invariants as errors; write the report before exact acceptance assertions.
  Test a deliberately missed awareness target and a missed agent goal produce
  a report with `n` and a partial rate.
- **WP3 — Report merge and evidence revalidation.** Add provenance checks to
  report preservation/merge, fix the stale percentile table, and retain or
  soften the v5 FTS diagnostic claims. Test matching and mismatched merges;
  cross-check every closure number against the final JSON/log.
- **WP4 — Final evaluation and closure.** After M016, run the focused suite,
  the Months opt-in run, the full latency run, and the workspace/web gates.
  Write `plans/closure/memory/017-status.md`, update
  `015-status.md`, `015-gate-dossier.md`, `architecture/memory.md`, the
  memory roadmap and `plans/registry.md`. Leave M004 unauthorized unless
  the unchanged gate thresholds are actually met and a new ADR/plan exists.

## 7. Crash, cancel, error and concurrency semantics

- A harness crash before the report is written leaves no partial JSON;
  the next run creates a fresh temporary store and repeats the deterministic
  fixture. A report write failure is an operational error and is recorded.
- A mismatch on report merge is refused without rewriting the existing
  report. A same-provenance merge replaces only the latency block and
  refreshes the known limits.
- A fixture invariant failure (foreign scope, wrong item count, unknown id)
  remains an error. A behavioral miss is a recorded metric, not an exception.
- The Months and latency runs use fresh temporary stores and do not mutate
  owner data. Concurrent eval runs write to distinct caller-supplied paths;
  the merge path is single-writer and uses the existing atomic write.

## 8. Migration and compatibility

No schema change, route change, UI change or export-format change. The M015
report gains only additive provenance fields and clearer counters; older
reports remain readable. Standard/Large behavior and all M004 thresholds are
unchanged. A new ADR is required before any retrieval default changes.

## 9. Focused and broad verification

Focused checks to add or update:

- Awareness fixture with 6 injected and 6 hidden targets: hidden metrics have
  `hidden_n = 6`, injected targets are excluded, and a deliberately missed
  hidden target produces a 5/6 rate and a report rather than `Err`.
- Agent fixture: baseline uses the old bundle/newest-100 definition and
  includes a possible episode/summary hit; a missed goal yields a partial
  rate.
- Lifecycle fixture: a missed warm/citation check increments the denominator
  and does not abort before report serialization.
- Report merge tests: matching baseline/schema/seed/host merges; mismatched
  schema, scale, seed, baseline or host is refused without data loss.
- Closure checks: documented percentiles equal the final JSON/log; v5 FTS
  claims are either retained in a log/test or absent from the docs.

Commands to run on the final tree (record actual output):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
cargo test -p eggui-server --locked m015_ -- --nocapture
EGGUI_MEMORY_EVAL_MONTHS=1 EGGUI_MEMORY_EVAL_REPORT=/tmp/eggui-m017-report.json \
  cargo test -p eggui-server --locked memory_eval_months -- --ignored --nocapture
EGGUI_MEMORY_EVAL_LATENCY=1 EGGUI_MEMORY_EVAL_LATENCY_FULL=1 \
  EGGUI_MEMORY_EVAL_LATENCY_REPORT=/tmp/eggui-m017-latency.json \
  EGGUI_MEMORY_EVAL_REPORT=/tmp/eggui-m017-report.json \
  cargo test -p eggui-server --locked memory_eval_latency -- --ignored --nocapture
npm exec --yes --package=node@22 -- npm --prefix web run check
npm exec --yes --package=node@22 -- npm --prefix web run test
npm exec --yes --package=node@22 -- npm --prefix web run build
```

## 10. Acceptance criteria

1. Awareness coverage, map-then-search recall, hidden-answer rate and no-map
   ablation use hidden targets only; injected and hidden `n` are reported
   separately.
2. A behavioral miss is recorded as a lower rate; a report containing partial
   metrics is written and parses; fixture invariants remain errors.
3. The agent baseline is the defined old bundle/newest-100 set and includes
   the artifact types the old bundle actually carried.
4. Report merges refuse incompatible baseline, schema, seed, scale or host
   evidence and retain matching evidence without loss.
5. The M015 closure table's p50/p95/p99 match the final report and log
   (24,192 / 45,529 / 46,467 us on the corrected run or the newly measured
   run's actual values), and every other number matches the retained report.
6. The v5 FTS row/top-ten claim is backed by retained evidence or removed
   from the docs; the v4/v5 recall comparison and M004 decision remain
   accurate.
7. M004 remains unauthorized unless the unchanged thresholds are met and a
   new ADR/plan is accepted; v5 remains default-off;
   `MEMORY_RETRIEVAL_VERSION = 4`; no product schema/route/UI/export change
   is introduced.
8. The final Months and latency runs execute on the M016-corrected tree, and
   all broad checks and closure records are updated with actual results.

## 11. Stop conditions

Stop for: a metric that still includes injected targets in hidden
denominators; a miss that suppresses report output; a baseline that is
structurally facts-only; an incompatible merge that silently replaces
provenance; a closure number that disagrees with the retained report; an
unretained mechanistic claim presented as measured evidence; a change to the
M004 thresholds or default; a v5 default flip; a change to
`MEMORY_RETRIEVAL_VERSION`; or a test reported as passing without being
run.

## 12. Closure and handoff

Write `plans/closure/memory/017-status.md` with the requirements-to-evidence
matrix, exact commands/results, final report paths, hidden/injected counts,
agent baseline definition, merge tests, v5 diagnostic retention or doc
softening, and final p50/p95/p99 numbers. Update
`plans/closure/memory/015-status.md` and `015-gate-dossier.md` with the
corrected final evidence, plus `architecture/memory.md`, the memory roadmap
and `plans/registry.md`. M015's gate decision remains authoritative: M004
remains unauthorized unless the unchanged thresholds are actually met, and a
default flip would still require a new ADR and plan.
