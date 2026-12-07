# Integration M018 — Search and deep-research evidence integrity

Status: **closed** (2026-12-07). Implemented and verified against a real provider and a real Eggsearch 0.4.5 on `127.0.0.1:11320`; see the [closure record](../../closure/integration/018-status.md). Acceptance item 8 (a stopped deep run stops its retrieval promptly) was not met as written — a 2026-12-07 review of the implementation found that a stop during planning or the perspective fanout continued into the deterministic plan and the legacy single-search fallback — and [M019](019-m018-corrective-cancellation-and-trace-truth.md) corrected it. M019 is closed with its own [closure record](../../closure/integration/019-status.md), and M018 closes with it. Corrective to [M008](008-exhaustive-deep-research.md) (still closing, scorecard shortfall), [M009](009-adaptive-web-search-budgets.md), [M010](010-web-search-subagent-and-evidence-bundles.md) and [M011](011-parallel-thorough-research-and-controls.md), all closed.

Repository baseline: `e4d73e6` (branch `feat/reconcile-agent-web-memory-20261122`, clean tree on 2026-12-06). Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [integration-roadmap](../../subsystems/integration-roadmap.md). Applicable ADRs: [ADR-0013](../../adrs/ADR-0013-exhaustive-deep-research.md) (exhaustive deep research, stage reserves, the verifier and repair contract), [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets.md) (ordinary-chat budgets, the deterministic filter and the degraded fallback), [ADR-0037](../../adrs/ADR-0037-eggsearch-0-4-5-canonical-fetch-and-model-facing-knowledge-brief.md) (the Eggsearch capability set and the `research_search` wire), [ADR-0007](../../adrs/ADR-0007-academic-deep-research-pdf-reports.md) (the academic report and its PDF delivery).

Primary class: invariant — evidence provenance and delivery honesty. One capability — the owner can see why a retrieval was lost. No schema, no migration and no new provider tool.

## 1. Objective

A search that loses work must say what it lost and why, and a report that was not verified must say so on the page the owner reads. Today the opposite happens in both directions: the loop discards causes and the delivery hides its own condition.

Five defects carry the milestone. First, an ordinary chat run that already holds usable evidence is **failed outright** when a later research subagent returns nothing, and the evidence it gathered is thrown away with it. Second, every stage that loses work — a perspective search, a read, the verifier, a worker fallback — reports a bare count with the cause discarded in code, so the owner sees "4 perspective search failed" where the server log holds a cause nobody reads. Third, the deep report is delivered as a draft with unresolved citation issues, and only the chat card's meta line says so; the report body, the PDF and the Markdown export are indistinguishable from a verified paper. Fourth, the `research` worker **throws away the weak-card fallback that the filter already produced**: the main `web_search` handler offers up to three labelled weak cards when nothing strong survives, and the worker drops the same cards on the floor, so an all-weak result set becomes an empty worker. Fifth, the provider stream that drives an ordinary run is drained without a run-deadline timeout whenever the clock has more than a minute left, so a slow stream can hold the run open well past its deadline.

Underneath those sits a shared cause, and it is the same shape twice. The loop builds its own search queries from the user's own words. The raw question is re-issued as a search, so the provider is asked a conversational sentence instead of a query, and it answers with nothing. The deep planner is explicitly forbidden from repeating the user question; the gap rounds and the ordinary worker do exactly that. And the loop writes the same retrieval policy twice — once in the main handler and once in the worker — and the copies differ: the weak fallback is honoured in one and discarded in the other, an assessor outage is `partial` in one path and `missing` in another, and the documented budget table does not match the arithmetic the server runs. A policy written once would not have produced four of the five defects above.

The milestone changes no tier, no budget and no trust rule. It makes the loop honest about what it lost, keeps a run alive when it still holds evidence, puts the draft status on the delivered page, and makes the two copies of the retrieval policy one.

## 2. Readiness and dependencies

HARD: none. Every dependency of this plan is closed or closing: Integration M009 (closed), M010 (closed), M011 (closed), M013 (closed), M016 and M017 (closed), M008 (closing — this plan does not close M008 and does not change its scorecard thresholds). INTERFACE: the `Completed` event and its `research_paper` artifact (`crates/eggui-core/src/lib.rs:100-153`); `GenerationEventKind::Failed { code, message }` (`crates/eggui-core/src/lib.rs:148-151`); the run's search state (`ToolRunState.search_count`, `search_successes`, `search_hits`, `fetch_successes`, `resolver_hits`) in `crates/eggui-server/src/main.rs`; `all_searches_failed` and `fetch_provider_failed` (`main.rs:10976`, `main.rs:18386`); the deep clock and its stage shares (`crates/eggui-server/src/deep_research.rs:63-72`); the research worker (`crates/eggui-server/src/search_worker.rs`), including the `degraded` outcome of `filter_evidence` and the `ResearchBudget` share constants it is handed (`crates/eggui-server/src/web_search.rs:198`, `:213`); the Eggsearch client (`crates/eggui-integrations/src/eggsearch.rs`); the report card (`web/src/lib/components/chat/ResearchPaperCard.svelte`). OPERATIONAL: one live ordinary-chat run per acceptance case against a real provider and a real Eggsearch, one live deep-research run, and a Chromium browser gate.

## 3. Inspected current-state evidence

Every item below is observed, not inferred. The live runs used the rebuilt binary at `e4d73e6`, the real provider connection `419fe9c2-dc47-4bca-ae3a-52274ce6a91b` (model `muse-spark-1.3-contributor`) and Eggsearch 0.4.5 (`readiness: ready`, nine advertised tools including `research_search` and `fetch`).

- **E1 — A run with usable evidence was failed and the evidence was lost.** Ordinary chat, run `3c58bcab-2f4c-4010-acbe-aa51e0baba27`, conversation `96ef2e3f-6b21-4559-a414-a53e824968f6`. The model did the right thing: `tool_search` loaded `web_search`, `knowledge_brief`, `research`, `fetch`; then `web_search` twice; then `fetch` on eight URLs (nodejs.org six times, `github.com/nodejs/release` twice), every one of them producing an evidence row; then it called `research` with two aspects. Both worker aspects searched the raw user question — "What is the current stable release of Node.js, publication date, and headline changes?" — produced no evidence, and the run ended with event 56 `{"type":"failed","code":"search_provider_failed","message":"The research workers failed and produced no evidence."}`. The conversation still holds **8 evidence rows, 5 with content snapshots**. The owner received a failure instead of an answer built from evidence the run already had.
- **E2 — The failure is unconditional.** `crates/eggui-server/src/main.rs:18152-18162`: `if merged.bundles.is_empty() && started_any { append_run_failed(state, &run_id, "search_provider_failed", "The research workers failed and produced no evidence.") }`. The test reads only the subagent's bundles. It ignores `tool_state.search_hits`, `tool_state.fetch_successes` and `selected_evidence`, so a run that holds real pages fails as though it held nothing.
- **E3 — A second ordinary run reached the same weak ceiling.** Run `cb4ce620-a451-49fc-9b57-7d4652c45dae`, conversation `99feb69e-7200-453a-8c9f-ad06ac29a79e`, 213 seconds and 411 events. The model called `research` first, with three aspects. The filter traces were "8 results · 0 kept · 8 dropped (weak 8)", "8 results · 3 kept · 5 dropped (weak 5)", "8 results · 2 kept · 6 dropped (weak 6)" and "0 results · 0 kept"; the assessor reported "Coverage · 0 covered · 0 partial · 3 missing"; the synthesizer took its fallback — "Synthesizer fallback · summary from sources", emitted with phase `error`; the bundle ended "5 sources · 0 claims". The finished answer cited only `src_fetch_…` rows, because the strong card set was empty. The conversation holds 20 evidence rows, 5 fetched.
- **E4 — The deep loop loses perspectives and reads without saying so.** Run `3b775bad-142c-42ca-bc82-58c6237733a2`, conversation `d11f06d4-8593-4dde-beb1-babd38d7f5fb`, 169 seconds and 1,485 events. The planner produced 9 perspectives and **4 failed**; the run announced "reading 36 sources" and then "selecting relevance-ranked passages from **13 reads**"; it prepared **34** evidence cards against a floor of 64; the audit reported "74 claims (3 flagged)"; the verifier was unavailable, so the activity read "verification pass unavailable; using draft"; the final audit read "citation audit failed (5 issues)" — three duplicate references and two uncited paragraphs. The PDF and Markdown were rendered and delivered with `verification: "draft"` and 12 cited sources of 41. The conversation holds 41 evidence rows, **13** with snapshots, which is where the 13 came from: **23 of the 36 announced reads never happened.**
- **E5 — A repeat run with logging shows the causes that are otherwise discarded.** Run `e01e1f41-2bc9-4274-abc3-f9ab0142b241`, 187 seconds and 1,711 events, server started with `RUST_LOG=info`. Same shape: 4 of 9 perspectives failed, and **all eight gap searches failed**. The verifier failed with `error=The report provider request failed.` after 68.4 seconds. The server log is the only place any of this appears.
- **E6 — The failures are caused by the query the loop builds.** Every failed gap query was the user's own question plus a suffix: "Compare the current state of WebGPU compute support in Chrome, Firefox and Safari, and say what a small team should expect in production today. counterpoint evidence". The planner's own queries — "independent WebGPU compute benchmarks Chrome Firefox Safari comparison" — succeeded. The deep planner is forbidden from repeating the user question (`deep_research.rs:195`, "Never repeat the full user question. Keep every query self-contained."); three other places do exactly that: `deep_research.rs:1785-1830` (`gap_queries` builds `format!("{base} {perspective} evidence")` from the first 24 words of the raw user question), `search_worker.rs:88-96` (the ordinary planner prompt has no such rule) and `search_worker.rs:1594-1600` (`fallback_plan` makes the raw question query one).
- **E7 — Causes are discarded at three points.** `deep_research.rs:1188-1200` matches `Err(_)` on a `Result<ResearchReport, String>`, so the error string is dropped even though it exists; the log line therefore says only "deep research perspective failed". `deep_research.rs:1087` matches `GenerationEventKind::Failed { .. }` and returns the fixed sentence "The report provider request failed.", although the event carries `code` and `message` (`eggui-core/src/lib.rs:148-151`). The third cut is `deep_research.rs:912-935`, where the evidence context is truncated at 120,000 characters with no marker.
- **E8 — The delivery hides its own condition.** `ResearchPaperCard.svelte:57-72` renders "draft · 5 issues" in the card meta line. The delivered report does not: the final text is 28,638 characters and contains none of "draft", "verif", "unverified", "citation audit" or "References". The PDF and the Markdown export are built from the same text (`main.rs:11533-11548`, `research_paper.rs:154-188`), so they carry nothing either.
- **E9 — The repair that could have fixed the flagged claims was skipped.** `main.rs:11385`: `if verification == ResearchPaperVerification::Verified && !final_audit.passed`. The verifier failed, so the one bounded repair never ran, and the five audit issues shipped unresolved. ADR-0013's "Verification" clause sanctions a repair for flagged claims; it does not make the repair conditional on the verifier.
- **E10 — The verifier request is unbounded by the model's context.** The verifier receives the evidence context (up to 100,000 card characters plus a 12,000-character brief) together with a draft of 32,732 characters in one request. It failed with a provider error after 68.4 seconds (E5), not with a budget error — the budget was 180 seconds.
- **E11 — The reserve cannot hold both stages.** The verification window is 95% minus 75% of the clock: 120 seconds at the 600-second minimum and 240 seconds at the 1,200-second default. The verifier alone may take 180 seconds (`main.rs:11308-11312`), and the repair a further 120 (`main.rs:11386-11390`). The repair can therefore never start after a slow verifier at the minimum deadline, and ADR-0013 records a 60-second repair while the code uses 120 (`deep_research.rs:56`).
- **E12 — The card floor is a target, not a floor.** `deep_research.rs:2155` clamps the target into `MIN_CARDS..=MAX_CARDS`, and `deep_research.rs:2195-2197` breaks at the target or at 96. Thirteen reads cannot produce 64 cards, and no activity, brief or report says the floor was not met.
- **E13 — The write stage has no deadline of its own.** `main.rs:19117-19121` scopes the model loop's clock to the writing window, but the author stream waits on `events.recv()` with only a cancel branch, so a slow provider stream runs past 75% into the verification reserve and can starve the verifier of the time it needs.
- **E14 — Cancellation never reaches the loop.** `main.rs:19097-19103` selects on `cancel_rx.changed()` around `deep_research::run`, but `run` takes no cancel receiver: the planner, the fanout, the gap fanout and the reads have no cancel branch, only `tokio::time::timeout`. Dropping the future stops the Rust side; the in-flight Eggsearch and provider calls are not told.
- **E15 — Evidence linking is swallowed.** `deep_research.rs:1874-1880`: `let _ = state.store.insert_run_evidence(...)`. A link failure is invisible, and the citation set the audit uses (in-memory) diverges from the set the PDF can resolve (stored).
- **E16 — The counts disagree with each other.** "reading 36 sources" against "13 reads"; "auditing 74 claims (3 flagged)" against "citation audit failed (5 issues)"; "4 perspective search failed" — a count of four searches described in the singular. These are the only signals the owner has, and they do not add up.
- **E17 — The `research` worker discards the weak-card fallback the filter already produced.** `crates/eggui-server/src/web_search.rs` `filter_evidence` separates the two outcomes: a weak card never enters `kept`, and up to `MAX_DEGRADED_EVIDENCE` are retained in `degraded` so the caller can offer them as an explicitly labelled fallback. The main `web_search` handler reads that set — `crates/eggui-server/src/main.rs:17315-17316`: `let weak_only = outcome.kept.is_empty() && !outcome.degraded.is_empty();` — and the worker does not: `crates/eggui-server/src/search_worker.rs:770` calls `filter_evidence` and `:784` iterates `outcome.kept` only. `outcome.degraded` appears nowhere in `search_worker.rs`. The live filter label "8 results · 0 kept · 8 dropped (weak 8)" is the worker's own label format, so the eight weak cards in E3 were dropped inside the worker, not by the main handler. The documented promise — up to three weak cards may be returned — does not hold inside `research`.
- **E18 — A provider stream can outlive the run deadline.** `crates/eggui-server/src/main.rs:20202-20220`: `let outcome = if remaining < provider_timeout { match tokio::time::timeout(remaining, drain).await { ... } } else { drain.await };`. `provider_timeout` is 60 seconds (`crates/eggui-integrations/src/catalog.rs:12`), so any provider round started with a minute or more of clock left awaits the stream with **no run-deadline timeout**; the deadline is only consulted after `drain` returns. A slow final stream therefore holds the run open past its 180-second Standard deadline, and the run has no text to commit when the clock finally runs out. The worker's own stages are separately clamped, which is why the ordinary path did not surface this during the test drive; the parent's drain is the unbounded one.
- **E19 — The weak rule is a cliff, not a slope.** `crates/eggui-server/src/web_search.rs:388-393`: `is_weak` requires `relevance == "weak"` **and** `confidence == "low"` **and** `authority_rank(authority) < 3`, where only `"high"` and `"official"` rank 3. A card survives if any one of the three differs, so one upstream grading policy that labels an informational result set all-weak and all-low empties the set deterministically, with no middle ground and no numeric threshold anywhere. `is_authoritative` (`:385`) only widens the per-domain cap; it never keeps or drops a card. The audit could not confirm from this tree which vocabulary Eggsearch 0.4.5 emits for ordinary informational queries — the upstream source is not in the repository — so the all-weak premise is read from the trace, not from the provider's own code.
- **E20 — The assessor's fallback verdict is indistinguishable from the model's own.** The trigger at `crates/eggui-server/src/main.rs:12366-12373` fires when `covered * 3 < total * 2` — strictly less than two-thirds covered — and it counts *every* coverage row in the denominator and only `covered` rows in the numerator, so a `partial` row and a `missing` row weigh exactly the same. `fallback_assessment` (`crates/eggui-server/src/search_worker.rs:1866-1893`) returns `status: "partial"` for the single aspect it synthesizes, and `parse_assessment` (`search_worker.rs:1677-1682`) maps *any* unrecognised or missing status to `"partial"` as well. A row the worker invented therefore reads exactly like a verdict the model gave, and the empty-candidates path (`search_worker.rs:1099-1107`) records `"missing"`, so the two no-evidence paths disagree with each other. The trigger itself is not moved by this — an assessor outage and an empty candidate set both leave their coverage row uncounted as covered — so what the outage costs is the ability to tell a measured coverage number from an invented one.
- **E21 — A malformed upstream card disappears before the filter and is never counted.** `crates/eggui-integrations/src/eggsearch.rs` `parse_source_card` drops a card whose `stable_id`/`id` is invalid, whose title is empty, or whose URL is not http(s), credentialed or hostless; `search_with_options` and `parse_research_report` discard the `None` with a `filter_map`. The filter's `total` counts parsed cards only, so "8 results" is not the provider's envelope and no trace records the difference.
- **E22 — Bundle trimming is silent.** `crates/eggui-server/src/search_worker.rs:2224` `enforce_bundle_limit` and the unknown-claim-ID drop that precedes it shrink the bundle — claims, sources, coverage, gaps and summary are popped or halved — until the JSON fits the 48 KiB limit, with no warning and no gap. A bundle that arrives with fewer sources than the worker gathered looks identical to one the worker never gathered.
- **E23 — The documented search ceiling is not the real one.** `crates/eggui-server/src/main.rs:17944-17948` computes the worker's fetch slots by dividing the fetch budget by `planned_searches`, the search constant; the numbers coincide today (4 and 6 for both tiers) and would silently stop coinciding if either changed. The runtime `subagent_share` is 16 for Standard and 24 for Thorough (`main.rs:167-168` and `run_budget`), overriding the `ResearchBudget` struct's 4 and 12 (`crates/eggui-server/src/web_search.rs:198`, `:213`), and the unit test asserting `escalated().subagent_share == 12` (`web_search.rs:1847`) asserts a value the server never uses. The real ceiling on Standard is 6 main-loop searches plus up to 16 worker searches — 22 — while the budget table says 6.

## 4. Invariants and non-goals

Invariants: the deterministic filter and its trace stay as they are (`web_search.rs:414-436`, ADR-0009), and `is_weak` is not relaxed — that rule is the trust model A001 and ADR-0009 own, and the live evidence here does not justify changing it. A degraded card stays labelled `weak`, and the worker honours the same cap of three and the same label as the main handler — the fallback is made reachable, not widened. A blocklisted or duplicate card never reappears. The deep clock keeps its stage shares and its absolute boundaries; no stage starts after its boundary. The repair may not add sources or citation IDs. A verified report stays `verified`, and the rules that make it `verified` — the verifier ran and the audit passed — are unchanged. The deep loop still never receives `research` or `knowledge_brief`, and the ordinary loop still never receives `research_search`. No secret, endpoint or credential crosses the frontend boundary. Every provider round is bounded by the run deadline, so no stream can outlive the clock it is charged to.

Non-goals: changing any budget, tier, deadline setting or scorecard threshold; changing what a strong card is — including relaxing `is_weak`, widening the worker's weak-card fallback beyond three cards, or relabelling a weak card; adding a provider tool; making the loop resume after a restart; making the deep path search for a second opinion outside its own stages; a new retrieval engine, crawler or embedding channel; re-running or repairing the M008 scorecard.

## 5. Expected changes

### 5.1 A failed research worker no longer fails a run that already holds evidence

`main.rs:18152-18162` becomes a decision that reads the run's own state. If the run holds search hits, successful fetches or selected evidence, the empty subagent result becomes a gap and a visible `warn` activity — "The research workers returned no evidence; the answer uses the evidence gathered earlier" — and the run continues to the model, which can answer from what it has. Only a run that holds no evidence at all fails, and then the message names both causes: the workers and the providers. The `search_provider_failed` code and the all-providers-failed path (`main.rs:19646-19656`) are unchanged.

### 5.2 Every lost retrieval names its cause

`deep_research.rs:1188-1200` binds the error instead of discarding it: the log line carries the reason and the activity carries a bounded one — at most 200 characters, cut on a character boundary, and phrased as "4 of 9 perspective searches failed — Eggsearch reported a retrieval failure" so the count is right and the subject agrees with the number. The "every perspective search failed" label is replaced by the condition actually checked, "no sources survived discovery". `deep_research.rs:1087` carries `code` and `message` out of `GenerationEventKind::Failed` into the stage error and into the activity, so a verifier failure says why. The read stage reports how many of the announced sources were actually read, so "reading 40 sources" is followed by "read 24 of 40 sources; 16 could not be fetched". The worker's search activity distinguishes a transport failure from an empty result set instead of reporting both as "0 results · 0 kept".

### 5.3 Expected fallbacks are warnings, not errors

A synthesizer or assessor fallback, a planner fallback and a resolver with no evidence are ordinary recoveries, not errors: they are emitted with the `warn` phase and keep their reason. The `error` phase stays for work the run actually lost. This is the same distinction In-chat UI M008 made for widget failures, applied to the retrieval trace.

### 5.4 Self-contained queries everywhere a query is built

`gap_queries` builds its query from the plan's own query for that perspective, or from the rubric question, and never from the raw user question; the existing bounds stay. The ordinary planner prompt gains the deep planner's rule — never repeat the user's question, every query must stand alone — plus a word cap. `fallback_plan` derives keyword terms from the question instead of issuing the question. One shared helper turns a conversational string into a keyword query, and both paths use it, so a query longer than the word cap or ending in a full stop or question mark is rewritten before it reaches the provider.

### 5.5 The verification reserve fits, and the repair always runs

The verification window is split deterministically: the verifier receives `min(180 s, two thirds of the remaining verification window)` and the repair receives the rest, so both fit at the 600-second minimum. The repair runs whenever the audit flags claims and the repair budget is non-zero, not only when the verifier succeeded. The verifier request is bounded by what the model can accept: the evidence context handed to it is capped to the provider's context window, and the cut is disclosed in the `verifying` activity, because a cut that is not disclosed is a claim the model cannot check (Tools M002 and M004 already set that precedent). ADR-0013's "60-second repair" is reconciled with the code's 120 seconds in the same pass.

### 5.6 The delivery states its own condition

The report body, the PDF and the Markdown export carry a bounded notice whenever `verification != Verified` or the audit failed: the status, the issue count, and what was not checked. The chat message body carries the same notice; today only the card meta line carries it. A run that finishes with neither a report nor a paper fails instead of completing with `final_text: None`.

### 5.7 The evidence base is described honestly

When the cards fall below `MIN_CARDS`, the run says so — "34 cards from 13 reads; the 64-card floor was not met" — and the brief repeats it, so the author states the limitation in the report. The evidence-link result is checked: on failure the run names the count and treats the linked subset as the citation set, which is what the PDF can resolve. The announced source count and the read count agree, or the difference is explained.

### 5.8 The writing stage is bounded, and stop reaches the loop

The author stream is bounded by the writing deadline. When it expires, the run proceeds to the audit and the verifier with what it has and says that the draft is unverified because the deadline was reached. `deep_research::run` takes the cancel receiver, and the planner, the fanout, the gap fanout and the reads select on it next to their timeouts, so a stop interrupts the retrieval rather than only the UI.

### 5.9 The ordinary weak-card ceiling is stated rather than silently applied

The filter is unchanged. What changes is that when the strong set is empty and the degraded fallback carries the run, the work trace and the answer say so — "3 weak sources; no strong card survived" — and `no_relevant_evidence` keeps its trace. The measured ceiling becomes visible instead of being read as a normal search. The distribution behind the count is recorded when nothing is kept — how many cards were weak, and on what upstream labels — so the next all-weak trace is actionable rather than a bare number.

### 5.10 The worker keeps the weak-card fallback the filter already produced

`filter_evidence` already separates the two outcomes, and the main handler already honours the second one. The worker adopts the same behaviour: `outcome.degraded` seeds the worker's candidates, capped at the same three, labelled `weak` in the bundle and in the work trace, and gated on the same `degraded_fallback_enabled` setting the main handler reads. A worker that keeps no strong card but holds three weak ones now reports "3 weak sources; no strong card survived" and returns a bundle with sources, instead of reporting "0 kept" and returning nothing. The filter itself is untouched: a weak card never enters `kept`, the trace still counts it as dropped, and the fallback stays a labelled fallback rather than a promotion. Where the setting is off, the worker keeps the empty result and says why it is empty.

### 5.11 The provider stream is bounded by the run deadline

The drain at `main.rs:20202-20220` is wrapped in the run deadline in every case, not only when less than `provider_timeout` remains. When the deadline expires during a stream, the run commits what it has with the deadline gap — the path the short-remaining branch already takes — instead of waiting on a stream that may never finish. A run whose only remaining time was the provider timeout can no longer overrun the deadline by an unbounded margin.

### 5.12 The coverage trigger reads the numbers the worker actually produced

An assessor that is unavailable produces a `missing` coverage row rather than a `partial` one, and a `partial` row stays `partial` — so the fallback's status and note are distinguishable from the model's own `partial` verdict, and the escalation decision is not made on a number the worker invented. The two-thirds trigger weighs `partial` and `missing` alike — every coverage row is in the denominator and only `covered` rows are in the numerator — so this change moves the trigger in neither direction; it makes the row honest. The merged `(covered, total)` pair and the escalation decision's inputs are recorded on the merge, so an escalation that did not happen can be told apart from one that was never considered.

The documented budget table is reconciled with the arithmetic the server runs: the fetch slots divide by the fetch constant, the runtime `subagent_share` and the `ResearchBudget` defaults agree, the unit test asserts the value the server uses, and the table states the real per-run ceiling rather than the main-loop half of it.

## 6. Ordered work packages

### WP1 — A failed research worker does not fail a run that holds evidence

Owner: `crates/eggui-server/src/main.rs`. Change the decision at `main.rs:18152` to read the run's search and fetch state; emit a gap and a `warn` activity when evidence exists; fail only when nothing was gathered, and then with a message that names both causes. Tests: a unit test over the decision for the three states (no evidence, hits without fetches, fetched evidence); a regression test that a run with successful fetches and an empty bundle does not raise `search_provider_failed`.

### WP2 — The cause of every lost retrieval is named and bounded

Owner: `crates/eggui-server/src/deep_research.rs` and `crates/eggui-integrations/src/eggsearch.rs`. Bind the perspective error and log it; surface a bounded reason in the activity; carry `code` and `message` out of `GenerationEventKind::Failed`; report reads against sources; make the worker's search activity distinguish transport failure from an empty result set. Tests: a fixture whose perspective search fails asserts the reason appears in the activity and the log; a fixture whose read fails asserts the read count.

### WP3 — Expected fallbacks are warnings, not errors

Owner: `crates/eggui-server/src/search_worker.rs` and `crates/eggui-server/src/deep_research.rs`. The synthesizer fallback, the assessor fallback, the planner fallback and the empty resolver become `warn`. Tests: a worker whose synthesizer fails asserts the phase is `warn` and the reason is present.

### WP4 — Self-contained queries everywhere a query is built

Owner: `crates/eggui-server/src/deep_research.rs` (`gap_queries`), `crates/eggui-server/src/search_worker.rs` (planner prompt, `fallback_plan`) and one shared keyword helper. Tests: a gap round with a conversational user question asserts the issued query does not contain the question; a fallback plan asserts every query is keyword-shaped; a unit test for the shared helper over a question, a command and a URL.

### WP5 — The verification reserve fits, and the repair always runs

Owner: `crates/eggui-server/src/main.rs` and `crates/eggui-server/src/deep_research.rs`. Split the reserve deterministically; drop the `verification == Verified` gate on the repair; bound the verifier request and disclose the cut. Tests: a fixture at the 600-second minimum proves the repair budget is non-zero after a slow verifier; a fixture with a failed verifier and flagged claims proves the repair runs; a fixture with a truncated context proves the activity states the cut.

### WP6 — The delivery discloses its own condition

Owner: `crates/eggui-server/src/research_paper.rs`, `crates/eggui-server/src/main.rs` and `web/src/lib/components/chat/ResearchPaperCard.svelte`. The report text, the PDF and the Markdown export carry the notice; the card keeps its meta line and gains no new surface; a run with neither report nor paper fails. Tests: a web unit test on the notice for draft, verified and audited-issues states; a server test that a draft report's exported text contains the status and the issue count.

### WP7 — The evidence base is described honestly

Owner: `crates/eggui-server/src/deep_research.rs`. Report the card shortfall against the floor and repeat it in the brief; check the evidence-link result and name the failures; make the announced source count and the read count agree or explain the difference. Tests: a fixture with 13 reads asserts the card count and the shortfall in the activity; a failing link asserts the count is named.

### WP8 — The writing stage is bounded, and stop reaches the loop

Owner: `crates/eggui-server/src/main.rs` and `crates/eggui-server/src/deep_research.rs`. Bound the author stream by the writing deadline; thread the cancel receiver into `run` and into the planner, the fanout, the gap fanout and the reads. Tests: a provider stream that never completes is cut at the writing deadline and the run continues to the audit; a cancelled run stops the fanout without waiting for the call timeout.

### WP9 — The worker keeps the weak-card fallback

Owner: `crates/eggui-server/src/search_worker.rs` and `crates/eggui-server/src/main.rs`. Seed the worker's candidates from `outcome.degraded` under the same `degraded_fallback_enabled` setting and the same three-card cap the main handler uses; label them `weak` in the bundle and in the trace; record the quality distribution when nothing strong survives. Tests: a worker whose search returns eight weak cards asserts three weak candidates, the `weak` label and the "no strong card survived" trace; a worker with the setting off asserts the empty result and the trace that says why.

### WP10 — The provider drain is bounded by the run deadline

Owner: `crates/eggui-server/src/main.rs`. Wrap the drain in the run deadline unconditionally and reuse the existing deadline-gap commit path. Tests: a provider stream that never completes is cut at the deadline and the run commits its partial with the deadline gap; a stream that finishes inside the deadline is unaffected.

### WP11 — The coverage trigger and the budget table agree with the code

Owner: `crates/eggui-server/src/search_worker.rs` and `crates/eggui-server/src/main.rs`. Map an unavailable assessor to `missing`; keep the model's `partial` distinct from the fallback's; record the merged `(covered, total)` and the escalation inputs; divide the fetch slots by the fetch constant; reconcile the runtime `subagent_share` with the `ResearchBudget` defaults and the unit test; correct the documented per-run search ceiling. Tests: a fallback assessment asserts `missing`; a merged bundle whose coverage is two-thirds `partial` asserts the escalation decision; a budget test asserts the slots divide by the right constant.

### WP12 — Tests, gates, docs and closure

Owner: `crates/eggui-server/src/`, `web/src/`, `web/e2e/`, `architecture/search-integration.md`, this plan, the registry and the roadmap. The full gate list is in section 9; the closure record is `plans/closure/integration/018-status.md`.

## 7. Concurrency, crash, cancel and error semantics

- **A run that holds evidence never fails because a subagent returned nothing.** The decision in WP1 reads state the run already owns; two concurrent subagents cannot both change the answer, because the check runs after the merge.
- **The cancel receiver reaches the loop.** WP8 passes the receiver into `run`; every stage selects on it beside its timeout. A cancelled deep run stops the retrieval at the next await point and settles as `cancelled`, as the run-state contract requires.
- **A deadline is a start gate and a bound.** The writing deadline bounds the author stream; the verification split makes both stages fit; no stage starts after its boundary. A run that hits the writing deadline continues to the audit and the verifier with the draft it has, and says the draft is unverified.
- **Every failure keeps its cause.** A failed stage produces a typed reason that reaches the activity, bounded to 200 characters and cut on a character boundary. No stage failure becomes an empty success, and none is reported as a cause the code did not check.
- **A crash leaves the run recoverable.** The behaviour is unchanged: a restart reaps a running run as `interrupted`. WP8 changes who cancels, not what survives a crash.
- **Concurrency inside the deep loop is unchanged.** The fanout stays at five concurrent searches with a 30-second cap; the gap fanout stays at four; the worker stays at its per-run and global limits.
- **The weak-card fallback does not change what is kept.** The worker adopts the main handler's existing fallback — the same three-card cap, the same `weak` label, the same setting — so a run that keeps nothing strong may still return labelled weak sources. It never promotes a weak card into the strong set, and the filter's trace still counts that card as dropped.
- **A provider round is bounded by the run deadline in every case.** The drain is wrapped in the deadline whether or not more than `provider_timeout` remains; on expiry the run commits its partial with the deadline gap rather than waiting on a stream that may never finish. The clock a round is charged to is the clock that bounds it.

## 8. Migration and compatibility

No schema change, no migration and no portable-format change. The `Completed` event keeps its shape: the notice lives in the report text, and the artifact keeps its `verification` and `audit` fields, so old clients that read the card still work and new clients that read the body see more. The `gaps` array gains at most one entry per run and is additive. No provider tool is added, renamed or removed, so no tool-surface budget changes. The failure code `search_provider_failed` keeps its meaning for a run that gathered nothing; a run that gathered something no longer fails with it, which is the intended behaviour change and is recorded here. The web card keeps its meta line and its layout; the notice is inside the report body, so no new surface and no new route.

## 9. Tests and verification commands

Focused tests: the decision test for WP1; the cause-bearing fixture for WP2; the phase test for WP3; the query-shape tests for WP4; the reserve and repair tests for WP5; the notice tests for WP6; the card-shortfall and link-failure tests for WP7; the deadline and cancel tests for WP8; the weak-fallback tests for WP9; the drain-bound test for WP10; the coverage-trigger and budget-arithmetic tests for WP11.

Broad gates, from `/Users/davidbowman/projects/eggui`:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
```

Browser gate, on dedicated ports because the live server holds 4173 and 4174:

```sh
cd web && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 EGGUI_WIDGET_PORT=4285 \
  EGGUI_FIXTURE_PLUGIN_PORT=4286 EGGUI_E2E_CONFIG_DIR=target/e2e-config-m018 \
  EGGUI_E2E_DATA_DIR=target/e2e-data-m018 \
  npx playwright test e2e/search-integrity.spec.ts e2e/research-fallback.spec.ts --reporter=line
```

Live acceptance, against a real provider and a real Eggsearch: one ordinary chat that calls `research` after it already holds evidence and still answers; one ordinary chat whose subagent returns nothing and still answers; one ordinary chat whose `research` aspects return only weak cards and whose bundle carries the labelled weak fallback; one deep-research run whose gap searches succeed and whose report carries the draft notice when the audit does not pass. Each run's event stream, stored messages and evidence rows are recorded.

## 10. Acceptance

1. An ordinary chat run that already holds evidence answers normally when a later research worker returns no evidence; the run does not fail with `search_provider_failed`, and the evidence rows stay linked to the run.
2. A run that gathers no evidence at all still fails, with a message that names the workers and the providers.
3. Every perspective-search failure, read failure, worker fallback and verifier failure names its cause in the activity, bounded to 200 characters; the count in the label agrees with the subject.
4. No gap-round query, no worker planner query and no fallback query contains the user's question; every issued query is keyword-shaped and stands alone.
5. A deep run whose audit fails delivers a report whose body, PDF and Markdown export each state the status and the issue count.
6. A deep run whose verifier is unavailable still attempts the bounded repair when the audit flags claims.
7. A deep run that cannot meet the 64-card floor says so in the activity and in the brief.
8. A deep run that is stopped during discovery stops its retrieval promptly and settles as `cancelled`.
9. All gates in section 9 pass, including the browser gate and the live acceptance runs.
10. A `research` worker whose search returns only weak cards returns a labelled weak fallback of at most three cards and says that no strong card survived; with the fallback setting off it returns nothing and says why.
11. An ordinary run whose provider stream outlives the run deadline is cut at the deadline and commits its partial with the deadline gap; no run overruns its deadline by an unbounded margin.
12. An assessor outage produces a `missing` coverage row, and the coverage escalation trigger is not made less likely by it.
13. The documented per-run search ceiling matches the arithmetic the server runs, and the fetch slots are divided by the fetch constant.

## 11. Stop conditions

Stop and re-scope if: changing the weak-card rule is found to be necessary to meet acceptance — that is an ADR-0009 and A001 question, not this milestone; if the worker's weak-card fallback cannot be introduced within the existing three-card cap and the existing `weak` label; if the provider drain cannot be bounded without changing the run's completion semantics; if the notice cannot be added to the PDF and the Markdown export without changing the report format; if the reserve split cannot hold both stages at the 600-second minimum without changing the owner-facing deadline setting; if the cancel receiver cannot reach the deep loop without changing the run-state contract; if any acceptance item needs a new provider tool, a schema change or a new route; or if the live acceptance runs cannot be repeated against a real provider.

## 12. Closure evidence and handoff

Closure evidence: the implementation commits; a requirements-to-evidence matrix for acceptance items 1 to 13; the exact commands and results from section 9; the browser gate for the report notice; the live acceptance runs with their event streams, stored messages and evidence-row counts; the migration impact, which is none; the known risks, which are the remaining unexplained read failures inside the Eggsearch provider, the upstream grading vocabulary behind the all-weak traces — which this tree cannot observe — and the ordinary weak-card ceiling, all of which this milestone makes visible without changing; the budget-table mismatch, which the plan reconciles rather than changes; and a `closed | conditionally closed | blocked | corrective pass required` recommendation.

Handoff: Integration M008's scorecard shortfall is not closed by this plan. Its thresholds stay, and the corrected loop is the input for a re-measured scorecard. The next plan in this line is the re-run of the M008 scorecard against the corrected loop.
