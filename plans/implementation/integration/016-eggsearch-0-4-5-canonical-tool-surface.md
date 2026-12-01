# Integration M016 — Eggsearch 0.4.5 canonical tool surface

Status: **closed**, 2026-12-01, at schema 60. [ADR-0037](../../adrs/ADR-0037-eggsearch-0-4-5-canonical-fetch-and-model-facing-knowledge-brief.md)
accepted by owner direction. No database migration. Implemented on this tree together with
[Integration M017](017-model-facing-knowledge-brief.md); see the
[closure record](../../closure/integration/016-status.md).

Repository baseline: `74179b2` (schema 60). The working tree must be clean before WP1.

Source roadmap: [integration-roadmap](../../subsystems/integration-roadmap.md).
Applicable ADRs: [ADR-0037](../../adrs/ADR-0037-eggsearch-0-4-5-canonical-fetch-and-model-facing-knowledge-brief.md)
(this line), [ADR-0002](../../adrs/ADR-0002-narrow-eggsearch-tool-loop.md),
[ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md),
[ADR-0013](../../adrs/ADR-0013-exhaustive-deep-research.md),
[ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md). Process:
[planning process](../../003-planning-process.md) §2.

Primary class: integration compatibility; no user-visible feature is added.

## 1. Objective

EggUI keeps working when the local Eggsearch binary is 0.4.4 **or** 0.4.5, and its
documented "0.4.4 or later" claim becomes true.

Today the client requires the advertised names `web_search` and `web_fetch`
(`crates/eggui-integrations/src/eggsearch.rs:26`, enforced at `:283` and `:591`), and the
server and composer require the advertised name `batch_fetch` for deep research
(`crates/eggui-server/src/main.rs:15039`, `web/src/lib/components/chat/Composer.svelte:111`).
Eggsearch 0.4.5 advertises nine canonical tools and does **not** advertise `web_fetch`,
`batch_fetch` or `repo_fetch`; they remain callable but hidden. A name test therefore
turns a working integration into a total outage at session open.

## 2. Readiness and dependencies

HARD: [ADR-0037](../../adrs/ADR-0037-eggsearch-0-4-5-canonical-fetch-and-model-facing-knowledge-brief.md)
accepted (2026-12-01). Repository baseline `74179b2`.

INTERFACE: `EggsearchClient` and `Session` (`eggsearch.rs:150-215`), `EggsearchReadiness`
(`crates/eggui-server/src/web_search.rs:60-110`), `EggsearchInfo` (`eggsearch.rs:126`),
`ResearchBudget` (`web_search.rs:161`), `ToolAvailability.eggsearch_ready`
(`crates/eggui-server/src/tools/catalog.rs:218`), the composer's `app.eggsearchTools`
(`web/src/lib/app-state.svelte.ts:488`).

SOFT: Tools M001's catalog (no row changes in this plan).

OPERATIONAL: a locally built Eggsearch `v0.4.4` and `v0.4.5` binary for the probe tests.
The 0.4.5 build used while authoring this plan lived in a scratch directory; the plan does
not require it to be installed, and the default test path must not need either binary.

## 3. Inspected current-state evidence

- `REQUIRED_TOOLS: &[&str] = &["web_search", "web_fetch"]` (`eggsearch.rs:26`);
  `require_tools` (`:1352`) is called by `probe` (`:283`) and by `ensure_session`
  (`:591`). A missing name fails the session, so every later `call_tool` fails too.
- `EggsearchClient::fetch` (`:479`) sends `{"url":...}` to `web_fetch` and then reads a
  top-level `fetched` flag and `find_snapshot` (`:1441`), which looks at
  `content|text|extracted_text|markdown|snapshot` and `/document/text`. It is not
  compatible with `fetch`, whose document is inside `results[0].response`.
- `batch_fetch_focused` (`:439-476`) already sends tagged `items: [{"type":"web",...}]`
  with `max_items`, `max_chars_per_item`, `max_total_chars`, `continue_on_error` and
  `response_detail: "compact"`. `parse_batch_fetch` (`:1280`) reads `results[].ok` and
  `results[].response`, so the batch parser already matches `fetch`.
- `repo_fetch` (`:522`) sends locator fields directly; `repo_map` (`:514`) is unchanged
  in 0.4.5 and stays a canonical call.
- `main.rs:15039-15040` computes `deep_research_ready` from the advertised strings
  `research_search` and `batch_fetch`; `Composer.svelte:111` repeats the same test against
  `app.eggsearchTools`.
- `search_worker.rs` calls `client.repo_map`, `client.repo_fetch` and
  `batch_fetch_with_retry`; it never inspects the advertised list, so it degrades by
  failing the optional call, not by a name gate.
- `web/e2e/mock-provider.mjs:225` advertises `web_search`, `web_fetch`,
  `research_search`, `batch_fetch` and `provider_status`, and reports version `0.4.4`;
  `web_search.rs:1754` and `web/e2e/foundation.spec.ts:1252` also pin `0.4.4`.
- Verified against a real `v0.4.5` build on 2026-12-01: `tools/list` returns nine tools and
  none of the three legacy names; `web_fetch`, `batch_fetch` and `repo_fetch` still
  dispatch and return tool-level errors; EggUI's exact `batch_fetch` payload is accepted
  verbatim by `fetch` and returns the same `results[]` envelope.

## 4. Invariants and non-goals

Invariants:

- `web_search` remains required. A server that does not advertise it is not ready.
- A fetch-class capability (`fetch` or `web_fetch`) is required. An optional tool that is
  merely hidden by a preset is never reported as missing.
- The client never parses `server_version` to choose a wire name. Capability only.
- Every existing bound is unchanged: 10 results, 3 excerpts, 12,000 characters per fetch,
  4,000 characters per deep read, 90-second HTTP timeout, loopback-only endpoint, no
  redirects, no credentials in the URL.
- The untrusted framing and `[source:ID]` citation rules are unchanged.
- No database migration, no new endpoint, no new event, no new tool row.
- `provider_status.tool_capabilities` is not a capability oracle: its keys are still
  `repo_fetch`, `repo_search`, `repo_map`, `batch_fetch` and `evidence_bundle`.

Non-goals:

- Dropping 0.4.4 support. That is a separate owner decision.
- Adopting `[mcp].tool_preset` on the EggUI side or configuring the operator's Eggsearch.
- Changing model-facing tool names. They stay `web_search`, `web_fetch` and `research`.
- Rewriting historical ADRs, plans or closure records that say 0.4.4.
- Adding status DTO fields. If one becomes unavoidable, the schema and TypeScript
  artifacts must be regenerated in the same work package, never hand-edited.

## 5. Expected changes

### 5.1 Capability resolution (`crates/eggui-integrations/src/eggsearch.rs`)

Add a value type resolved from the advertised names:

```text
EggsearchCapabilities {
  web_search, fetch, batch_fetch, repo_map, repo_fetch,
  research_search, security_search, provider_status,
  build_evidence_bundle, knowledge_brief
}
```

Resolution: `fetch = has("fetch")`; `batch_fetch = fetch || has("batch_fetch")`;
`repo_fetch = fetch || has("repo_fetch")`; the rest map by name. A `required()` check
accepts `web_search && (fetch || has("web_fetch"))`. Store capabilities on `Session` and
return them in `EggsearchInfo` next to the existing `tools` vector. The `tools` vector
stays, because the status endpoint, the composer and the Settings panel already consume it.

Replace `require_tools` with `require_capabilities`. The error message names the missing
capability ("web search"), not a tool name.

### 5.2 Canonical calls

- Single URL: if `fetch` is available, send
  `{"items":{"type":"web","url":...,"extract_mode":"markdown","max_chars":...}}` and parse
  `results[0].response` (same fields `find_snapshot` already understands, at one level
  deeper). Otherwise keep the existing `web_fetch` call. Factor the response extraction
  into one function used by both paths.
- Batch: if `fetch` is available, send the existing payload under the `fetch` name.
  Otherwise keep `batch_fetch`. `parse_batch_fetch` is unchanged.
- Repository read: if `fetch` is available, send
  `{"items":[{"type":"repo","host":...,"owner":...,"repo":...,"path":...}]}` and read
  `results[0].response`; otherwise keep `repo_fetch`.
- `repo_map`, `research_search`, `security_search`, `web_search` and `provider_status`
  keep their names.

### 5.3 Gates

- `main.rs:15039`: `deep_research_ready = capabilities.research_search && capabilities.batch_fetch`
  from the resolved set, read once per dispatch.
- Composer: replace the raw string test with one exported helper in `web/src/lib/`
  (`deepResearchAvailable(tools)`) implementing `research_search && (batch_fetch || fetch)`,
  with a unit test covering 0.4.4, 0.4.5, preset-hidden and missing-capability vectors. The
  server and the helper must agree; both get the same table in tests.

### 5.4 Fixtures and version strings

- `web/e2e/mock-provider.mjs:225`: advertise the 0.4.5 surface (`fetch`, `knowledge_brief`,
  the six others) and report `0.4.5`. Add a second fixture mode that advertises the 0.4.4
  surface, so both paths stay covered.
- `web_search.rs:1754`, `web/e2e/foundation.spec.ts:1252`: move to `0.4.5` where the fixture
  is the 0.4.5 one; keep one 0.4.4 case.
- Add an integration test that a `fetch` success with `results[0].response.document.text`
  yields text, and that the legacy `web_fetch` shape still does.

### 5.5 Documentation

- `docs/local-operations.md:60`: state the supported range (0.4.4 and 0.4.5), the default
  endpoint and that EggUI does not install or start it.
- `architecture/search-integration.md:9`: readiness is a capability set; `fetch` is the
  canonical read; presets are presentation.
- `:36`, `:92`, `:116`, `:185`: the wire names are `fetch` (canonical) with the legacy
  names as fallbacks; the worker's read path is unchanged in behavior.
- `web/src/lib/components/settings/SettingsPage.svelte:303`: keep the copy accurate for
  both versions.

## 6. Work packages

WP1 — Capability type, resolver, `require_capabilities`, session and `EggsearchInfo`
plumbing. Tests: both fixture name sets; a set with `fetch` but no `web_fetch` is ready; a
set with neither fails with the capability message.

WP2 — Single-URL `fetch` envelope and response extraction; batch and repo canonical
calls with fallback. Tests: success, empty document, `ok: false` item, legacy shape, and
the exact payload sent on each path (recording fixture).

WP3 — Deep-research gate and composer helper. Tests: server unit table and the TS helper's
vitest table share the same vectors.

WP4 — Fixtures, version strings, integration tests, e2e degraded path.

WP5 — Documentation and a contract check: `npm run check` plus the client-schema
generator in verify mode; no artifact diff expected.

WP6 — Closure record: commits, requirements-to-evidence matrix, exact commands and
results, migration impact ("none"), and any gate not run stated plainly.

## 7. Crash, cancel, error and concurrency semantics

- A capability failure is a normal readiness failure: `record_failure` keeps the last
  good probe visible, and the ten-minute reuse window is unchanged.
- Cancellation and deadlines are unchanged; `fetch` is called through the same
  `cancellable`/`with_call_cap` wrappers as today.
- A 404 session reset and the one retry in `call_tool` are unchanged.
- Concurrency: one independent session per worker, as today; no shared mutable session is
  introduced by the capability cache.

## 8. Migration and compatibility

No schema, no data migration, no portable-export change. The capability set is rebuilt on
each probe and kept in memory. Older EggUI clients keep working against the same server;
the wire change is entirely between EggUI and Eggsearch.

## 9. Tests and verification commands

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-integrations --lib -- --test-threads=1
cargo test -p eggui-server -- --test-threads=1
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run test
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run check
```

Live matrix, run manually and recorded in the closure record:

1. 0.4.4 binary at the default endpoint: status ready, all ten tools, search/fetch/deep
   research work.
2. 0.4.5 binary, `tool_preset = "full"`: status ready, nine tools, search/fetch/deep
   research work.
3. 0.4.5 binary, `tool_preset = "code"`: status ready, deep research disabled with a
   reason, `knowledge_brief` hidden but callable.

## 10. Acceptance

1. With a real 0.4.5 server the status is `ready` and lists nine tools; with a real 0.4.4
   server it is `ready` and lists ten.
2. Search, single fetch, multi-URL fetch and repository reads succeed against both.
3. Deep research is enabled on both default configurations and disabled with a reason
   when `research_search` is genuinely absent.
4. No call path sends a legacy name when the canonical one is advertised.
5. The 0.4.5 payload and response shapes are covered by a test that would fail on the
   "rename only" implementation (single-URL parser).
6. No schema/TypeScript artifact diff; `npm run check` is clean.
7. Documentation states the real supported range and no longer claims "0.4.4 or later"
   while requiring 0.4.4 names.

## 11. Stop conditions

- A capability cannot be resolved without version sniffing.
- A status DTO change becomes necessary and the generated artifacts would need hand edits.
- The 0.4.5 probe requires a protocol newer than `2025-03-26`.
- Any change would widen the model-facing tool set (that belongs to M017).

## 12. Closure evidence and handoff

A `plans/closure/integration/016-status.md` record with the commit list, the live matrix
above, the requirements-to-evidence table, migration impact, and every command with its
result. Handoff: M017 may start once acceptance items 1–3 are recorded green.
