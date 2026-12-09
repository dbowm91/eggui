# Integration M019 — M018 corrective: a stop that stops, and traces that mean what they say: closure record

Status: **closed**, 2026-12-07, at schema 66. No schema change and no migration. All nine acceptance
items are met. A stop is now a stop at every stage of the deep loop — it starts no further provider or
Eggsearch call, it writes one activity naming the stage that was stopped, and it claims no planner
failure, no provider failure, no partial-evidence continuation and no fallback that did not run. The
worker's weak-card statement is scoped to the worker that makes it, the audit and the export share one
citation set, a read failure names its cause, the label distribution is deterministic, and the three
architecture sentences match the code. The stop was proven twice: deterministically in a Chromium
browser gate, and against the real provider and a real Eggsearch 0.4.5.

Plan: [019-m018-corrective-cancellation-and-trace-truth](../../implementation/integration/019-m018-corrective-cancellation-and-trace-truth.md).
Source roadmap: [integration-roadmap](../../subsystems/integration-roadmap.md).
Authority: [ADR-0013](../../adrs/ADR-0013-exhaustive-deep-research.md) (the deep clock, cancellation and
the verifier/repair contract), [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(the deterministic filter, the weak-card rule and the three-card fallback),
[ADR-0037](../../adrs/ADR-0037-eggsearch-0-4-5-canonical-fetch-and-model-facing-knowledge-brief.md)
(the Eggsearch wire the fixtures drive). No new ADR: this plan changes no durable decision, no contract
shape and no store.

Baseline: `7c58094` (branch `feat/reconcile-agent-web-memory-20261122`). The implementation is in the
working tree and is **not committed** — the owner did not ask for a commit, so none was made. Corrective
to [Integration M018](018-status.md), whose acceptance item 8 this record corrects and whose status moves
from `conditionally closed` to `closed`. It does not close [Integration M008](008-status.md) and does
not change its scorecard thresholds.

## What changed

| Area | Change |
|---|---|
| Stop semantics | `crates/eggui-server/src/deep_research.rs`: `PlanFailure` (`Stopped` | `Failed(String)`, `:285`); `plan_queries` returns `Result<PlannedPlan, PlanFailure>`; `run` returns the stopped outcome at six points — "before discovery started" (`:406`), "during planning" (`:424`), "during the perspective fanout" (`:470`), "during the source reads" (`:555`), "during the gap fanout" (`:614` and `:657`) — and `run_legacy` refuses at entry with "before the single-search fallback" (`:3125`). `stopped()` (`:3470`) logs `deep research run stopped` and writes exactly one `warn` activity, `Deep research · stopped {stage}`. The failure wording stays for work that was genuinely lost. |
| Weak-card statement | `crates/eggui-server/src/search_worker.rs`: `report_fallback_outcomes()` (`:1567`) runs once after the search rounds (`:447`) and decides over the worker's accumulated candidates. When the worker kept no strong card it emits `{n} weak sources; no strong card survived in this worker · labels: {distribution}` and carries the gap; when it kept one, only the per-search wording `this search kept no strong card · labels: {distribution}` is printed and no gap is carried. `label_distribution` sorts through a `BTreeMap` (`:1710`). The three-card cap, the `weak` label, `degraded_fallback_enabled` and `is_weak` are unchanged. |
| One citation set | `deep_research.rs`: `persist_discovery` retries the link per source and returns `LinkOutcome { linked, failures }` (`:2063`); `link_discovery_sources` (`:2124`) and `retain_linked` (`:2151`) prune `discovery.sources`, so a source whose link failed is not read, not carded and not cited. The activity names the count and the consequence: "… could not be linked to the run; they were not read, not carded and not cited" (`:2113`). |
| Read cause | `deep_research.rs`: `ReadResult.failure_cause` (`:354`); a failed read binds the Eggsearch error through `bounded_reason` (`MAX_REASON_CHARS = 200`, `:61`) and appends ` — {cause}` to the count activity (`:564`); a timeout keeps `the source read timed out` (`:2262`). |
| Docs | `crates/eggui-server/src/main.rs`: the `worker_slots` doc comment returns to `research_jobs`. `architecture/search-integration.md`: the stop (`:209`), weak-fallback (`:101`) and read/citation-set (`:197`) sentences are rewritten to match the code. |
| Browser fixture and gate | `web/e2e/mock-provider.mjs`: the `m019 deep fanout hold fixture` marker, the `researchQueries` recorder, the `/__test/research-queries` endpoint, the `deep-hold-fanout-model` and the `research_search` branch of `/mcp`. `web/e2e/deep-cancel.spec.ts` is new; the two M018 specs now wait for the app's boot and poll the run status instead of reading once. |
| Tests | 7 new `deep_research.rs` tests, 2 new `search_worker.rs` tests, 1 new browser test. |

## Requirements-to-evidence matrix

### Plan §11 acceptance

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | A stop during planning, the perspective fanout, the gap fanout or the reads returns from `deep_research::run` without starting another Eggsearch or provider call; the run settles `cancelled`; no activity claims a planner failure, a provider failure, `continuing with partial evidence`, or a legacy fallback that did not run | **met** — `PlanFailure` separates the two outcomes and `run` returns `stopped(...)` at the six stop points; the legacy path is guarded at entry. Unit: `a_stop_during_planning_does_not_build_the_deterministic_plan`, `a_stop_during_the_fanout_does_not_enter_the_legacy_fallback`, `a_stopped_run_starts_no_work_after_the_stop` (9/9 new tests pass). Browser: the deep-cancel spec sees zero further `research_search` calls after the stop and no false activity. Live: run `830a5b58-45b3-4ca9-83d9-d50f256dea2d` settled `cancelled` with none of the four false activities in its event stream or the server log. |
| 2 | The browser stop test passes: Stop during a deep run's fanout leaves the run `cancelled` within 10 seconds of the click, with no `single-search fallback` and no `no sources survived discovery` activity | **met** — `web/e2e/deep-cancel.spec.ts`: "a stop during the deep perspective fanout settles the run cancelled without a fallback". The run settles `cancelled` inside the 10 s window, the fixture counts the dropped in-flight search, no further `research_search` arrives, the run's event log contains none of `single-search fallback`, `no sources survived discovery`, `continuing with partial evidence` or `planner failed`, and the owner sees `Response stopped.`. Three consecutive gate passes, 4 passed each. |
| 3 | The worker's weak-card statement is true of the scope it names: a worker that keeps a strong source from any of its queries neither prints the worker-scoped sentence nor carries the gap, while an all-weak worker still returns at most three labelled cards, prints it and carries the gap | **met** — `report_fallback_outcomes` decides over `has_strong_search_candidate`, not over one query's result set. Unit: `a_worker_that_keeps_a_strong_source_does_not_claim_none_survived` (a scripted weak-then-strong fixture) asserts the worker-scoped sentence and the gap are absent while the weak cards are still returned; `the_weak_fallback_keeps_at_most_three_labelled_cards`, `a_weak_only_search_returns_the_labelled_fallback` and `the_weak_fallback_is_unreachable_when_the_setting_is_off` stay green unchanged (30 `search_worker` tests pass). Browser: `a research worker whose search returns only weak cards returns the labelled weak fallback`. |
| 4 | With one evidence-link failure the unlinked source is absent from the cards, the model context, the audit evidence and the exported references, and the activity names the count; with no link failure the run is unchanged | **met** — `retain_linked` prunes the source before selection, so it cannot reach the reads, the cards, the context, the audit or the export. Unit: `an_unlinked_source_is_absent_from_every_surface` (a source whose `web_evidence` row was never saved, so the foreign key refuses the link) and `a_persisted_discovery_is_unchanged_without_a_link_failure`. |
| 5 | A read failure prints the count and the first bounded cause (at most 200 characters, cut on a character boundary); a read timeout keeps the timeout wording | **met** — `failure_cause` is bound through `bounded_reason` (`MAX_REASON_CHARS = 200`) and appended to the count activity; the timeout branch keeps `the source read timed out`. Unit: `a_read_failure_carries_its_cause`, `a_read_timeout_keeps_the_timeout_wording`. |
| 6 | `label_distribution` renders the same string for the same labels in every process | **met** — the distribution is built in a `BTreeMap`, so the keys are sorted. Unit: `the_label_distribution_is_sorted` asserts the exact string `"partial 1, strong 1, weak 1"` for three labels. |
| 7 | `architecture/search-integration.md`'s stop, weak-fallback and read sentences match the code, and `worker_slots` no longer carries `research_jobs`' doc comment | **met** — the three sentences were rewritten against the delivered code (`architecture/search-integration.md:101`, `:197`, `:209`); the doc comment in `main.rs` is restored to `research_jobs`. Verified by reading the rendered file and the diff. |
| 8 | No tier, budget, deadline, stage share, scorecard threshold, `is_weak`, three-card cap, label, setting, event, part, route or provider tool changes; no schema and no migration | **met** — the diff touches `crates/eggui-server/src/deep_research.rs`, `crates/eggui-server/src/search_worker.rs`, one doc comment in `crates/eggui-server/src/main.rs`, `architecture/search-integration.md` and `web/e2e/`. `crates/eggui-store`, `crates/eggui-core` and `crates/eggui-integrations` are untouched (`git diff --stat` over those paths is empty), `SCHEMA_VERSION` stays 66 and no migration was added. No new event, part, route or provider tool; the stopped run keeps the existing `cancelled` terminal state. |
| 9 | All gates in §10 pass, including the browser gate and one live stop against the real provider and a real Eggsearch 0.4.5 | **met with one recorded exception** — every §10 gate is green; see the gate table for the single load-sensitive failure in the server suite, which is a pre-existing test untouched by this work and passes in isolation. The browser gate passed three consecutive times. The live stop was run against the real provider connection and a real Eggsearch 0.4.5. |

## Gates

Run from `/Users/davidbowman/projects/eggui`. The server suite and the Playwright gate were never run
concurrently.

| Gate | Command | Result |
|---|---|---|
| Format | `cargo fmt --all -- --check` | clean — no diff |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` | clean — no warnings |
| Server suite | `cargo test -p eggui-server -- --test-threads=4` | **1159 passed; 1 failed; 10 ignored** in 557.19 s. The single failure is `memory_eval::long_horizon::long_horizon_standard` (324.94 s against its 120 s budget) — see Known risks. Run alone: `cargo test -p eggui-server --bin eggui -- --test-threads=1 memory_eval::long_horizon::long_horizon_standard` → **1 passed; 0 failed** in 57.33 s. |
| Focused — deep loop | `cargo test -p eggui-server --bin eggui -- --test-threads=4 deep_research::tests` | 36 passed; 0 failed (4.25 s) |
| Focused — worker | `cargo test -p eggui-server --bin eggui -- --test-threads=4 search_worker` | 30 passed; 0 failed (7.41 s) |
| The nine new tests | `cargo test -p eggui-server --bin eggui -- --test-threads=4 <the nine names>` | 9 passed; 0 failed (3.66 s) |
| Web types + svelte | `npm --prefix web run check` | `check:client-api-types` passed; svelte-check found **0 errors and 0 warnings** |
| Web units | `npm --prefix web run test` | **123 files, 1177 tests passed** (23.95 s) |
| Web build | `npm --prefix web run build` | **✓ built in 6.59 s** (the chunk-size advisory only) |
| Browser gate | the §10 Playwright command, on ports 4287–4290 | **4 passed** in 14.1 s, 16.8 s and 15.4 s over three consecutive passes |
| Live stop | one deep run against the real provider and a real Eggsearch 0.4.5 | cancelled in under 0.5 s; 0 evidence rows; no legacy activity |

The nine new tests, by name:

```
deep_research::tests::a_stop_during_planning_does_not_build_the_deterministic_plan ... ok
deep_research::tests::a_stop_during_the_fanout_does_not_enter_the_legacy_fallback ... ok
deep_research::tests::a_stopped_run_starts_no_work_after_the_stop ... ok
deep_research::tests::a_read_failure_carries_its_cause ... ok
deep_research::tests::a_read_timeout_keeps_the_timeout_wording ... ok
deep_research::tests::an_unlinked_source_is_absent_from_every_surface ... ok
deep_research::tests::a_persisted_discovery_is_unchanged_without_a_link_failure ... ok
search_worker::tests::a_worker_that_keeps_a_strong_source_does_not_claim_none_survived ... ok
search_worker::tests::the_label_distribution_is_sorted ... ok
```

Browser gate command:

```sh
cd web && EGGUI_E2E_PORT=4287 EGGUI_MOCK_PROVIDER_PORT=4288 EGGUI_WIDGET_PORT=4289 \
  EGGUI_FIXTURE_PLUGIN_PORT=4290 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m019 \
  EGGUI_E2E_DATA_DIR=target/e2e-data-m019 \
  npx playwright test e2e/deep-cancel.spec.ts e2e/search-integrity.spec.ts e2e/research-fallback.spec.ts --reporter=line
```

## The stop, in the browser

`web/e2e/deep-cancel.spec.ts`, "a stop during the deep perspective fanout settles the run cancelled
without a fallback". The mock provider holds a marked perspective query open, so the stop lands while the
fanout is in flight rather than after the run has finished.

1. The spec waits until the fixture has received the marked query, so the run is searching.
2. It clicks `Stop response` and records the click time.
3. The run must settle `cancelled` inside 10 s of the click. It does, on every pass.
4. The fixture counts the search the server dropped mid-flight (it holds the call for eight seconds, so
   only a dropped call can end the fanout early). The count is greater than zero.
5. No further `research_search` reaches the fixture after the drop.
6. The run's event log contains none of `single-search fallback`, `no sources survived discovery`,
   `continuing with partial evidence` or `planner failed`.
7. The owner sees `Response stopped.` in the app's live region.

The browser test asserts the **absence** of the false activities and the dropped-call proof. It does not
assert the presence of the stop activity, because the stop activity is written after the run's terminal
`cancelled` event and the SSE stream has already ended — see Known risks.

## The stop, live

Real provider, real Eggsearch 0.4.5, no fixtures. The server was rebuilt from this tree
(`CARGO_TARGET_DIR=/private/tmp/live-target2 cargo build -p eggui-server --bin eggui`) and restarted with
`RUST_LOG=info`, no `EGGUI_*` environment override, bound to `127.0.0.1:4173`. The Eggsearch instance
was the real one on `127.0.0.1:11320` (`/healthz` → 200). The provider connection was the real one,
`419fe9c2-dc47-4bca-ae3a-52274ce6a91b`, model `deepseek-v4.1-flash`; only ids and names were read, never
any credential file.

Five deep runs were stopped against the live stack; all five settled `cancelled`.

| Run | Conversation | Where the stop landed | Evidence rows | Messages |
|---|---|---|---|---|
| `8200057f-d152-4377-b9ae-00235acd88e7` | `da884281-…` | after the fanout, in the legacy path — the cancel arrived too late to be a stop | 10 | 1 |
| `4c6af235-48fb-4294-88dd-ed71aaa236c8` | `9abcfe76-…` | `stage=during planning` | 0 | 1 |
| `830a5b58-45b3-4ca9-83d9-d50f256dea2d` | `f52207d4-…` | `stage=during the perspective fanout` | 0 | 1 |
| `b9fe3fce-be5c-4fac-8f2b-929fc3a6b084` | `f3cd7d7c-…` | after the fanout had already read — too late to be a stop | 56 | 1 |
| `cb9ad0fd-ac85-4239-ad1d-5a3d8d097f2d` | `69a6a008-…` | after the fanout had already read — too late to be a stop | 50 | 1 |

The run that is the acceptance evidence is `830a5b58-45b3-4ca9-83d9-d50f256dea2d`, prompted
"@deepresearch How do Rust async runtimes handle cancellation in 2026?".

Server log:

```
2026-12-07T07:13:32.643670Z  INFO eggui::deep_research: deep research planner request completed
  run_id=830a5b58-45b3-4ca9-83d9-d50f256dea2d stage="planner" planner_ms=28110
  planner_input_tokens=352 planner_output_tokens=2456
2026-12-07T07:13:32.645481Z  INFO eggui::deep_research: deep research planner completed
  run_id=830a5b58-45b3-4ca9-83d9-d50f256dea2d planner_queries=10 planner_questions=7
2026-12-07T07:13:35.316169Z  INFO eggui::deep_research: deep research run stopped
  run_id=830a5b58-45b3-4ca9-83d9-d50f256dea2d stage=during the perspective fanout
```

Run record: `status: cancelled`, `last_sequence: 3`, `created_at_ms: 1796627584391` (07:13:04.391),
`updated_at_ms: 1796627615313` (07:13:35.313) — the run settled in the same second the stop was logged,
under 0.5 s after the cancel was posted.

Event stream (`GET /api/v1/runs/830a5b58-45b3-4ca9-83d9-d50f256dea2d/events?after=0`), in full:

```
{"type":"tool_activity","phase":"planning","label":"Deep research · planning perspectives · deadline 20 min"}
{"type":"tool_activity","phase":"searching","label":"Deep research · searching 10 perspectives · 28s elapsed"}
{"type":"cancelled"}
```

Zero occurrences of `single-search fallback`, `no sources survived discovery`, `continuing with partial
evidence` and `planner failed`. `GET /api/v1/conversations/f52207d4-e4af-4d44-b864-33e8c292007a/evidence`
returns `[]` — **0 evidence rows**. `GET …/messages` returns **1 message**, the user's turn; no assistant
turn was committed.

## Migration and compatibility

None. No schema, no migration, no portable-format change; `SCHEMA_VERSION` stays 66 and the store crate is
untouched. The `research` bundle keeps its shape: the worker-scoped statement is a `gaps` string and the
per-search wording is a `tool_activity` label, so no client or store contract moves. A stopped run keeps
the existing `cancelled` terminal state and the existing run-state contract. The citation-set change is
internal to a run: with no link failure it is a no-op, and with one it can only remove a source the export
could not resolve. The read-cause text is additive inside an existing activity label.

## Known risks

- **The stop activity is written after the terminal `cancelled` event, so the SSE stream never delivers
  it.** The run settles `cancelled` and the stream ends; the stop activity lands in the store afterwards.
  The evidence for a stop is therefore the server log line, the stored activity and the unit tests — not
  the live stream. Fixing this would mean changing the run-state contract, which the plan forbids
  (§12), so it stays a recorded limitation. The browser test asserts the absence of the false activities
  rather than the presence of the stop activity for exactly this reason.
- **The app creates a conversation for itself when a message is sent before a route-selected conversation
  has loaded.** At the M019 baseline, `web/src/lib/app-state.svelte.ts:3433` created a new conversation when
  `selectedConversationId` was empty, and `web/src/App.svelte:53-57` applied a route change only after the
  app had finished booting. This was a pre-existing product race, not M019 behaviour: it was diagnosed
  while the browser gate flaked and it was untouched by this plan. The M019 fix was made in the test
  harness — the specs now wait for the app's boot (`.app-shell[aria-busy="false"]`) and for the
  conversation load before the first message goes out. **Chat M021 corrected the race in the product on
  2026-12-08**: the router publishes the route synchronously and a send follows the route it names, so
  an owner who sends a message on a cold, deep-linked conversation no longer lands it on a different
  conversation. See the [Chat M021 closure record](../chat/021-status.md).
- **`memory_eval::long_horizon::long_horizon_standard` is load-sensitive.** It is a wall-clock timing
  test in `crates/eggui-server/src/memory_eval/long_horizon.rs`, untouched by this work. Under the
  parallel server test run it took 324.94 s against its 120 s budget and failed; run alone on the same
  machine it took 57.33 s and passed. The same failure was recorded against M018 on this machine (302.95 s
  under load, 47.78 s alone). It makes the full server gate machine-dependent, and it is the only
  non-green line in the gate table.
- **The browser gate's stability is inferred, not proven.** The stop test passed three consecutive times
  and the underlying race was diagnosed and fixed in the harness, but the race itself was never caught in
  the act by the test — it was caught by instrumenting the browser.
- **The worker-scoped wording is `no strong card survived in this worker`, not the plan's `no strong
  source survived`.** The plan's §6.2 wording names a "source"; the code's existing vocabulary for this
  filter is "card" (the same word the per-search wording and the `weak` label already use), so the
  worker-scoped sentence was written in that vocabulary. The behaviour the plan asks for is unchanged.
- **The upstream grading vocabulary behind the all-weak traces cannot be observed from this tree.** This
  is inherited from M018 and is unchanged: the filter, `is_weak` and the three-card ceiling are the same
  rules, and M019 only changes the scope of the statement about them.

## Deviations and assumptions

1. **The stop covers two entry guards in addition to the four plan stages.** `run` also checks the
   receiver before discovery starts and `run_legacy` refuses at entry, so a stop cannot slip past the
   stage list into the legacy path. The plan's acceptance item 1 asks for this behaviour without naming
   the two guards; both are recorded as separate stage phrases.
2. **The stop stage is written as a phrase, not a noun.** The activity reads `Deep research · stopped
   during planning`, so the stage names itself in the sentence.
3. **The worker-scoped sentence is emitted once, after all searches.** Deciding it per search would repeat
   a worker-level claim on every query. The decision is taken over the worker's accumulated
   filter-kept search results, and the per-search wording is kept for the individual searches.
4. **"Strong candidate" means a filter-kept search result.** The deterministic target resolver can add an
   unmarked candidate even when every search result is weak, so the decision is taken over the filter's
   kept results rather than over the candidate map as a whole.
5. **The citation set is filtered more than `select_sources`.** Filtering only at selection would leave
   the unlinked source in the model's context; it is pruned from `discovery.sources` so it is never read,
   carded, quoted or exported. `insert_run_evidence` is an `INSERT OR IGNORE`, so a source that was
   linked but never read cannot be counted twice.
6. **The e2e flake was fixed in the test harness, not in the product.** The product race is pre-existing
   and is recorded as a known risk rather than fixed inside this milestone.

## Handoff

Integration M018's other twelve acceptance items stay met, and its closure record is annotated by this
plan rather than rewritten: item 8 moves from "not met as written" to met, the "A live cancellation of a
deep run" bullet under *Not run* is struck, and the *Acceptance status* section moves from
`conditionally closed` to `closed`. The M008 scorecard re-run remains the next step in this line and is
unaffected by this plan.

## Acceptance status

**Closed.** All nine acceptance items are met. A stop during planning, the perspective fanout, the gap
fanout or the reads returns from the deep loop at once, starts no further provider or Eggsearch call, and
writes one activity naming the stage that was stopped; the run settles `cancelled` and claims no planner
failure, no provider failure, no partial-evidence continuation and no fallback that did not run — proven
in the browser and against the real provider and a real Eggsearch 0.4.5. The worker's weak-card statement
is true of the worker that makes it. The audit, the model context and the export name one citation set. A
read failure names its bounded cause. The label distribution is deterministic. The architecture sentences
match the code. No tier, budget, deadline, stage share, scorecard threshold, `is_weak`, three-card cap,
label, setting, event, part, route or provider tool changed, and no schema and no migration were added.
