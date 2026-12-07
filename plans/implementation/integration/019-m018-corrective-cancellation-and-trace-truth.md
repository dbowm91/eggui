# Integration M019 — M018 corrective: a stop that stops, and traces that mean what they say

Status: **closed** (2026-12-07). Corrective to [M018](018-search-and-deep-research-evidence-integrity.md), drafted from the 2026-12-07 review of `b31f41b` against the M018 plan and its closure record. It supersedes the closure record's acceptance item 8 evidence and completes M018 §5.7's citation-set requirement. Closure record: `plans/closure/integration/019-status.md`.

Repository baseline: `7c58094` (branch `feat/reconcile-agent-web-memory-20261122`, clean tree on 2026-12-07). M018 is recorded `conditionally closed` pending this plan.

Source roadmap: [integration-roadmap](../../subsystems/integration-roadmap.md). Applicable ADRs: [ADR-0013](../../adrs/ADR-0013-exhaustive-deep-research.md) (the deep clock, cancellation and the verifier/repair contract), [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md) (the deterministic filter, the weak-card rule and the three-card fallback), [ADR-0037](../../adrs/ADR-0037-eggsearch-0-4-5-canonical-fetch-and-model-facing-knowledge-brief.md) (the Eggsearch wire the fixtures drive). No new ADR: this plan changes no durable decision, no contract shape and no store.

Primary class: invariant — cancellation and reporting truthfulness. One capability: a stop that actually stops, and traces that describe what happened. No schema, no migration, no new event, part, route or provider tool, and no tier, budget, deadline or threshold change.

## 1. Objective

M018 moved cancellation out of `main`'s `select!` and into the deep loop's own stages, and made the loop name causes it had previously discarded. The review found that the first change left the loop's failure fallbacks in place: a stopped planner is read as a failed planner, so the run builds a deterministic plan, and an all-cancelled fanout is read as a failed discovery, so the run enters the legacy single-search path — which takes no cancel receiver at all. The run does settle `cancelled`, because `main` checks the receiver after `run` returns; what fails is the promptness, and the two activities the run writes describe failures that did not happen.

The review also found three statements that are not true of the scope they are printed against. `no strong card survived` is decided per search but printed per worker and pushed into the bundle as an aspect-level gap. The evidence-link warning says the linked sources `are the citation set` without switching the set, so the audit and the export still disagree on a link failure. A read failure prints a count where acceptance item 3 promises a cause. Two smaller defects — a `HashMap`-ordered label list and a doc comment on the wrong function — make a trace non-deterministic and a doc wrong. This plan fixes all six without moving a trust rule, a budget or a tier.

The correction stays inside ADR-0013 and ADR-0009. `is_weak`, the three-card cap, the `weak` label, `degraded_fallback_enabled`, every stage boundary, the verification split and the M008 thresholds are unchanged.

## 2. Readiness and dependencies

HARD: Integration M018 — the six defects are reproduced at `7c58094`, and M018 is recorded `conditionally closed` pending this plan. INTERFACE: `deep_research::run` and `DeepResearchOutcome`; `tokio::sync::watch::Receiver<bool>`; `GenerationEventKind`; the `search_worker` fixture backend and its `FixtureMode`; the Playwright mock provider, which already serves both the model wire and the Eggsearch MCP fixture (`web/playwright.config.ts:43`). OPERATIONAL: one Chromium stop test on the mock provider and one live stop against the real provider and a real Eggsearch 0.4.5, both recorded.

## 3. Inspected current-state evidence

Every item below is read from `7c58094`, not inferred. The tree compiles and the focused M018 tests pass on it (`cargo check -p eggui-server --all-targets`; `weak_fallback` 2 passed; `a_missing_coverage_row` 1 passed).

**F1 — A stop during discovery continues the retrieval.** `main.rs:19329` awaits `deep_research::run(...)` directly; the `select!` that used to drop the future on `cancel_rx.changed()` is gone, and the receiver is read only after `run` returns (`main.rs:19331`). Inside `run`, `plan_queries` returns `Err("…stopped during planning.")` on cancel, and the match at `deep_research.rs:407` treats every `Err` as a planner failure: it logs, writes the activity `planner failed after one repair; using deterministic 8-query plan`, and continues with `deterministic_plan`. A cancel during the fanout instead makes every perspective return `Err("The perspective search was cancelled.")`; the run writes `{n} of {n} perspective searches failed — …; continuing with partial evidence`, and because `discovery.sources` is then empty (`deep_research.rs:491`) it writes `no sources survived discovery; using single-search fallback` and calls `run_legacy` (`:499`). `run_legacy` (`:2994`) takes no clock and no cancel receiver and issues `client.research(query)` followed by `client.batch_fetch(...)`. A stop during planning or in the first ~30 seconds of the fanout therefore costs one Eggsearch search, one batch fetch, evidence writes and two false activities on a run the owner has already stopped.

**F2 — `no strong card survived` is printed per search and read per worker.** The condition at `search_worker.rs:814` is `strong == 0` for the current query, while the trace at `:834` and the bundle gap at `:839` are emitted against the worker's aspect. A Standard worker runs up to four searches (`search_worker.rs:153`) over up to five planned queries (`:45`), and a later query can still add strong candidates through `add_candidate` (`:1566`); the gap is never retracted. Every M018 fixture returns the same card shape for every query (`FixtureMode::WeakOnly`, `:2912`), so no test produces a worker that is weak on one query and strong on another.

**F3 — The warning claims a citation set the code does not switch.** `persist_discovery` (`deep_research.rs:2025-2057`) counts link failures and writes `… the {linked} linked sources are the citation set`; it does not change the set. `audit_evidence` is still `audit_evidence(&cards)` (`:723`), and the render path resolves the report's references against the stored rows (`main.rs:11630`). A source whose link failed is in the audit's universe and in the model context but not in the export, and `prepare_report` removes its citations as unknown. This is the divergence M018 §5.7 named and did not close; only the success path is tested, because a link failure needs a foreign-key error or a stubbed store.

**F4 — The read stage still discards its cause.** `deep_research.rs:2141` matches `Some(Ok(Err(_))) | Some(Err(_))` and pushes the fixed sentence `Source reading failed for some results.`; the M018 activity reports the count only (`read 22 of 46 sources; 24 could not be fetched`). M018's WP2 required the count, so this is not a WP2 miss — it is the gap between the plan's acceptance item 3, which promises a cause for a read failure, and what the activity prints.

**F5 — The label distribution is not deterministic.** `label_distribution` (`search_worker.rs:1675`) counts into a `HashMap` and joins `counts.into_iter()`, so a trace with two or more labels renders in `RandomState` order. The unit test asserts membership per label and the browser fixture returns one label (`weak 8`), so nothing fails; a whole-string assertion or a log comparison across processes would.

**F6 — Two documentation defects.** `main.rs:12416` documents `worker_slots` with `research_jobs`' comment (`One worker per distinct aspect…`), so `research_jobs` has no doc and `worker_slots` has the wrong one. `architecture/search-integration.md` states that Stop `ends its retrieval promptly instead of waiting for a call timeout`, which F1 contradicts.

## 4. Why M018's tests missed these defects

- **Cancellation.** The three M018 tests (`a_cancelled_stage_stops_the_await`, `an_uncancelled_stage_runs_to_completion`, `a_stage_stops_when_the_run_is_cancelled_mid_flight`) drive `cancellable` in isolation. None drives `run` with a cancelled receiver, so the `Err` → deterministic-plan → `run_legacy` path was never taken. Removing the outer `select!` removed the only promptness guarantee the old code had, and no test replaced it.
- **The weak-card statement.** The fixture is stateless per query: every mode returns one card shape for every query, so the mixed case (weak on one query, strong on another) does not exist in the tests.
- **The citation set.** `insert_run_evidence` has no injected-failure fixture. The warning was added without a test that asserts its consequence.
- **The read cause.** The fixture asserted the count, which is exactly what WP2 asked for.
- **The label order.** The test asserts `contains` per label; the browser gate returns a single label.
- **The documentation.** No test reads a doc comment, and the architecture sentence was written from the intended behaviour rather than from a test.

## 5. Invariants and non-goals

Invariants:

- `is_weak` and the deterministic filter are unchanged. The worker never promotes a weak card; the fallback stays at most three cards, labelled `weak`, gated on `degraded_fallback_enabled`.
- No tier, budget, deadline, stage share, scorecard threshold or M008 target changes.
- The report notice, the verification split, the repair cap and the query policy are unchanged.
- After the cancel is observed, a run starts no new provider or Eggsearch call, and it settles `cancelled`; no answer is committed for it.
- Every activity the run writes is true of the scope it names.
- No schema, no migration, no new event, part, route or provider tool; no change to the run-state contract.

Non-goals: changing the weak-card rule or widening the fallback; moving the deep clock or a stage boundary; re-running or repairing the M008 scorecard; adding a retrieval engine, crawler or embedding channel; rewording the M018 report notice; making a stopped run resume or checkpoint.

## 6. Expected changes

### 6.1 A stop is a stop

`plan_queries` distinguishes a stop from a planner failure — a typed outcome or a typed error, not a string every caller must recognise. `run` returns a stopped outcome instead of the deterministic plan when the planner was stopped, and after the fanout it reads the receiver once more: a stopped fanout returns the stopped outcome without the perspective-failure activity, without `no sources survived discovery` and without `run_legacy`. `run_legacy` refuses at entry when the receiver is set, so no future caller can bypass the guard. One `warn` activity names the stage that was stopped; the failure wording stays for work that was genuinely lost. `main` keeps its early return on `cancel_rx` after `run` returns, so a stopped outcome is never committed as `failed`.

### 6.2 The weak-card statement is scoped to what it describes

The fallback statement is decided over the worker's accumulated candidates, not over one query's result set. When the worker holds no strong candidate and the fallback carries it, the trace says `N weak sources; no strong source survived in this worker` and the bundle gains that gap. When a strong candidate exists, an all-weak query prints the per-search wording (`this search kept no strong card`) and pushes no gap. The cap, label, setting and filter are unchanged: the weak cards still enter as candidates with the same three-card ceiling and the same `weak` label.

### 6.3 One citation set for the audit, the context and the export

`persist_discovery` returns the linked source IDs and the failure count, and every call retains only linked sources before selection, so the cards, the model context, the audit evidence and the stored export name the same set. The warning states the count and the consequence that is now true: the unlinked sources were not read, not carded and not cited. A source whose link failed cannot reach the author, so nothing the model saw is removed afterwards.

### 6.4 The read stage names its cause

The batch-fetch arm binds the Eggsearch error, bounds it to 200 characters on a character boundary, and appends it to the count activity (`read 22 of 46 sources; 24 could not be fetched — {cause}`). A timeout keeps its own wording. The brief's warning keeps its current text.

### 6.5 Deterministic traces and corrected documentation

`label_distribution` sorts its keys before joining. The `worker_slots` doc comment returns to `research_jobs`. `architecture/search-integration.md`'s stop, weak-fallback and read sentences are rewritten to match the code this plan delivers.

## 7. Ordered work packages

### WP1 — A stop is a stop

Owner: `crates/eggui-server/src/deep_research.rs` and `crates/eggui-server/src/main.rs`. Distinguish a stopped planner and a stopped fanout from a failed one; return the stopped outcome; guard `run_legacy`; emit one truthful stop activity and none of the failure activities.

Tests: `a_stop_during_planning_does_not_build_the_deterministic_plan` asserts no `research`, `research_gap` or `batch_fetch_focused` call reaches the fixture and no activity contains `planner failed`; `a_stop_during_the_fanout_does_not_enter_the_legacy_fallback` asserts no legacy activity and no legacy call; `a_stopped_run_starts_no_work_after_the_stop` counts the fixture's calls before and after the send. The fixture gains a call counter and a delay hook so the receiver can be fired mid-flight.

### WP2 — The weak-card statement is scoped to the worker

Owner: `crates/eggui-server/src/search_worker.rs`. Decide the statement over the worker's candidate map; keep the three-card cap, the `weak` label and `degraded_fallback_enabled`; push the gap only when the worker holds no strong candidate.

Tests: `a_worker_that_keeps_a_strong_source_does_not_claim_none_survived` drives a scripted two-query fixture (weak, then strong) and asserts the worker-scoped sentence and the gap are absent while the weak cards are still returned; `the_weak_fallback_keeps_at_most_three_labelled_cards` and `a_weak_only_search_returns_the_labelled_fallback` stay green unchanged.

### WP3 — One citation set

Owner: `crates/eggui-server/src/deep_research.rs` and `crates/eggui-server/src/main.rs`. Return and apply the linked set; keep a source that failed to link out of selection, reads, cards, context and audit; state the count.

Tests: `an_unlinked_source_is_absent_from_every_surface` injects the failure with a source whose `web_evidence` row was never saved, so the foreign key refuses the link; assert the card set, `audit_evidence`, the context and the stored export exclude it and the activity names `1 of N`. `a_persisted_discovery_is_unchanged_without_a_link_failure` asserts the no-op case.

### WP4 — The read stage names its cause

Owner: `crates/eggui-server/src/deep_research.rs`. Bind the error, bound it, append it to the count activity.

Tests: `a_read_failure_carries_its_cause` returns a provider error from the fixture and asserts the activity contains the bounded cause; `a_read_timeout_keeps_the_timeout_wording` covers the timeout branch.

### WP5 — Deterministic traces and corrected documentation

Owner: `crates/eggui-server/src/search_worker.rs`, `crates/eggui-server/src/main.rs` and `architecture/search-integration.md`. Sort the label keys; restore the doc comment; correct the three architecture sentences.

Tests: `the_label_distribution_is_sorted` asserts one exact string for three labels; the doc changes are verified by reading the rendered doc and the architecture diff.

### WP6 — Gates, browser stop test, live stop and closure

Owner: `crates/eggui-server/src/`, `web/e2e/`, `plans/closure/integration/019-status.md`. The browser test needs one new mock fixture — a delayed `research_search` response selected by an `m019 deep fanout hold fixture` marker — and a Stop click; the Playwright config already points `EGGUI_EGGSEARCH_URL` at the mock's `/mcp`. The broad gates, the live stop and the closure record are this package.

## 8. Concurrency, crash, cancel and error semantics

- **A stop is observed at the next await point and never starts new work.** An in-flight call is dropped by the existing cancel branch; the stop path adds no call.
- **A stop and a failure stay distinguishable.** The stop path returns a stopped outcome and writes stop wording; the failure path keeps its causes and its existing activities.
- **Two concurrent aspects do not change the stop decision.** The receiver is read once after the fanout returns, so a sibling cannot turn a stop into a failure.
- **A crash is unchanged.** A restart reaps a running run as `interrupted`; there is no resume.
- **The weak-card statement needs no lock.** It reads the candidate map the worker already owns, on the worker's own task; no cross-worker state is shared.
- **A link failure is a delivery fact, not a retrieval failure.** The run continues with the linked set and says how many it dropped.
- **No stage bound moves.** The stop only removes work the cancel has already invalidated.

## 9. Migration and compatibility

No schema, no migration, no portable-format change. The `research` bundle keeps its shape: the worker-scoped gap is a `gaps` string and the per-search wording is a `tool_activity` label, so no client or store contract moves. A stopped run keeps the existing `cancelled` terminal state. The citation-set change is internal to a run: with no link failure it is a no-op, and with one it can only remove a source the export could not resolve. The read-cause text is additive inside an existing activity label.

## 10. Tests and verification commands

Focused tests are WP1–WP5's. Broad gates, from `/Users/davidbowman/projects/eggui`:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server -- --test-threads=4
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
```

Browser gate, on dedicated ports so it cannot collide with a running server or the M018 fixtures:

```sh
cd web && EGGUI_E2E_PORT=4287 EGGUI_MOCK_PROVIDER_PORT=4288 EGGUI_WIDGET_PORT=4289 \
  EGGUI_FIXTURE_PLUGIN_PORT=4290 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m019 \
  EGGUI_E2E_DATA_DIR=target/e2e-data-m019 \
  npx playwright test e2e/deep-cancel.spec.ts e2e/search-integrity.spec.ts e2e/research-fallback.spec.ts --reporter=line
```

Live acceptance: one deep run stopped from the UI during the fanout against the real provider and a real Eggsearch 0.4.5, recorded with its event stream, its stored messages and its evidence-row count; the run must settle `cancelled` with no legacy activity and no evidence written after the stop.

## 11. Acceptance

1. A stop during planning, the perspective fanout, the gap fanout or the reads returns from `deep_research::run` without starting another Eggsearch or provider call; the run settles `cancelled`; no activity claims a planner failure, a provider failure, `continuing with partial evidence`, or a legacy fallback that did not run.
2. The browser stop test passes: Stop during a deep run's fanout leaves the run `cancelled` within 10 seconds of the click, with no `single-search fallback` and no `no sources survived discovery` activity.
3. The worker's weak-card statement is true of the scope it names: a worker that keeps a strong source from any of its queries neither prints the worker-scoped sentence nor carries the gap, while an all-weak worker still returns at most three labelled cards, prints it and carries the gap.
4. With one evidence-link failure the unlinked source is absent from the cards, the model context, the audit evidence and the exported references, and the activity names the count; with no link failure the run is unchanged.
5. A read failure prints the count and the first bounded cause (at most 200 characters, cut on a character boundary); a read timeout keeps the timeout wording.
6. `label_distribution` renders the same string for the same labels in every process.
7. `architecture/search-integration.md`'s stop, weak-fallback and read sentences match the code, and `worker_slots` no longer carries `research_jobs`' doc comment.
8. No tier, budget, deadline, stage share, scorecard threshold, `is_weak`, three-card cap, label, setting, event, part, route or provider tool changes; no schema and no migration.
9. All gates in §10 pass, including the browser gate and one live stop against the real provider and a real Eggsearch 0.4.5.

## 12. Stop conditions

Stop and re-scope if: a prompt stop needs a change to the run-state contract (a new terminal state, a resume or a checkpoint); the citation-set filter would drop a source the model has already been shown in the same run; the worker-scoped statement cannot be made true without a new bundle field; the browser stop test cannot be made deterministic on the mock provider; any acceptance item needs a schema change, a new event, a new route or a new provider tool; or the live stop cannot be repeated against the real provider and Eggsearch.

## 13. Closure evidence and handoff

Closure evidence: `plans/closure/integration/019-status.md` with a nine-item requirements-to-evidence matrix, the exact commands and results, the browser stop test, the live stop with its event stream, the migration impact (none), the known risks and a `closed | conditionally closed | blocked | corrective pass required` recommendation.

Handoff: M018's other twelve acceptance items stay met, and the M018 closure record is annotated by this plan rather than rewritten. The M008 scorecard re-run remains the next step in this line and is unaffected by this plan.
