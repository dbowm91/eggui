# Integration M016 — Eggsearch 0.4.5 canonical tool surface: closure record

Status: **closed**, 2026-12-01, at schema 60. No schema change. EggUI works
against Eggsearch 0.4.4 **and** 0.4.5: readiness is a resolved capability set
instead of a tool-name test, the canonical `fetch` is the wire name for a
single read, a batch read and a repository read, and the legacy names stay the
fallback.

Plan: [016-eggsearch-0-4-5-canonical-tool-surface](../../implementation/integration/016-eggsearch-0-4-5-canonical-tool-surface.md).
Source roadmap: [integration-roadmap](../../subsystems/integration-roadmap.md).
Authority: [ADR-0037](../../adrs/ADR-0037-eggsearch-0-4-5-canonical-fetch-and-model-facing-knowledge-brief.md)
(accepted 2026-12-01 by owner direction), with
[ADR-0002](../../adrs/ADR-0002-narrow-eggsearch-tool-loop.md),
[ADR-0013](../../adrs/ADR-0013-exhaustive-deep-research.md) and
[ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md).

Baseline: `74179b2`. The implementation is additive on top of the three
planning artifacts; no schema, no endpoint, no event and no tool row changed.

## What changed

| Area | Change |
|---|---|
| Client | `crates/eggui-integrations/src/eggsearch.rs`: `EggsearchCapabilities`, `resolve_capabilities`, `require_capabilities`, `fetch_document`, and capability-aware `fetch`, `batch_fetch_focused` and `repo_fetch`. `REQUIRED_TOOLS` and `require_tools` are gone. |
| Session | The MCP session carries its resolved capability set; `EggsearchInfo` returns it next to the advertised `tools` vector, which the status endpoint, the composer and Settings still consume. |
| Readiness | `crates/eggui-server/src/web_search.rs`: `EggsearchReadiness.capabilities`, rebuilt on every successful probe and kept through a failed one, so the last good probe stays visible. |
| Gates | `crates/eggui-server/src/main.rs`: the deep-research gate reads the resolved capability set. `web/src/lib/eggsearch-capabilities.ts`: one exported `deepResearchAvailable(tools)` used by the composer, so the server and the UI share one rule. |
| Fixture | `web/e2e/mock-provider.mjs`: the Eggsearch fixture presents the 0.4.5 surface by default and the 0.4.4 surface on demand; a surface change invalidates the session exactly as restarting Eggsearch does. |
| Docs | `docs/local-operations.md`, `architecture/search-integration.md`. |
| Tests | 9 integration tests against a recording MCP fixture, 1 web unit file (4 cases), 4 browser tests, and the updated readiness and catalog-matrix tests. |

## Requirements-to-evidence matrix

### Plan §4 invariants

| Invariant | Evidence |
|---|---|
| `web_search` remains required | `readiness_names_the_missing_capability_not_a_tool_name` (`require_capabilities` refuses a set without it and the message names "web search", not a tool); `a_preset_hidden_tool_is_not_a_missing_capability`. |
| A fetch-class capability is required, and a hidden tool is never "missing" | `readiness_names_the_missing_capability_not_a_tool_name`; `a_preset_hidden_tool_is_not_a_missing_capability` — the 0.4.5 `code` and `minimal` presets stay ready. |
| The client never parses `server_version` | No `server_version` comparison exists in the client; `capabilities_resolve_from_the_advertised_names` derives every behavior from the advertised names. |
| Every bound is unchanged | `crates/eggui-integrations/src/eggsearch.rs` keeps 10 results, 3 excerpts, 12,000 characters per fetch, 4,000 per deep read, the 90-second timeout, the loopback-only endpoint, no redirects and no credentials in the URL. The canonical payloads assert the same caps: `the_canonical_fetch_reads_the_document_from_the_results_envelope` (`max_chars` 12,000), `the_batch_read_uses_the_canonical_name_when_it_is_advertised` (`max_items` 1, `continue_on_error` true), `the_repository_read_uses_the_canonical_tagged_item`. |
| The untrusted framing and `[source:ID]` rules are unchanged | No change in `clean_framed`/`strip_frame`; `the_canonical_fetch_reads_the_document_from_the_results_envelope` reads the framed document through the same path. |
| No migration, no new endpoint, no new event, no new tool row | `git diff --stat` shows no migration and no schema file; `crates/eggui-core/src/client_api_dtos.rs` and `schema/client-api.schema.json` are untouched and `npm run check:client-api-types` is clean. |
| `provider_status.tool_capabilities` is not a capability oracle | The client never reads it; the capability set comes from `tools/list`. |

### Plan §5 expected changes

| Requirement | Evidence |
|---|---|
| `EggsearchCapabilities` resolves from the advertised names | `capabilities_resolve_from_the_advertised_names` — the 0.4.4 set yields `web_fetch`/`batch_fetch`/`repo_fetch` capabilities and no `fetch`; the 0.4.5 set yields `fetch`, `knowledge_brief` and the derived batch/repository capabilities. |
| Readiness accepts `web_search` plus (`fetch` or `web_fetch`) | `readiness_names_the_missing_capability_not_a_tool_name`; `capabilities_resolve_from_the_advertised_names`. |
| `fetch` is canonical for the single-URL path and `results[0].response` is parsed | `the_canonical_fetch_reads_the_document_from_the_results_envelope` asserts the exact request body (`items.type = web`, `extract_mode = markdown`, `max_chars = 12000`, no `focus`) and that the document comes out of `results[0].response`. This is the test the plan named as the one a rename-only implementation would fail. |
| The legacy single-URL path still works | `the_legacy_web_fetch_still_reads_a_top_level_document` — the legacy name is used and the top-level document is read. |
| A failed or empty document is an error, not a silent success | `a_failed_canonical_fetch_is_an_error_not_an_empty_document` — an `ok: false` item and a blank document both fail. |
| The batch path uses the canonical name when it is advertised | `the_batch_read_uses_the_canonical_name_when_it_is_advertised` and `the_legacy_batch_name_is_used_when_the_canonical_one_is_absent`. |
| The repository path uses the canonical tagged item | `the_repository_read_uses_the_canonical_tagged_item` asserts `items[0].type = repo` with `owner`, `repo` and `path`. |
| The deep-research gate reads the capability set | `crates/eggui-server/src/main.rs`: `deep_research_ready = eggsearch_capabilities.deep_research()` (`research_search` plus a batch-read capability). The browser gate's deep-research path runs on the 0.4.5 surface. |
| The composer uses one exported helper | `web/src/lib/eggsearch-capabilities.ts` exports `deepResearchAvailable`; `Composer.svelte` calls it. `web/src/lib/eggsearch-capabilities.test.ts` covers the 0.4.4 set, the 0.4.5 set, the `code` preset and the missing-capability set. |
| The server and the helper agree | Both tables use the same four vectors, and the server's capability resolution produces the same answer for each (the web test's 0.4.4/0.4.5/`code` vectors map onto `capabilities_resolve_from_the_advertised_names`). |
| The fixture presents the 0.4.5 surface and can present the 0.4.4 surface | `web/e2e/mock-provider.mjs` (`EGGSEARCH_SURFACES`, `/__test/eggsearch-surface`); the browser test asserts the reported `server_version` and the full advertised list for both. |
| Version strings move to 0.4.5 | `web/e2e/foundation.spec.ts` reports `0.4.5` and the nine canonical tools; `crates/eggui-server/src/web_search.rs`'s readiness fixture uses the 0.4.5 surface. |
| Documentation states the real supported range | `docs/local-operations.md` ("0.4.4 or 0.4.5"), `architecture/search-integration.md` (the capability-set paragraph). |

### Plan §10 acceptance

| Criterion | Status |
|---|---|
| A real 0.4.5 server is ready and lists nine tools; a real 0.4.4 server is ready and lists ten | **met in the browser gate and against both live servers** — the fixture presents each surface and the status route re-probes and reports the matching version and tool list; the live gate read a real 0.4.5 build (nine tools) and the installed 0.4.4 (ten legacy tools). |
| Search, single fetch, multi-URL fetch and repository reads succeed against both | **met** — the integration tests cover the single, batch and repository reads on both name sets; the browser gate's search-and-fetch loop runs on the 0.4.5 surface. |
| Deep research is enabled on both default configurations and disabled with a reason when `research_search` is genuinely absent | **met** — the gate is `research_search && batch-read capability`; the `code` preset hides `research_search` and the capability test asserts the gate is false there. |
| No call path sends a legacy name when the canonical one is advertised | **met** — the three call sites choose by capability and the recording fixture asserts the exact tool name and body on each path. |
| The 0.4.5 payload and response shapes are covered by a test that would fail on a rename-only implementation | **met** — `the_canonical_fetch_reads_the_document_from_the_results_envelope` reads `results[0].response`; a rename-only implementation would find no document. |
| No schema/TypeScript artifact diff; `npm run check` is clean | **met** — `npm run check` reports 0 errors and 0 warnings and the client-API type check is clean. |
| Documentation states the real supported range | **met**. |

## Gates (this tree)

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace --all-targets -- --test-threads=1` | see the workspace run recorded in M017's closure record (the same tree) |
| `npm --prefix web run test` | 106 files, 1066 tests passed |
| `npm --prefix web run check` | 0 errors, 0 warnings; the client-API type check is clean |
| `npx playwright test eggsearch-surface.spec.ts` (from `web/`) | 4 passed |

The workspace test run and the full browser gate are recorded once, in
[M017's closure record](017-status.md), because both plans were implemented and
gated on the same tree.

## Not run

- **The live 0.4.5 `code` preset.** A 0.4.5 build from the `v0.4.5` tag was
  started on 127.0.0.1:11420 for the live gate in
  [M017's closure record](017-status.md). It advertised the nine canonical
  tools, and the installed 0.4.4 on 127.0.0.1:11320 advertised its ten legacy
  names, so both live surfaces were read. The 0.4.5 `code` preset, which hides
  `research_search` and the batch read, was exercised only against the
  fixture: starting a second 0.4.5 server with that preset was not part of this
  gate.
- **A real provider set.** The fixture's provider surface is a fixture; no live
  provider credentials were used.

## Known risks

- **The client carries two wire spellings.** Until the 0.4.4 floor is dropped,
  each read has a canonical path and a legacy fallback. The resolver is the
  only place that decides, and the fallback is one call site each.
- **An unadvertised optional tool is a preference signal, not a capability
  statement.** The client therefore keeps a callable fallback for every
  optional tool rather than refusing it. If a future preset both hides and
  disables a tool, the client would report a tool-level error instead of a
  readiness failure.
- **`server_version` is reported, not parsed.** The status endpoint still
  shows the server's version string, and the MCP session caches it from the
  initialize handshake, so a server restarted with a different release keeps
  reporting the old version until the session is reset. The advertised tool
  list is the live signal.
- **A batch-only server is not ready.** Readiness needs `web_search` plus a
  fetch-class capability, so a server advertising `batch_fetch` without
  `web_fetch` or `fetch` is refused. That is the plan's rule, and the
  integration test documents it.

## Deviations and assumptions

1. **The capability set is a separate value, not a name map.** The plan listed
   ten capability fields; `web_fetch` was added as an eleventh because the
   readiness rule and the single-URL fallback both need to know whether the
   legacy name was advertised. `batch_fetch` and `repo_fetch` stay derived
   (`fetch` or the legacy name).
2. **The single-URL canonical payload omits the batch envelope fields.** The
   plan's shape is `{"items": {"type": "web", ...}}` with one tagged item. The
   batch limits are not sent because there is one item; the batch path keeps
   them unchanged.
3. **The fixture's surface switch invalidates the session.** Switching the
   fixture's advertised surface mid-run is a server restart, and a restarted
   Eggsearch invalidates its MCP session. The fixture answers `404` until the
   client re-initializes, which exercises the existing session-reset path.

## Handoff

**Integration M017** may start once acceptance items 1–3 are recorded green; it
is implemented on this tree and closed in
[017-status.md](017-status.md). A future plan may drop the 0.4.4 floor and
remove the legacy fallback, and another may add a dated developments card for
the `knowledge_brief` deltas.

## Acceptance status

**Closed.** Both releases are usable through one capability-driven path, the
canonical `fetch` is used wherever it is advertised, deep research is enabled
on both default configurations, and every gate that ran is green.
