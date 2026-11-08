# Integration M009 — Adaptive regular web-search budgets and filtered results

Status: **closed** (2026-11-08) — ADR-0009 accepted; closure evidence at `plans/closure/integration/009-status.md`.
Primary class: capability with reliability, cost, and context-quality invariants.
Refs: `plans/000-long-term-specification.md`, `plans/002-long-term-roadmap.md`, `plans/adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md`, ADR-0002, ADR-0005, `plans/subsystems/integration-roadmap.md`, `architecture/search-integration.md`.

## 1. Repository baseline

Start from `main` at `bd93274` (Integration M007 closed with known limits), schema version 10 (`crates/eggui-store/src/lib.rs:20`). At plan time:

- regular search uses `ToolBudget` with four searches, six fetches, and eight provider rounds (`crates/eggui-server/src/main.rs:59`, `:67`);
- `tools_allowed_for_round` is `rounds < max` (`main.rs:2288`), so only seven rounds can use tools;
- a tool call on the tools-omitted round fails the run with `tool_budget_exhausted` (`main.rs:3590`);
- only `Completed` commits an assistant message (`crates/eggui-store/src/lib.rs:2850`);
- `web_fetch` accepts one URL and only from this run's search results (`main.rs:3105`);
- `web_search` exposes only `query` (`main.rs:2075`), although Eggsearch supports intent, freshness, domains, language, region, excerpts, and result caps (`crates/eggui-integrations/src/eggsearch.rs:226`);
- Eggsearch quality metadata is parsed (`eggsearch.rs:567`, `:618`) and then dropped by `evidence_to_web` (`main.rs:2791`);
- deep research runs 16 searches, 24 fetches, and 20 rounds (`main.rs:75`) with its own server-owned planner/fanout pipeline (`crates/eggui-server/src/deep_research.rs`).

Record the exact commit and schema version at start. If `main` has moved, re-read the budget and tool-loop sections before editing.

## 2. Objective

Make regular web search scale with task complexity without asking the owner to choose a mode. Replace the fixed 4/6/8 profile with a deadline-and-token budget that starts at Standard and may escalate once to Thorough. Filter and rank search results before they enter the main context. Resolve package, repository, and reference targets through deterministic validators. Make budget exhaustion a normal partial completion with visible gaps instead of a lost run.

This milestone does not add the search worker or the `research` tool. It builds the budget, filtering, resolver, finalization, and terminal semantics that M010 reuses.

## 3. Readiness and typed dependencies

- **Hard:** Integration M007 closed; ADR-0009 accepted.
- **Interface:** Persistence schema v10 and the existing `web_evidence`/`run_evidence` model; Provider M003 tool-call decoding; Chat M005 work-trace and Settings surfaces.
- **Soft:** Eggsearch 0.4.4 with `web_search`, `web_fetch`, `batch_fetch`, `repo_map`, and `repo_fetch` advertised. Missing repo tools degrade to generic search with a visible warning; they do not block M009.
- **Operational:** no uncommitted migration and no other active plan touching `main.rs`'s tool loop.

## 4. Inspected current-state evidence

- Both persisted failures in the live database are `review our cargo-cleanme github project`, both at the tools-omitted round. The model called `web_fetch` on `https://github.com/dbowm91/cargo-cleanme` and was rejected because the URL was not in that run's search results.
- Thirty-nine `Search budget exhausted` refusals across fifteen runs all completed; the model sometimes repeated the wording in the answer.
- Generic search returned one exact target in ten cards and five weak-relevance cards for that request. Domain and intent filtering reduced ten cards to two. A single crates.io API fetch returned the exact repository URL. `repo_map` returned the tree in 0.20s; `repo_fetch` returned README and `Cargo.toml` in under 0.2s each.
- The final assistant message concatenates text deltas from every tool round (`crates/eggui-store/src/lib.rs:2813`), so multi-round answers begin with run-on narration. M009 must not make this worse; separating round narration is a UI/answer-quality item in WP6.
- There is no time, token, or cost budget in the current loop. A long search is bounded only by the provider connection timeout (default 60s) and the 900 KiB context cap (`main.rs:54`).

## 5. Invariants

- Regular web search never requires a clarification step. The agent proceeds with a stated assumption when a target is ambiguous.
- Deep research remains a separate, explicit mode. It does not share the regular-search budget, tier, worker, or terminal semantics.
- Every run ends with a committed assistant message, including budget exhaustion, provider failure, cancellation, and interruption. No answer is discarded because a fixed round cap was reached.
- The budget arithmetic is coherent: `provider_requests >= tool_calls + reserved_finalization`, or the tool quota is explicitly smaller.
- A deadline is a hard cap. No search, fetch, provider call, or synthesis begins after it.
- Search results that enter the main context are filtered, deduplicated, and bounded. Raw pages do not accumulate in the main context.
- The fetch allowlist remains a trust boundary. Only this run's search results and validated resolver locators are fetchable.
- Resolver inputs are validated; constructed URLs pass Eggsearch's SSRF and redirect checks. No arbitrary model-supplied URL.
- Gaps are visible and are not errors. Provider failure is an error.
- Deep research, memory, incognito, attachments, branching, export/import, and citation rendering do not regress.

## 6. Non-goals

- The `research` tool, search worker, evidence bundles, and parallel aspects (M010/M011).
- Changing deep-research budgets, planner/fanout behavior, cards, verifier, or PDF delivery.
- Repository cloning, code execution, shell access, local workspace indexing, or a code harness.
- A general MCP runtime, arbitrary tool servers, or model-discovered tools.
- A composer tier picker. Tier escalation is automatic; only an advanced Settings cap is exposed.
- Embeddings, vector search, or semantic memory.
- A new terminal run status. M009 uses `Completed.gaps` and the existing statuses.
- Export-format changes. The bundle table arrives in M010 as derived data.

## 7. Expected changes

### Server

- Replace `ToolBudget` with `ResearchBudget` (deadline, provider requests, tool calls, input/output tokens, tier, reserved finalization, subagent share). Keep `DEEP_RESEARCH_BUDGET` separate.
- Add tier selection and one-step escalation; emit a visible activity.
- Enforce the deadline around provider calls, Eggsearch calls, and the finalization request.
- Add a final-answer instruction and `tool_choice: "none"` for the reserved finalization request; make one forced final-answer attempt if the model still calls tools.
- Expand `web_search` to accept intent, freshness, domains, and context size; derive a small query portfolio and merge results.
- Preserve Eggsearch quality metadata in the result payload.
- Add the deterministic relevance filter and filter trace.
- Add the resolver registry and validated resolver fetches.
- Extend `web_fetch` to accept one to five URLs.
- Add `Completed.gaps`; commit partial text on failed runs; distinguish provider failure from gaps.

### Store

- Add setting accessors: `web_search_max_tier`, `web_search_standard_deadline_seconds`, `web_search_thorough_deadline_seconds`.
- No migration; use lazy defaults and, if desired, `INSERT OR IGNORE` rows during a later migration.
- Ensure failed-run partial text is committed as an assistant message with a bounded `generation_incomplete` part.

### Integrations

- Add a `SearchOptions` parameter to `EggsearchClient::search` (intent, freshness, include/exclude domains, language, region, excerpt count, max results, response detail).
- Add `repo_map` and `repo_fetch` wrappers, including explicit host resolution.
- Reuse `batch_fetch` for resolver JSON endpoints and multi-URL reads.
- Keep the MCP session, timeout, and URL-safety behavior unchanged.

### Protocol and events

- `GenerationEventKind::Completed` gains `#[serde(default)] gaps: Vec<String>`.
- New optional message part `generation_incomplete` for failed partial commits.
- Work-trace phases: `plan`, `search`, `filter`. M010 adds `read`, `assess`, and `synthesize` for the worker.
- No change to event version 1.

### Security

- Resolver allowlist with strict name validation and URL construction.
- Fetch policy: this run's search results plus validated resolver locators only.
- Filter trace and resolver decisions contain no secrets.
- No local file access, cloning, or code execution.

## 8. Work packages

### WP1 — Budget model, tiers, and settings

- Add `ResearchBudget` with `tier`, `deadline`, `provider_requests`, `tool_calls`, `input_tokens`, `output_tokens`, `reserved_finalization`, and `subagent_share`.
- Define Standard and Thorough values from ADR-0009. Keep a high provider-request safety cap so rounds are not the binding limit.
- Start every web-enabled run at Standard. Add one-step escalation with the ADR triggers and a visible activity.
- Add Settings keys and UI plumbing for `web_search_max_tier` and the two deadline overrides, using the ADR-0009 bounds (Standard 60–600 seconds; Thorough 300–1,200 seconds).
- Record budget usage in run events/telemetry for tests and diagnostics.

Verification: unit tests for arithmetic, escalation-once, Settings cap, deadline cancellation, and token/request accounting.

### WP2 — Search options, quality metadata, and query portfolio

- Extend `EggsearchClient::search` with `SearchOptions`; pass intent/freshness/domains/excerpts/result caps.
- Add `context_size` mapping: low 4 results/1 excerpt, medium 8/2, high 10/3, within Eggsearch caps.
- Preserve `quality` and `metadata` in the tool payload and a run-local evidence metadata map.
- Replace the single query with a bounded portfolio of two to four queries for multi-step requests: exact phrase, docs intent, domain-filtered, freshness. Deduplicate by canonical URL and merged source ID.
- Keep the existing citation IDs stable across merged results.

Verification: fixture tests for option passthrough, metadata preservation, portfolio merge, dedupe, and stable IDs.

### WP3 — Deterministic relevance filter

- Drop weak relevance with low confidence and unknown authority; keep official/high-confidence cards even when relevance is weak.
- For package/repository-like targets, prefer exact entity matches; keep lookalikes only as labelled fallback.
- Canonical-URL dedupe, domain diversity, and a configurable lookalike/aggregator block list.
- Produce a filter trace with counts and reasons; surface it in the work trace and diagnostics.
- If everything is dropped, return a `no_relevant_evidence` tool result with the queries tried.

Verification: unit tests using the measured `cargo-cleanme` shape (one exact, four lookalikes, three wrong-package docs, two weak unknown) and a no-results case.

### WP4 — Resolver registry

- Define `ResolverKind` and a registry: package (crates.io, PyPI, npm), code host (GitHub, GitLab, Codeberg, Gitea, Forgejo), reference/academic (Wikipedia/Wikidata, arXiv, DOI/Crossref), and official documentation domains.
- Parse the user message for URLs and package/repository-like tokens. Validate names strictly; construct URLs server-side.
- Resolve in priority order: explicit URL, package registry, code host, reference/academic, generic search.
- Persist resolver results as `web_evidence` with stable citation IDs and trust framing.
- Add a Settings resolver-domain allowlist override; it extends the structured resolver registry, not arbitrary URL fetching. The default is curated and auditable.
- A resolver failure is a warning; continue with generic search.

Verification: fixture tests for crates.io → repository URL, npm/PyPI repository fields, GitHub locator validation, invalid names, non-allowlisted hosts, and resolver failure fallback.

### WP5 — Multi-URL fetch and robust finalization

- Change `web_fetch` to accept `url` or `urls` (1–5). Each URL is validated and counted separately; partial failures return per-URL results.
- Extend the fetch allowlist to URLs returned by this run's search and to validated resolver locators that were persisted as evidence; reject everything else with the existing exact-match policy.
- Extend `ChatRequest` and the OpenAI-compatible adapter with an optional `tool_choice` so the finalization request can send `none`; keep `auto` when tools are present. If a provider rejects `tool_choice` without tools, omit it and rely on the instruction.
- Add the reserved finalization request: append a system message telling the model to answer now with the evidence it has and to state unverified gaps; send `tool_choice: "none"`.
- If the provider still returns `tool_calls`, make one forced final-answer request with no tools and `tool_choice: "none"`. If that returns tool calls or fails, complete with the accumulated text and a `generation_incomplete` part, or fail with a committed partial message.
- Add `Completed.gaps`; classify provider failures (`search_provider_failed`, `fetch_provider_failed`, `finalization_failed`) distinctly from gaps.
- Add one bounded retry per provider/search call; manual retry uses the existing retry path.
- Commit partial text on failed runs so the transcript and export retain it.

Verification: a fixture model that always calls tools after the budget must still produce a committed answer; a fixture that ignores `tool_choice` takes the forced path; a provider failure produces `failed` with partial text; a partial provider warning produces `completed` with gaps.

### WP6 — UI, work trace, and answer shaping

- Show the current tier and elapsed time in the work trace; show an "Extending research" step on escalation.
- Show a neutral "Evidence gaps" notice for non-empty `gaps`; do not use the error banner.
- Show the filter trace ("10 results, 6 kept, 4 dropped: lookalike/weak") in the work panel or diagnostics.
- Settings: maximum tier and optional deadline overrides. No composer tier picker.
- Fix multi-round narration so only the final synthesis text is treated as the answer; intermediate narration is work-trace text, not concatenated into the final message.
- Keep Stop, reconnect, retry, copy, branch, and sources behavior consistent.

Verification: component tests for gaps/tier/filter trace; browser e2e for escalation, gaps, stop, and retry.

### WP7 — Tests, docs, and closure

- Add fixture-provider coverage for all terminal paths.
- Update `architecture/search-integration.md`, `architecture/supported-features.md`, README, the integration roadmap, and the registry.
- Record live measurements: target resolution, filtered-card counts, latency, provider calls, and gap rate.
- Produce a closure record with commands, results, known limits, and recommendation.

## 9. Crash, cancel, error, and concurrency semantics

- **Cancel:** the run's watch flag cancels the provider stream, in-flight Eggsearch calls, resolver fetches, and the finalization request. No answer is synthesized after cancellation.
- **Deadline:** a `tokio::time::timeout` wraps each remaining phase; at 80% the run enters synthesis; at 100% it finalizes with gaps.
- **Provider error:** one retry, then `failed` with a committed partial message. A manual retry starts a new run.
- **Search/fetch error:** a per-call warning; continue with remaining queries/URLs. Total failure of a required step is `failed`.
- **Crash/restart:** the run is interrupted; no resume. The partial text and events remain readable.
- **Concurrency:** M009 is single-run, single-worker. The provider/Eggsearch concurrency limits remain as today. The global 10 / per-run 3 worker settings are defined but unused until M011.
- **Database lock:** no long transaction spans a network call; budget/evidence writes are short.

## 10. Migration and compatibility

- No schema migration. Schema remains 10.
- `Completed.gaps` is additive with a serde default; old event rows parse.
- `web_fetch` accepts a single `url` as before; `urls` is new.
- `web_search` keeps `query` required; new fields are optional.
- Deep research, memory, incognito, attachments, branches, export/import, and citations are unchanged.
- Existing fixture providers and e2e tests that assume 4/6/8 may need updates; record every changed expectation.

## 11. Focused tests

- Budget arithmetic: Standard and Thorough satisfy the invariant; the deadline is enforced.
- Escalation: one step only; Settings cap prevents it; visible activity emitted.
- Finalization: tools omitted + tool call → forced answer → committed message; no `tool_budget_exhausted` loss.
- Partial commit: failed run has an assistant message with `generation_incomplete`.
- Gaps: non-empty gaps produce a neutral part, not `failed`.
- Provider failure: all-provider failure is `failed`; one-provider warning is `completed`.
- Filter: exact entity kept; four lookalikes dropped; wrong-package docs dropped; no silent empty.
- Resolver: crates.io/PyPI/npm repository fields; GitHub locator; invalid name rejected; non-allowlisted host rejected.
- `web_fetch` 1–5 URLs; per-URL failure; blocked URL; fetch budget.
- Narration: intermediate tool-round text stays in the work trace; the assistant message contains only the final synthesis.
- No clarification gate: an ambiguous repo request proceeds.
- Deep research: unchanged budgets, planner/fanout, cards, verifier, PDF.

## 12. Broad tests and verification commands

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
EGGUI_E2E_PORT=4185 npm --prefix web run test:e2e
```

Add a deterministic fixture model that:
- calls `web_search` and `web_fetch`;
- calls a tool again after the budget;
- returns a forced final answer;
- simulates a provider failure and a partial provider warning.

## 13. Documentation

- `architecture/search-integration.md`: budgets, tiers, filtering, resolvers, fetch allowlist, finalization, gaps.
- `architecture/supported-features.md`: user-visible modes and tier behavior.
- `README.md`: ordinary search scales automatically; deep research remains explicit.
- `plans/subsystems/integration-roadmap.md` and `plans/registry.md`: M009 status.
- `docs/local-operations.md` only if a new setting or diagnostic surface is added.

## 14. Acceptance

- A repo/crate-style request resolves the exact target through a resolver or exact-entity search, not four blind queries.
- Generic results are filtered; weak lookalikes do not enter the main context.
- The run has a real deadline and a coherent request/tool budget.
- Budget exhaustion produces a committed answer with gaps, never a lost run.
- Provider failure is `failed` with a committed partial; partial provider warnings are `completed`.
- `web_fetch` accepts one to five URLs.
- No clarification gate is introduced.
- Deep research, memory, incognito, attachments, branches, export/import, and citations are unchanged.
- Rust, web, browser, and focused live checks pass.

## 15. Stop conditions

- A resolver requires an external paid API or a new secret without a separate decision.
- The fetch allowlist cannot be constrained to validated resolver locators without opening arbitrary model-controlled URLs.
- The budget model cannot be made coherent with the existing event/run/store contracts without a migration larger than M009.
- A change would mix deep research into the regular-search path.
- A change would require cloning, code execution, or local workspace access.
- A provider fixture cannot deterministically exercise finalization and failure paths.
- Secrets or untrusted raw text would enter logs, bundles, or exports.

## 16. Closure evidence and handoff

Closure requires:

- implementation commits and a requirements-to-evidence matrix;
- exact command results for the gates above;
- fixture traces for finalization, gaps, provider failure, and resolver paths;
- browser screenshots for tier, gaps, filter trace, and settings;
- live measurements on at least five repo/crate/reference tasks;
- known limits and a recommendation;
- registry and roadmap updates.

M010 depends on M009's `ResearchBudget`, filtered result payload, resolver registry, `Completed.gaps`, and finalization semantics. M011 depends on M010's bundle and worker.
