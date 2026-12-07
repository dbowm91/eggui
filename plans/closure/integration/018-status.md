# Integration M018 — Search and deep-research evidence integrity: closure record

Status: **closed**, 2026-12-07, at schema 66. No schema change and no migration. Acceptance item 8 was corrected by [M019](../../implementation/integration/019-m018-corrective-cancellation-and-trace-truth.md), which is closed with its own [closure record](019-status.md): the 2026-12-07 review of `b31f41b` found that a stop during planning or the perspective fanout continued into the deterministic plan and the legacy single-search fallback, so the run kept working and wrote two activities that describe failures that did not happen. M019 made the stop a stop and closed that item. A run that already
holds evidence is no longer failed because a `research` subagent returned nothing; every lost
perspective, read, worker fallback and verifier failure names its cause; every generated query is
keyword-shaped and self-contained; a report that was not verified says so in its body, its PDF and its
Markdown export; the writing stage and the provider drain are bounded by the run deadline; stop reaches
the deep loop; and the two copies of the retrieval policy are now one.

Plan: [018-search-and-deep-research-evidence-integrity](../../implementation/integration/018-search-and-deep-research-evidence-integrity.md).
Source roadmap: [integration-roadmap](../../subsystems/integration-roadmap.md).
Authority: [ADR-0013](../../adrs/ADR-0013-exhaustive-deep-research.md) (stage reserves, the verifier and
the repair contract), [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(ordinary-chat budgets, the deterministic filter and the degraded fallback),
[ADR-0037](../../adrs/ADR-0037-eggsearch-0-4-5-canonical-fetch-and-model-facing-knowledge-brief.md) and
[ADR-0007](../../adrs/ADR-0007-academic-deep-research-pdf-reports.md).

Baseline: `e4d73e6` (branch `feat/reconcile-agent-web-memory-20261122`). The plan was promoted
`proposed → ready` in `b3d12b8`. Corrective to [Integration M008](008-status.md) (closing, scorecard
shortfall) — it does not close M008 and does not change its thresholds — and to M009–M011 (closed).

## What changed

| Area | Change |
|---|---|
| Query policy | New `crates/eggui-server/src/query_terms.rs`: one copy of the query-shaping policy — `keyword_query`, `keyword_terms`, `needs_keyword_rewrite`, `MAX_QUERY_WORDS = 16`, `MAX_TERM_CHARS = 48`. |
| Worker retrieval | `crates/eggui-server/src/search_worker.rs`: `normalise_query` wired into the planner queries, the worker's own question and the assessor `next_queries`; the worker's weak-card fallback is reachable (`weak_fallback_cards`, `mark_weak_fallback`, `label_distribution`) under the same three-card cap, the same `weak` label and the same `degraded_fallback_enabled` setting the main handler reads; a transport failure is distinguished from an empty result set; three fallbacks moved from `error` to `warn`; `fallback_assessment` returns `missing`. |
| Budgets | `crates/eggui-server/src/web_search.rs`: `ResearchBudget::standard.subagent_share` 4 → 16 and `thorough.subagent_share` 12 → 24, so the runtime share and the struct agree. |
| Deep loop | `crates/eggui-server/src/deep_research.rs`: the cancel receiver is a parameter of `run` and reaches the planner, the fanout, the gap fanout and the reads; `provider_failure`, `bounded_reason` (200 chars) and `bounded_query` (300 chars) name and bound every cause; `REPAIR_TIMEOUT_SECS` 120 → 60 per ADR-0013; gap queries are built from the plan and the rubric, never from the raw user question; perspective failures read "{failures} of {planned} perspective searches failed — {reason}; continuing with partial evidence"; the read shortfall, the card shortfall and the evidence-link result are reported. |
| Run loop | `crates/eggui-server/src/main.rs`: `EmptyResearchDecision` decides from the run's own state — a run that holds evidence continues with a gap and a `warn` activity, a run that holds nothing fails with a message naming the workers and the providers; the verification window is split deterministically (`verification_split`), the repair runs whenever the audit flags claims, the verifier context is bounded and the cut disclosed (`bound_verifier_context`, 60,000 chars), the provider drain is bounded by the run deadline in every case (`provider_round_budget`), the fetch slots divide by the fetch constant (`worker_slots`), and the merged coverage pair and the escalation inputs are recorded (`research_coverage_pair`, `record_coverage_escalation`). |
| Delivery | `crates/eggui-server/src/research_paper.rs`: `verification_notice` / `with_verification_notice` put the status, the issue count and what was not checked into the report body, the PDF and the Markdown export. |
| Docs | `architecture/search-integration.md` (11 edits: the worker's weak-fallback parity, the `warn` phase for expected fallbacks, the share and slot arithmetic, the WP1 decision, gap queries, the verifier bound, the writing deadline, the per-run ceiling, the repair cap, the bounded drain). |
| Fixture and browser gate | `web/e2e/mock-provider.mjs` gained worker-stage fixtures driven by the worker's own system prompts, a `/__test/search-queries` endpoint and three worker models; `web/e2e/search-integrity.spec.ts` and `web/e2e/research-fallback.spec.ts` are new. |
| Tests | 7 new `main.rs` tests, 7 new `deep_research.rs` tests, 6 new `search_worker.rs` tests, 3 new `research_paper.rs` tests, 2 updated drifted expectations, 1 updated web unit test and 3 browser tests. |

## Requirements-to-evidence matrix

### Plan §10 acceptance

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | A run that already holds evidence answers normally when a later research worker returns no evidence; no `search_provider_failed`; the evidence rows stay linked | **met** — live case B1 (below): the run completed with no `failed` event and cited the earlier rows. Unit: `an_empty_research_result_fails_only_when_the_run_holds_no_evidence`. Browser: `a research worker that returns nothing does not fail a run that already holds evidence`. |
| 2 | A run that gathers no evidence at all still fails, with a message that names the workers and the providers | **met** — live case B2: event `failed` with code `search_provider_failed` and the message "The research workers failed and produced no evidence, and no search provider returned a usable result." Browser: `a run that gathers no evidence at all fails and names both causes`. |
| 3 | Every perspective-search, read, worker fallback and verifier failure names its cause, bounded to 200 characters; the count agrees with the subject | **met** — `bounded_reason` caps at 200 characters (`a_failure_reason_is_bounded_to_two_hundred_characters`); `provider_failure` carries the provider's code and message (`a_provider_failure_carries_the_code_and_the_message`). Live: the worker wrote "Search failed · Eggsearch MCP is unavailable."; the deep run wrote "read 22 of 46 sources; 24 could not be fetched"; the perspective failure reads "{n} of {planned} perspective searches failed — {reason}". |
| 4 | No gap-round, worker-planner or fallback query contains the user's question; every issued query is keyword-shaped and stands alone | **met** — one helper (`query_terms`) is wired into `normalise_query` and the deterministic plan. Live: the worker's queries were "Node.js latest stable release version date" and "Node.js LTS version release notes 2026"; the deep gap queries were "WebGPU compute failures bugs security limitations production issues security vulnerabilities". Unit: `a_gap_query_is_built_from_the_plan_and_not_from_the_user_question`, `a_deterministic_plan_never_repeats_the_user_question`, `the_worker_never_issues_the_users_question_as_a_search`, `a_conversational_query_is_rewritten_into_keyword_shape`, `fallback_plan` uses `keyword_query`. |
| 5 | A deep run whose audit fails delivers a report whose body, PDF and Markdown export each state the status and the issue count | **met** — live case D: the chat body opens with "Report status: draft. This report is not verified; the claims in this report are not confirmed. The citation audit found 4 unresolved issues.", and the same sentence is in the PDF (line 36 of the extracted text) and in the Markdown export (byte offset 114). Unit: `failed_audit_notice_names_the_issue_count_and_is_idempotent`, `prepare_report_adds_notice_to_markdown_export_and_pdf_body`, `with_verification_notice_leaves_verified_body_unchanged`, `verified_report_with_a_passing_audit_has_no_notice`. |
| 6 | A deep run whose verifier is unavailable still attempts the bounded repair when the audit flags claims | **met** — live case D: after "verification pass unavailable; using draft" the run wrote "citation audit found 4 issues; attempting one bounded repair". The gate `verification == Verified` on the repair was removed; the repair runs whenever `!final_audit.passed`. Unit: `repair_budget_is_min_of_one_minute_and_the_verification_reserve`, `the_verification_reserve_fits_both_stages_at_the_minimum`. |
| 7 | A deep run that cannot meet the 64-card floor says so in the activity and in the brief | **met in code, not observed live** — the shortfall is a `warn` activity and the brief repeats it. The live deep run met the floor (77 cards from 30 reads), so the shortfall text did not fire there. See Not run. |
| 8 | A deep run stopped during discovery stops its retrieval promptly and settles as `cancelled` | **met — corrected by [M019](../../implementation/integration/019-m018-corrective-cancellation-and-trace-truth.md)**, which is closed with its own [closure record](019-status.md). A stop is now a stop: `PlanFailure` separates a stopped planner from a failed one, `run` returns the stopped outcome at six points, and `run_legacy` refuses at entry, so a stopped run starts no further provider or Eggsearch call and claims no planner failure, no provider failure, no `continuing with partial evidence` and no fallback that did not run. Unit: `a_stop_during_planning_does_not_build_the_deterministic_plan`, `a_stop_during_the_fanout_does_not_enter_the_legacy_fallback`, `a_stopped_run_starts_no_work_after_the_stop`. Browser: `a stop during the deep perspective fanout settles the run cancelled without a fallback`. Live: run `830a5b58-45b3-4ca9-83d9-d50f256dea2d` against the real provider and a real Eggsearch 0.4.5 settled `cancelled` in under half a second with 0 evidence rows and none of the four false activities. |
| 9 | All gates in §9 pass, including the browser gate and the live acceptance runs | **met, with one recorded load-sensitive failure** — see Gates. |
| 10 | A `research` worker whose search returns only weak cards returns a labelled weak fallback of at most three cards and says no strong card survived; with the setting off it returns nothing and says why | **met** — live case C: "3 weak sources; no strong card survived · labels: weak 8" (twice) and "8 results · 1 kept · 7 dropped (weak 7)". Unit: `the_weak_fallback_keeps_at_most_three_labelled_cards`, `a_weak_only_search_returns_the_labelled_fallback`, `the_weak_fallback_is_unreachable_when_the_setting_is_off`, `the_label_distribution_counts_the_relevance_labels`. Browser: `a research worker whose search returns only weak cards returns the labelled weak fallback`. |
| 11 | An ordinary run whose provider stream outlives the run deadline is cut at the deadline and commits its partial with the deadline gap | **met** — `provider_round_budget` bounds every provider round by the run deadline, not only when less than the provider timeout remains. Unit: `a_provider_round_is_bounded_by_the_run_deadline`. No live stream overrun was observed; see Not run. |
| 12 | An assessor outage produces a `missing` coverage row, and the escalation trigger is not made less likely by it | **met** — `fallback_assessment` returns `status: "missing"`; the trigger weighs every coverage row in the denominator and only `covered` rows in the numerator. Unit: `a_missing_coverage_row_weighs_like_a_partial_row`, `the_coverage_escalation_is_a_single_step_to_thorough`. Live case C: "Assessor fallback · using filtered sources" (phase `warn`) followed by "Coverage · 0 covered · 0 partial · 1 missing". |
| 13 | The documented per-run search ceiling matches the arithmetic the server runs, and the fetch slots are divided by the fetch constant | **met** — `worker_slots(share, used, per_worker)` divides by the fetch constant; `ResearchBudget` shares are 16/24, matching the runtime; `architecture/search-integration.md` states the real per-run ceiling (22 Standard, 44 Thorough). Unit: `the_fetch_slots_are_divided_by_the_fetch_constant`; the `ResearchBudget` share assertions in `web_search.rs` were updated. |

### Plan §4 invariants

| Invariant | Evidence |
|---|---|
| The deterministic filter and its trace are unchanged; `is_weak` is not relaxed | No change in `filter_evidence` or `is_weak`. The worker reads `outcome.degraded` — the set the filter already produced — and never adds it to `kept`; the trace still counts the card as dropped ("8 results · 0 kept · 8 dropped (weak 8)") and the fallback is labelled `weak`. |
| The worker honours the same cap of three and the same label as the main handler | `weak_fallback_cards` applies the main handler's cap; `the_weak_fallback_keeps_at_most_three_labelled_cards` asserts three. |
| The deep clock keeps its stage shares and its absolute boundaries | No stage share changed. The writing deadline and the provider round budget bound what a stage may overrun, they do not move a boundary. |
| A verified report stays `verified`, and the rules that make it `verified` are unchanged | `verified` now requires the verifier to have run **and** the audit to have passed **and** the writing deadline not to have been reached. The first two are the plan's rules; the third is the plan's §5.8 requirement that a deadline-cut draft says it is unverified. `verified_report_with_a_passing_audit_has_no_notice` and `with_verification_notice_leaves_verified_body_unchanged` assert the verified body is untouched. |
| The repair may not add sources or citation IDs | The repair path was not changed; only the gate that decided whether it runs. |
| The deep loop still never receives `research` or `knowledge_brief`; the ordinary loop still never receives `research_search` | The surface masks were not touched. |
| No secret, endpoint or credential crosses the frontend boundary | The notice carries the status and the issue count only; no endpoint or credential is read into it. |
| Every provider round is bounded by the run deadline | `provider_round_budget` is applied to the drain in every case, and the WP10 drain is wrapped in the run deadline unconditionally. |

### Plan §7 concurrency, crash, cancel and error semantics

| Semantics | Evidence |
|---|---|
| A run that holds evidence never fails because a subagent returned nothing | `empty_research_decision` reads the run's own search and fetch state; the check runs after the merge, so two concurrent subagents cannot change the answer. Live case B1 and the unit test both show it. |
| The cancel receiver reaches the loop | `deep_research::run(..., cancel)` and `cancellable` in every stage; three unit tests cover the cancelled, uncancelled and mid-flight cases. |
| A deadline is a start gate and a bound | `verification_split` gives the verifier `min(180 s, two thirds of the window)` and the repair the rest, so both fit at the 600-second minimum (`the_verification_reserve_fits_both_stages_at_the_minimum`). |
| Every failure keeps its cause | `provider_failure`, `bounded_reason` and the activities above. |
| A crash leaves the run recoverable | Unchanged: a restart reaps a running run as `interrupted`. |
| Concurrency inside the deep loop is unchanged | The fanout stays at five concurrent searches with a 30-second cap and the gap fanout at four. |
| The weak-card fallback does not change what is kept | See the invariants table. |

## Gates (this tree)

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test -p eggui-server -- --test-threads=4` | 1150 passed, 1 failed, 10 ignored (511.29 s) — the failure is `memory_eval::long_horizon::long_horizon_standard`, which took 302.95 s against a 120 s wall-clock budget. It is a load-sensitive timing test in `crates/eggui-server/src/memory_eval/long_horizon.rs`, untouched by M018, and it passes in isolation (`cargo test -p eggui-server memory_eval::long_horizon::long_horizon_standard` → 1 passed in 47.78 s). See Known risks. |
| `npm --prefix web run check` | 0 errors, 0 warnings |
| `npm --prefix web run test` | 123 files, 1,177 tests passed |
| `npm --prefix web run build` | built in 6.47 s |
| `npx playwright test e2e/search-integrity.spec.ts e2e/research-fallback.spec.ts` (from `web/`) | 3 passed (10.2 s) |

## Live acceptance runs

All runs used the rebuilt M018 binary (`CARGO_TARGET_DIR=/private/tmp/live-target2 cargo build -p eggui-server --bin eggui`,
served on `127.0.0.1:4173`), the real provider connection `419fe9c2-dc47-4bca-ae3a-52274ce6a91b` ("ocg", model
`muse-spark-1.3-contributor`) and a real Eggsearch 0.4.5 MCP server on `127.0.0.1:11320`. Every run's event
stream, stored messages and evidence-row count are recorded below.

### Case A — an ordinary chat that searches, fetches and answers

Run `0ec13498-6667-41df-aad3-63468f2ae28f`, conversation `fa3e669d-bcb7-4ec6-a2bb-b4b37d5cb6a4`, 86 events, status
**completed**. Prompt: "What is the current stable release of Node.js, publication date, and headline changes?"

The trace shows the discovery load, three `web_search` rounds, the degraded label
"8 results · 0 kept · 3 weak fallback · 8 dropped (weak 8)" and six `fetch` rounds on nodejs.org and github.com.
The stored answer cites Node.js v26.14.0 'Lithium' (LTS), published 2026-11-30. The conversation holds
**11 evidence rows, 5 with content snapshots**.

### Case B1 — a run that holds evidence when the research worker returns nothing (acceptance 1)

Run `a5fb5691-8fbf-4165-80b5-fceb037de789`, conversation `c508496b-8001-442d-8655-c2f8c15317eb`, 141 events, status
**completed**. The Eggsearch server was stopped immediately before the `research` call was dispatched, so the
worker's searches failed at the transport level while the run's own evidence had already been gathered.

```
EV 8  [tool_activity] phase=search  :: current stable Node.js release version
EV 9  [tool_activity] phase=filter  :: 10 results · 3 kept · 7 dropped (weak 7)
EV 13 [tool_activity] phase=fetch   :: nodejs.org
EV 15 tool_calls_ready               :: research dispatched — the search provider was cut here
EV 27 [tool_activity] phase=search   :: latest LTS stable release version and date · Search failed · Eggsearch MCP is unavailable.
EV 57 [tool_activity] phase=error    :: latest LTS stable release version and date · Research worker produced no evidence
EV 60 [tool_activity] phase=warn    :: The research workers returned no evidence; answer from the evidence gathered earlier or state the limitation.
EV 141 [completed]
```

The run has **no `failed` event** and completed with an answer that cites the earlier rows
(`src_60133dda5db830a0`, `src_7362832374ef0912`, `src_fetch_6b2ac069134fd9f0`). The conversation holds
**4 evidence rows, 1 with a content snapshot**. The `error` phase stays on the per-aspect "produced no
evidence" activity — that work was really lost — while the run-level decision is a `warn` and a gap.

### Case B2 — a run that holds no evidence at all (acceptance 2)

Run `b34c5c24-a445-4d89-9e43-efa4abcb6996`, conversation `a145c609-905a-42f9-8880-40041c4518b6`, status **failed**.
With the search provider down for the whole turn, every worker search failed and the run gathered nothing:

```
EV 15 [tool_activity] phase=search  :: latest LTS stable release version and date · Search failed · Eggsearch MCP is unavailable.
EV 51 [failed] code=search_provider_failed :: The research workers failed and produced no evidence, and no search provider returned a usable result.
```

The message names both causes, as the plan requires.

### Case C — the research worker against weak cards only (acceptance 10 and 12)

Run `7ba49ca7-9620-4e40-a3f6-0a183b876448`, conversation `a145c609-905a-42f9-8880-40041c4518b6`, 181 events, status
**completed**. Prompt: "Use the research tool to find out what the current stable release of Node.js is and what
changed in it, please?" The real Eggsearch returned eight all-weak cards for these queries.

```
EV 15 [tool_activity] phase=filter  :: LTS status and support schedule · 8 results · 0 kept · 8 dropped (weak 8)
EV 16 [tool_activity] phase=filter  :: LTS status and support schedule · 3 weak sources; no strong card survived · labels: weak 8
EV 27 [tool_activity] phase=filter  :: Major changes and new features in latest stable release · 8 results · 1 kept · 7 dropped (weak 7)
EV 50 [tool_activity] phase=warn   :: LTS status and support schedule · Assessor fallback · using filtered sources
EV 51 [tool_activity] phase=assess :: LTS status and support schedule · Coverage · 0 covered · 0 partial · 1 missing
EV 53 [tool_activity] phase=plan   :: Extending research · thorough budget
```

Before this change the same situation dropped the eight weak cards inside the worker and returned an empty
bundle. The worker now keeps three labelled weak cards and says that no strong card survived; the assessor
outage is a `warn`; the coverage row is `missing`, not `partial`; and the escalation to the thorough tier still
fires. Every query the worker issued was keyword-shaped: "Node.js latest stable release version date",
"Node.js LTS version release notes 2026", "Node.js stable release changelog new features". The conversation
holds **18 evidence rows, 3 with content snapshots**, and the answer cites the fetched pages.

### Case D — a deep-research run (acceptance 5 and 6)

Run `ef251927-6fc5-4bab-8ef6-8be6df164956`, conversation `4672760f-4126-4459-a8ec-5d91cf1bbbbb`, 1,613 events, status
**completed**. Prompt: "Compare the current state of WebGPU compute support in Chrome, Firefox and Safari, and say
what a small team should expect in production today."

```
EV 1    [tool_activity] phase=planning :: Deep research · planning perspectives · deadline 20 min
EV 3    [tool_activity] phase=reading  :: Deep research · reading 46 sources · 24s elapsed
EV 4    [tool_activity] phase=warn     :: Deep research · read 22 of 46 sources; 24 could not be fetched
EV 5    [tool_activity] phase=gap      :: Deep research · filling 4 evidence gaps (round 1) · 31s elapsed
EV 9    [tool_activity] phase=cards    :: Deep research · selecting relevance-ranked passages from 30 reads
EV 11   [tool_activity] phase=cards    :: Deep research · prepared 77 evidence cards from 30 reads · 52s elapsed
EV 1607 [tool_activity] phase=auditing :: Deep research · auditing 95 claims (2 flagged)
EV 1608 [tool_activity] phase=verifying :: Deep research · verifying claims and references · evidence context cut to 60000 characters (21097 characters not shown)
EV 1609 [tool_activity] phase=error    :: Deep research · verification pass unavailable; using draft
EV 1610 [tool_activity] phase=auditing :: Deep research · citation audit found 4 issues; attempting one bounded repair
EV 1611 [tool_activity] phase=auditing :: Deep research · citation audit failed (4 issues)
EV 1612 [tool_activity] phase=report   :: Deep research · rendering academic PDF report
```

The announced source count and the read count now agree (46 announced, 22 read, 24 named as unfetched). The
verifier's context cut is disclosed. The verifier failed with a named cause — the server log reads
`The report provider request failed. [provider_malformed_response]: The provider returned an unsupported or
malformed response.` — and **the bounded repair ran anyway**, because the audit flagged claims. The delivered
report carries the notice in all three places:

| Delivery | Notice |
|---|---|
| Chat body | "Report status: draft. This report is not verified; the claims in this report are not confirmed. The citation audit found 4 unresolved issues." |
| PDF (317,405 bytes) | the same sentence, at line 36 of the extracted text |
| Markdown export (34,445 bytes) | the same sentence, at byte offset 114 |

The conversation holds **80 evidence rows, 30 with content snapshots**. The gap queries in this run were
self-contained — "WebGPU compute failures bugs security limitations production issues security vulnerabilities"
and "independent WebGPU compute shader benchmark Chrome Firefox Safari changelog release notes" — not the
user's question.

## Not run

- **The 64-card shortfall path in a live deep run.** The live run prepared 77 cards from 30 reads and met the
  floor, so the shortfall activity and the repeated brief line did not fire live. Both are implemented and
  covered by the deep-loop unit tests.
- **A live cancellation of a deep run — now run, under M019.** The cancel receiver is threaded into the
  planner, the fanout, the gap fanout and the reads and three unit tests drive the cancelled, uncancelled and
  mid-flight cases, but at the time of this record no live run was stopped from the UI during discovery. The
  2026-12-07 review showed this is not only untested but wrong: a stopped planner and an all-cancelled fanout
  fall through to the legacy path. M019 fixed that and the live stop is recorded in its own closure record:
  run `830a5b58-45b3-4ca9-83d9-d50f256dea2d` against the real provider and a real Eggsearch 0.4.5 settled
  `cancelled` in under half a second, with 0 evidence rows and none of the four false activities. See
  [M019's closure record](019-status.md).
- **A live provider stream that outlives the run deadline.** No stream overrun was observed in the live runs;
  the bound is unit-tested (`a_provider_round_is_bounded_by_the_run_deadline`).
- **The full browser suite.** The plan's browser gate is the two M018 specs; the rest of the suite was not
  re-run against this tree.
- **`cargo test --workspace`.** The plan's gate is `cargo test -p eggui-server`, which is what ran.

## Known risks

- **The upstream grading vocabulary behind the all-weak traces cannot be observed from this tree.** Eggsearch
  0.4.5 labels an informational result set `weak`/`low`, and `is_weak` requires all three conditions, so the
  strong set is empty for these queries. This milestone makes the ceiling visible; it does not change it.
  Relaxing the rule stays an ADR-0009 and A001 question.
- **24 of 46 announced reads could not be fetched in the live deep run.** The run now names the difference
  instead of announcing a count it never reached, but the cause is inside Eggsearch and is not fixed here.
- **The verifier bound is a fixed 60,000 characters.** `ModelDescriptor` carries no context-window size, so the
  conservative constant is used and the cut is disclosed in the `verifying` activity rather than hidden.
- **The repair is capped at 60 seconds and may not resolve every flagged claim.** When it does not, the report
  stays a draft and says so on the page the owner reads.
- **`memory_eval::long_horizon::long_horizon_standard` is load-sensitive.** Under the parallel server test run
  it took 302.95 s against a 120 s budget and failed; alone it took 47.78 s and passed. It is a wall-clock
  timing test in `crates/eggui-server/src/memory_eval/long_horizon.rs` and is untouched by this work, but it
  makes the full server gate machine-dependent.

## Deviations and assumptions

1. **The two-thirds escalation trigger was corrected in the plan before the code.** The plan's E20 and §5.12
   said the trigger counts every coverage row in the denominator and only `covered` rows in the numerator, so a
   `partial` row and a `missing` row weigh alike. The implementation follows the corrected text: the worker's
   fallback verdict became `missing` (honest), and the trigger moved in neither direction.
2. **`REPAIR_TIMEOUT_SECS` moved from 120 to 60.** ADR-0013 records a 60-second repair; M013 aligned the code
   to the documentation only. M018 reconciles the code with the ADR, which reverses M013's change and required
   `architecture/search-integration.md` to be updated.
3. **`deep_research::run` gained exactly one parameter** — `cancel: &mut tokio::sync::watch::Receiver<bool>`,
   as its final parameter — and `DeepResearchOutcome` kept its fields.
4. **The live WP1 case required the search provider to be cut mid-run.** Eggsearch does not expose a way to
   fail one worker's searches while the run's own searches succeed, so the MCP server was stopped by hand
   immediately before the `research` call was dispatched (case B1) and kept down for the whole turn (case B2).
   The server was restarted with its original command line and is back up; the readiness probe reads
   "Web search is ready."
5. **Subagents were unusable for this task.** Every worker turn failed with
   `BYOK provider custom_provider:openai-codex upstream error: Codex SSE response headers timed out after 30000ms`,
   so all implementation, review and testing were done in the orchestrator session, with the work split by file
   ownership to keep the edits disjoint.
6. **The notice is generic on purpose.** "This report is not verified; the claims in this report are not
   confirmed." is true in every case the notice is emitted, including a failed audit with a successful verifier.
   `prepare_report` receives the pristine body and the chat body is prefixed separately, so the notice is never
   doubled.

## Handoff

Integration M008's scorecard shortfall is not closed by this milestone. Its thresholds stay, and the corrected
loop is the input for a re-measured scorecard; the next plan in this line is that re-run. The two copies of the
retrieval policy are now one (`query_terms`), so a future change to the query shape has a single place to land.

## Acceptance status

**Closed.** All thirteen acceptance items are met as recorded above. Item 8 was not met as written at the time of this record — a stop during planning or the fanout continued into the deterministic plan and the legacy single-search fallback — and was corrected by [M019](../../implementation/integration/019-m018-corrective-cancellation-and-trace-truth.md), which is closed with its own [closure record](019-status.md): the stop is now a stop at every stage of the deep loop, proven in a Chromium browser gate and against the real provider and a real Eggsearch 0.4.5. A run that holds evidence survives a subagent that returns nothing; a run that holds nothing fails
with both causes named; every lost retrieval names its cause; every issued query is keyword-shaped; the
delivered report states its own condition in the body, the PDF and the Markdown export; the writing stage, the
provider drain and the deep loop are bounded and cancellable; the worker's weak-card fallback is reachable and
labelled; and the coverage verdict and the budget table now match the code.