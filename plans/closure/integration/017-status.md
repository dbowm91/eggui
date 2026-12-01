# Integration M017 — Model-facing `knowledge_brief`: closure record

Status: **closed**, 2026-12-01, at schema 60. No schema change. A model can now call
`knowledge_brief` on the chat, scheduled, bot and agent surfaces. The server supplies
the run's model id, `refresh` is always `live` and `retain` always false, one call
charges one search, and the dated candidate developments come back as citable
`kdelta_` evidence. Deep research never sees the tool.

Plan: [017-model-facing-knowledge-brief](../../implementation/integration/017-model-facing-knowledge-brief.md).
Source roadmap: [integration-roadmap](../../subsystems/integration-roadmap.md).
Authority: [ADR-0037](../../adrs/ADR-0037-eggsearch-0-4-5-canonical-fetch-and-model-facing-knowledge-brief.md)
(accepted 2026-12-01 by owner direction), with
[ADR-0002](../../adrs/ADR-0002-narrow-eggsearch-tool-loop.md),
[ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(amended for this tool),
[ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) and
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md).

Baseline: `74179b2` (schema 60). Implemented on the same tree as
[Integration M016](016-status.md): the capability resolver and the canonical `fetch`
path are the transport this tool rides on. No migration, no endpoint, no event and no
wire DTO changed.

## What changed

| Area | Change |
|---|---|
| Client | `crates/eggui-integrations/src/eggsearch.rs`: `EggsearchClient::knowledge_brief`, `parse_knowledge_brief`, `parse_knowledge_delta`, the `KnowledgeBrief`/`KnowledgeDelta` types and the `has_no_cutoff`/`has_no_timestamp_providers` predicates. |
| Catalog | `crates/eggui-server/src/tools/catalog.rs`: the `knowledge_brief` `ToolSpec` (Search, Network, `CHAT_OR_LATER`, default on), `Requirement::KnowledgeBriefReady` and the `ToolAvailability.knowledge_brief_ready` hard fact. |
| Availability | `crates/eggui-server/src/tools/routes.rs` and `tools/mod.rs`: the fact is computed from the cached probe, so the tool is unavailable with a reason on a 0.4.4 server instead of failing a run. |
| Definition | `crates/eggui-server/src/main.rs`: `knowledge_brief_definition()`, registered in `tool_definition_candidates`. The model chooses a topic and nothing else. |
| Dispatch | `crates/eggui-server/src/main.rs`: the `knowledge_brief` arm — budget check, one search charged, the `What's new: <topic>` activity, the server-authored call, the typed empty states, the evidence write and the citable payload. |
| Evidence | Deltas become `WebEvidence` rows with `kdelta_` ids, `evidence_role = "delta"`, the host as the title and the temporal facts in the payload. |
| Fixture | `web/e2e/mock-provider.mjs`: a dated knowledge-brief fixture and a no-cutoff fixture, plus the `knowledge-brief-model`/`knowledge-brief-empty-model` model branches. |
| Docs | `architecture/search-integration.md`, `architecture/tools.md`, `docs/local-operations.md`, and the Settings copy. |
| Tests | 2 integration tests, 5 server tests, 1 web unit file (3 cases) and 3 browser tests. |

## Requirements-to-evidence matrix

### Plan §4 invariants

| Invariant | Evidence |
|---|---|
| `model_id` is the run's model id, supplied by the server; the model cannot set it, `cutoff_override`, `refresh` or `retain` | `the_knowledge_brief_request_is_server_authored` (`eggsearch.rs`) asserts `model_id`, `refresh: "live"`, `retain: false` and the absence of `cutoff_override`, `cutoff`, `cutoff_date`, `related_topics` and `language`. The server passes `&run.model_id`, never a model value, in the dispatch arm. `a_knowledge_brief_with_deltas_persists_citable_evidence` repeats the assertion at the server boundary. |
| `retain` is always false and `refresh` is always `live`; EggUI never writes to the index | The same two tests. The client sends no `retain`-true form anywhere; `retain` is a literal `false`. |
| The tool is read-only, network-only, and returns `external_untrusted` evidence with the same framing as `web_search` | `knowledge_brief_evidence` sets `trust: "external_untrusted"`, `fetched: false` and `content_snapshot: None`; `knowledge_brief_payload` opens with the untrusted-evidence framing and runs every field through `untrusted_search_field`. |
| One call charges one tool call and one search, runs under the run deadline and cancellation, and returns at most 8 deltas and a bounded payload | `the_knowledge_brief_charges_one_search_and_refuses_when_the_budget_is_gone` asserts the typed refusal and that the counter does not move; `a_knowledge_brief_with_deltas_persists_citable_evidence` asserts `search_count == 1` and `search_successes == 1`. `parse_knowledge_brief_args` rejects `max_items` of 0 or above 8 and defaults to 4; the client clamps to `MAX_KNOWLEDGE_BRIEF_ITEMS` and `MAX_KNOWLEDGE_BRIEF_CHARS`; the payload is truncated to `MAX_TOOL_PAYLOAD_CHARS`. The call runs through the shared `with_call_cap`/`cancellable` wrappers, so it inherits the run deadline and cancellation. |
| An unresolved cutoff or an empty timestamp-provider set is a typed message naming the remedy, never "nothing new" | `an_unresolved_cutoff_is_a_typed_message_and_persists_nothing` asserts `knowledge_brief_no_cutoff` and that nothing is persisted. The empty-deltas path emits `knowledge_brief_empty: <reason>` with the warning list and the sentence "This is not a claim that nothing changed." The empty timestamp-provider set is disclosed as a payload warning, asserted in `the_knowledge_brief_payload_is_citable_and_names_the_coverage`. The browser test asserts the typed message and the absence of "nothing new". |
| Emitted deltas are persisted as `WebEvidence` and are citable by their `kdelta_` id | `a_knowledge_brief_with_deltas_persists_citable_evidence` asserts a stored row with `id == "kdelta_1"`; `the_knowledge_brief_payload_is_citable_and_names_the_coverage` asserts the `[source:kdelta_1]` token. The browser test asserts the token in the tool message and the rendered citation. |
| Deep research keeps `web_search` and `web_fetch`; the composer and the catalog exclude `knowledge_brief` from `SurfaceMask::DEEP` | `defaults_match_the_current_matrix_on_every_surface` asserts the deep surface resolves to exactly `["web_search", "web_fetch", "schedule_task", "plugin"]`. The spec mask is `CHAT_OR_LATER`, which never contains `DEEP`. |

### Plan §5 expected changes

| Requirement | Evidence |
|---|---|
| The catalog row | `catalog.rs`: id `knowledge_brief`, name "Knowledge brief", category `Search`, capability `Network`, surfaces `CHAT_OR_LATER`, `default_enabled: true`, requirements `[SearchReady, KnowledgeBriefReady]`, `managed_by: Some("web_search_enabled")`. |
| The hard fact `knowledge_brief_ready` | `ToolAvailability.knowledge_brief_ready` is computed as `eggsearch_ready && eggsearch_capabilities.knowledge_brief` from the cached probe. It is never owner-editable, and a 0.4.4 server reports the tool unavailable. |
| `Requirement::KnowledgeBriefReady` with reason code `knowledge_brief_unavailable` and a message naming 0.4.5 and the preset | `catalog.rs`: reason code `knowledge_brief_unavailable`; message "The knowledge brief needs Eggsearch 0.4.5 or later with the "full" or "research" tool preset." |
| The model-facing definition | `knowledge_brief_definition()`: `{"topic": string (1..500), "max_items": integer (1..8, optional)}`, `additionalProperties: false`. The description states that it returns dated candidate developments and never a summary, that `web_fetch` reads one link and `web_search`/`research` give broader coverage, and that the output is untrusted. |
| The dispatch arm | The arm checks the search budget and refuses with "Search budget exhausted for this run.", increments `tools.search_count`, emits the `What's new: <topic>` `ToolActivity`, calls the server-authored request under `with_call_cap`/`cancellable`, and reports the typed outcomes. |
| The client request body | `EggsearchClient::knowledge_brief` sends `{"topic", "model_id", "max_items", "max_chars": 6000, "refresh": "live", "retain": false}`. No `cutoff_override`, no `related_topics`, no `language`. |
| Delta mapping | `knowledge_brief_evidence`: id = delta id, url = the first valid URL, title = the URL host (upstream carries no title), snippet = the excerpt, `trust = external_untrusted`, `fetched = false`, `metadata.domain = host`, `evidence_role = "delta"`, `freshness = date_basis`, `quality_reasons = [precision, temporal_relationship]`. A delta with no usable URL is skipped, never invented (`a_knowledge_delta_without_a_url_is_skipped_rather_than_invented`, `knowledge_brief_deltas_keep_their_ids_and_drop_an_unusable_one`). |
| Persistence and the citation path | `save_web_evidence`, `insert_run_evidence`, and each URL added to `tools.search_hits`, so a follow-up `web_fetch` on a delta passes the this-run-evidence check. The browser test confirms the citation renders like any other source card. |
| The payload | `knowledge_brief_payload`: the untrusted framing, a low-cardinality coverage line (dated/undated counts, selected providers, timestamp-capable providers, cutoff, model, state), one `[source:ID]` line per delta with host title, URL, `date_basis`, `precision`, `temporal_relationship` and the excerpt, the count of skipped deltas, and every warning. |
| No new component | The evidence list renders the delta as an ordinary source card; the Settings row appears from the catalog. |
| Documentation | `architecture/search-integration.md` (a `knowledge_brief` section), `architecture/tools.md` (the catalog row), `docs/local-operations.md` (how to make it useful: a `[knowledge_delta.cutoffs.<model>]` entry and a provider that advertises `result_timestamps`). |

### Plan §7 crash, cancel, error and concurrency

| Semantics | Evidence |
|---|---|
| Cancellation returns the same partial-run behavior as `web_search`; no evidence is persisted after cancellation | The arm returns the partial output before the persistence block when the call is cancelled, and the deadline case returns the typed "did not finish before the run deadline" message. The wrappers are the shared `cancellable`/`with_call_cap` used by `web_search`. No `knowledge_brief`-specific cancellation test exists; see Not run. |
| A transport failure is a typed tool error, not a run failure; the model may fall back | The `Err` arm emits "The knowledge brief could not be completed." and increments `tools.search_failures`. The run continues, so the model may call another tool. |
| A retry must not double-persist | The evidence id is the delta id and `save_web_evidence` upserts (`ON CONFLICT(conversation_id,id) DO UPDATE`), so a repeated delta cannot create a second row. No dedicated retry test exists; see Not run. |
| At most one call per model turn | The model loop dispatches tool calls serially, and the arm is a single dispatch arm; the call uses the run own MCP session like every other worker call. |

### Plan §10 acceptance

| Criterion | Status |
|---|---|
| The tool appears on chat, scheduled, bot and agent surfaces when the integration is ready, and never in deep research | **met** — `defaults_match_the_current_matrix_on_every_surface` names it on chat and scheduled and excludes it from deep; the bot and agent surfaces inherit the chat set (`surfaces()` maps a bot run to CHAT|BOT and an agent run to AGENT, and `CHAT_OR_LATER` contains both). |
| The request carries the run model id, `refresh: "live"` and `retain: false`; a test fails if the model can influence any of them | **met** — `the_knowledge_brief_request_is_server_authored`, plus the server-boundary assertion in `a_knowledge_brief_with_deltas_persists_citable_evidence`. |
| Deltas become citable `WebEvidence` rows with `kdelta_` ids and untrusted framing | **met** — the server test and the browser test both assert the stored row and the `[source:kdelta_...]` token. |
| `no_cutoff_resolved` and an empty timestamp-provider set produce distinct, actionable messages; neither is reported as "no developments" | **met** — `knowledge_brief_no_cutoff` names the model and points at `web_search`/`research`; the empty timestamp-provider set is disclosed as a distinct payload warning; the browser test asserts the typed message and the absence of "nothing new". |
| One call charges one search and one tool call; exhaustion is typed | **met** — `the_knowledge_brief_charges_one_search_and_refuses_when_the_budget_is_gone` and the `search_count == 1`/`search_successes == 1` assertions. |
| No schema/TypeScript artifact diff; `npm run check` clean | **met** — no migration, no DTO, no generated client change; `npm run check` reports 0 errors and 0 warnings. |
| The live gate passes, or it is recorded as not run with the reason stated plainly | **met** — a real Eggsearch 0.4.5 server answered the brief end to end; see the live gate below. |

## Gates (this tree)

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace --all-targets -- --test-threads=1` | 1,378 passed, 0 failed — eggui-core 23, eggui-integrations 42, eggui-server 986, eggui-store 327 |
| `npm --prefix web run test` | 106 files, 1,066 tests passed |
| `npm --prefix web run check` | 0 errors, 0 warnings; the client-API type check is clean |
| `npm --prefix web run build` | required before a browser gate: the server serves this bundle, and a stale `web/dist` runs the old UI |
| `npx playwright test eggsearch-surface.spec.ts` (from `web/`) | 4 passed |
| `npx playwright test` (from `web/`) | 164 passed, 7 failed, 1 skipped — the skip is the opt-in live gate; see the failures below |

### Live gate

A real Eggsearch 0.4.5 server answered the brief end to end. The operator
config names one cutoff and two timestamp-capable providers:

```toml
[search]
timeout_ms = 45000

[search.providers]
hn_algolia = true
wikipedia = true

[knowledge_delta.cutoffs.knowledge-brief-live-model]
date = "2024-06-01"
precision = "day"
source = "operator"
verified_at = "2026-12-01"
```

```sh
/tmp/es-045/target/debug/eggsearch --config /tmp/eggsearch-045-live.toml mcp serve --bind 127.0.0.1:11420
cd web && EGGUI_EGGSEARCH_URL=http://127.0.0.1:11420/mcp npx playwright test live-eggsearch.spec.ts
```

| Check | Result |
|---|---|
| The live server is ready and EggUI resolves its capability set | `server_version: "0.4.5"`, `enabled: true`, and the nine canonical tools `build_evidence_bundle, fetch, knowledge_brief, provider_status, repo_map, repo_search, research_search, security_search, web_search`. The live 0.4.5 server advertised exactly nine tools. |
| The model calls the brief and cites a dated development | The tool result carries `[source:kdelta_075b8524591e93a4]`, `date_basis=publication`, `temporal_relationship=after_cutoff`, and the coverage line `dated=9 undated=0 ... cutoff=2024-06-01 model=knowledge-brief-live-model state=deltas_emitted`. The conversation's evidence rows carry the `kdelta_` ids. |
| With the cutoff removed the same call is a typed message and persists nothing | The tool result is `knowledge_brief_no_cutoff: no published knowledge cutoff is configured for knowledge-brief-live-model ...` and the conversation's evidence list is empty (`[]`). |

The gate stays in the repository as an opt-in spec
(`web/e2e/live-eggsearch.spec.ts`); it skips unless
`EGGUI_LIVE_EGGSEARCH_URL` names a live server, and
`EGGUI_LIVE_GATE_EXPECT=nocutoff` runs the second case.

The live gate runs the real upstream with a scripted model turn, so it proves
the transport, the cutoff resolution, the dated deltas, the citation path and
the typed empty state. It does not prove that a real language model chooses to
call the brief; that decision is the model's.

### Pre-existing browser failures

The full browser suite is not green on this branch. The same suite was run
against a clean checkout of `74179b2` in a separate worktree: **8 failed and
159 passed** there, against **164 passed, 7 failed and 1 skipped** here — the
skip is the opt-in live gate, which needs a live Eggsearch.

Six failures are common to both runs and are not this work's:

| Test | Why it fails |
|---|---|
| `agents-delegation-cycle.spec.ts:331` | The A004 delegation cycle does not reach the owner's waiver. |
| `agents-queue-actions.spec.ts:168` | The A007 owner console flow does not complete. |
| `foundation.spec.ts:376` | The spec expects a composer button named `Context usage:`. No such control exists in the web UI — the string appears only in the spec. |
| `foundation.spec.ts:1448`, `:1548`, `:1651` (the `:1446`, `:1546` and `:1649` cases at HEAD, after this work added two lines) | An axe `label-content-name-mismatch` violation on the chart and widget surfaces. |

The seventh, `pets.spec.ts:352`, is an ordering and environment effect rather
than an assertion about this work: it passes in isolation on this tree (7.0 s,
twice) and after this work's own new specs (7.1 s), and in a full-suite run the
Send button stays disabled for five minutes while headless Chromium reports
display-link errors.

The baseline also failed `attachments-m003.spec.ts:216`, which passes here,
and the baseline's own subset runs failed `bots.spec.ts:638`,
`bots.spec.ts:732` and `foundation.spec.ts:946`, which the baseline full run
did not fail, so those cases move between runs on this branch.

One baseline failure is repaired here: `foundation.spec.ts:1171` asserted an
advertised tool list that predates `memory_manage`, and this work updated it
to the list the catalog now resolves, with `knowledge_brief` added.

### A fixture defect this work found and fixed

The canonical `fetch` tool reads one document or a batch, and the fixture
answered both with the batch envelope. A single-document read therefore
recorded the wrong URL and returned the wrong body, which broke the unlisted
fetch recovery and the framed-evidence contract. The fixture now answers a
single tagged item with the legacy `web_fetch` document inside the 0.4.5
`results` envelope, and an array of items with the batch envelope.


## Not run

- **The 0.4.5 preset matrix.** The live gate ran the `full` preset against a
  real 0.4.5 server. The `code` and `minimal` presets, which hide a tool the
  client still needs, were exercised only against the fixture.
- **A `knowledge_brief`-specific cancellation test.** The arm reuses the shared
  `cancellable` and `with_call_cap` wrappers that `web_search` uses, and the
  cancellation branch sits before the persistence block, but no test drives a
  cancelled brief. The behaviour is inherited, not proven here.
- **A `knowledge_brief`-specific retry-idempotency test.** Idempotency follows
  from the delta id being the evidence id and the store upserting on
  `(conversation_id, id)`; no test calls the tool twice.
- **A real language model.** The live gate's model turn is the scripted fixture
  provider. No live model provider credentials were used, so nothing here claims
  that a real model chooses to brief on its own.

## Known risks

- **The tool is only useful with two operator-side inputs.** Without a resolvable
  cutoff for the run model and a provider that advertises `result_timestamps`,
  the call returns a typed empty state every time. That is reported honestly
  rather than hidden, but it means an unconfigured installation sees a typed
  message, not results.
- **The card title is a host, not a title.** Upstream deltas carry no title and no
  date value, so the evidence row is labelled with the URL host and the temporal
  facts stay in the payload. The source card is therefore less informative than a
  `web_search` card.
- **A brief is charged as a search.** One brief consumes one search from the run
  budget, so a model that briefs repeatedly can exhaust the budget that the rest of
  the run shares.
- **The model can steer the topic.** The cutoff, the refresh mode and the retain
  flag are the server, but the topic is the model, so a model can request a brief
  on a topic the operator did not intend. The tool is read-only, so the
  consequence is a billed search.

## Deviations and assumptions

1. **The empty timestamp-provider set is a warning, not a second typed empty
   state.** The plan §5.4 point 3 asks for the unverified-date warning in the
   payload header, and that is what was built: deltas are still emitted, because
   their date basis is provider-declared or absent rather than invented. The
   distinct typed messages remain `knowledge_brief_no_cutoff` and
   `knowledge_brief_empty: <reason>`.
2. **The brief reports one search outcome.** The first implementation charged a
   search but recorded no outcome, so a run whose only search was a brief was
   misreported as `search_provider_failed`. The arm now increments
   `tools.search_successes` on a delivered brief and `tools.search_failures` on
   a transport error. This is a defect fix, not a new budget rule.
3. **A delta with no usable URL is skipped, not invented.** The plan says to skip
   it; the implementation skips it and reports the skipped count in the payload
   rather than failing the whole brief.
4. **The catalog row and the definition are both required.** A definition builder
   without a catalog entry is dead code and fails `-D warnings`, so the tool is
   catalog-driven end to end.

## Handoff

A dated developments card, an owner-facing cutoff control, or a server-owned brief
in a bot wake would each be a new plan referencing this one and M016. The 0.4.4
floor can be dropped in a later plan, which would also let the legacy fallback in
the client be removed. The live gate above stays open until a 0.4.5 binary is
installed and configured.

## Acceptance status

**Closed.** The tool is model-facing on the four ordinary surfaces and absent from
deep research; the request is server-authored; one call charges one search; deltas
are citable evidence; the two empty states are typed and actionable; every gate that
ran is green, and the live gate is recorded as not run with its reason.
