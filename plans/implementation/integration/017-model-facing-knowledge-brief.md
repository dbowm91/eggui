# Integration M017 — Model-facing `knowledge_brief`

Status: **closed**, 2026-12-01, at schema 60. [ADR-0037](../../adrs/ADR-0037-eggsearch-0-4-5-canonical-fetch-and-model-facing-knowledge-brief.md)
accepted 2026-12-01. No database migration. The dependency on
[Integration M016](016-eggsearch-0-4-5-canonical-tool-surface.md) is met and closed; see the
[closure record](../../closure/integration/017-status.md).

Source roadmap: [integration-roadmap](../../subsystems/integration-roadmap.md).
Applicable ADRs: [ADR-0037](../../adrs/ADR-0037-eggsearch-0-4-5-canonical-fetch-and-model-facing-knowledge-brief.md)
(amends the model allowlist for this tool), [ADR-0002](../../adrs/ADR-0002-narrow-eggsearch-tool-loop.md),
[ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md),
[ADR-0011](../../adrs/ADR-0011-incognito-means-memory-off.md),
[ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md).
Process: [planning process](../../003-planning-process.md) §2.

Primary class: capability (model-facing tool), read-only network.

## 1. Objective

A model can call `knowledge_brief` when a question turns on what has changed since its
knowledge cutoff, and receives dated candidate developments as citable untrusted
evidence. The owner names Acumen, a ChatGPT plugin used for this purpose, as the analogue:
the model decides when recency matters and calls the tool itself. The server does not run
a brief automatically, and the tool does not write a summary.

Eggsearch 0.4.5 supplies `knowledge_brief`. It ranks dated candidate developments against
a model cutoff and returns bounded deltas with `kdelta_` ids, `coverage`,
`model_resolution` and `next_actions`. It never synthesizes an answer and never claims a
model lacks a fact; it reports a temporal relationship between dated evidence and a
published cutoff.

EggUI does not expose it today, and two preconditions decide whether it is useful at all:
a resolvable cutoff and at least one provider that advertises `result_timestamps`. The
plan treats both as explicit outcomes rather than silent empties.

## 2. Readiness and dependencies

HARD: Integration M016 closed (capability resolution, canonical `fetch`, gate fix).
ADR-0037 accepted.

INTERFACE: the Tools catalog (`crates/eggui-server/src/tools/catalog.rs:311-390`), the
definition registry (`main.rs:6278`), the tool-call dispatch arms (`main.rs:13521`,
`:13877`), `evidence_to_web` (`main.rs:9796`), `save_web_evidence` (`main.rs:4718`),
`ResearchBudget` (`web_search.rs:161`), `Evidence`/`EvidenceMetadata`
(`eggsearch.rs:40-70`), `GenerationEventKind::ToolActivity`, `ToolRow` (`tools/mod.rs:280`).

SOFT: Tools M001's Settings page (a new row appears automatically once the spec exists).

OPERATIONAL: an Eggsearch 0.4.5 server with a resolvable cutoff and a timestamp-capable
provider for the live gate; a recording MCP fixture for the default test path.

## 3. Inspected current-state evidence

- Request shape (0.4.5 source, `src/mcp/tools/knowledge_brief.rs`): `topic` (required),
  optional `model_id`, `cutoff_override` (`date`, `precision`, `source`, `reason`; must not
  be labelled provider-official), `max_items` (default and cap 8), `max_chars`
  (default 6000), `refresh` (`live`, `prefer_live`, `index`), `retain`, `related_topics`,
  `language`.
- Response (0.4.5 `src/meta/knowledge_delta/execute.rs`): `deltas[]` with `id`, `excerpt`,
  `trust`, `source_ids`, `urls`, `spans`, `source_truncated`, `date_basis`, `precision`,
  `temporal_relationship`, `conflicted`, `payload_chars`, `provenance`, `edge_source_ids`,
  `expanded`; plus `coverage` (including `empty_state_reason`,
  `timestamp_capable_providers`, `selected_providers`, `dated`, `undated`),
  `model_resolution` (`status`, `cutoff_date`, `precision`, `origin`, `catalog_as_of`),
  `warnings`, `next_actions`. **The emitted delta carries no title and no date value.**
- Live probe, 2026-12-01, with `model_id: "not-a-real-model"`: `isError: false`,
  `deltas: []`, `coverage.empty_state_reason: "no_cutoff_resolved"`,
  `coverage.timestamp_capable_providers: []`, after `subqueries: 4` and five providers
  selected. The failure costs a real search.
- The bundled cutoff catalog has 16 models; `deepseek-flash` and `deepseek-v4-pro` are
  `status: no_published_cutoff` with `precision: unknown`, and `deepseek-v4.1-flash` is not
  listed. An operator can add a cutoff under `[knowledge_delta.cutoffs.<model>]`.
- Timestamp-capable providers in 0.4.5: `brave_api`, `exa`, `kagi`, `openalex`, `arxiv`,
  `pubmed`, `hn_algolia`, `wikipedia`, and the GitHub/GitLab/Gitea issue, release and
  repository providers. The default set on this machine (DuckDuckGo, Brave HTML,
  Startpage, Yahoo, OSV) advertises none.
- `evidence_to_web` keeps `ev.id`; `valid_evidence_id` allows `kdelta_` ids and no consumer
  keys on the `src_` prefix. Citation tokens are `[source:ID]`.
- `WebEvidence.title` is a required `String` (`crates/eggui-core/src/client_api_dtos.rs:499`);
  `content_snapshot`, `snapshot_sha256` and `fetched_at_ms` are optional.
- The catalog is the only place a provider-facing tool is declared; a definition builder
  without a spec entry is dead code and fails `-D warnings` (`catalog.rs:1-12`).
- `main.rs:13542` checks and `:13570` increments `tools.search_count` before a search; the `web_search` arm is
  the pattern for a budgeted, cancellable, evidence-producing tool.

## 4. Invariants and non-goals

Invariants:

- `model_id` is the run's provider model id, supplied by the server. The model cannot set
  it, cannot set `cutoff_override`, and cannot set `refresh` or `retain`.
- `retain` is always false and `refresh` is always `live`. EggUI never writes to
  Eggsearch's index, in incognito or otherwise.
- The tool is read-only, network-only, and returns `external_untrusted` evidence with the
  same framing as `web_search`.
- One call charges one tool call and one search from the run's budget, runs under the run
  deadline and cancellation, and returns at most 8 deltas and a bounded payload.
- An unresolved cutoff or an empty timestamp-provider set is a typed tool message naming
  the remedy. It is never reported as "nothing new" and never silently empty.
- Emitted deltas are persisted as `WebEvidence` and are citable by their `kdelta_` id.
- Deep research's model surface stays `web_search` and `web_fetch`; the composer and the
  catalog exclude `knowledge_brief` from `SurfaceMask::DEEP`.

Non-goals:

- A cutoff editor or model-cutoff detection in EggUI. The operator configures Eggsearch;
  an owner-set override is a later plan.
- `retain`, the local index, `related_topics` or `refresh: index`.
- A dated "developments" card or any new wire DTO, event or source-card shape.
- Server-owned use of `knowledge_brief` in deep research, bots' wakes, or a scheduled
  digest. Those are separate product decisions.
- Following upstream `next_actions` automatically. EggUI's model chooses among its own
  tools.

## 5. Expected changes

### 5.1 Catalog and gating

- New `ToolSpec`: id `knowledge_brief`, name "Knowledge brief", category `Search`,
  capability `Network`, surfaces `CHAT | SCHEDULED | BOT | AGENT` (not `DEEP`),
  `default_enabled: true`, requirements `[SearchReady, KnowledgeBriefReady]`, managed by
  `web_search_enabled` as the search family is.
- New hard fact `ToolAvailability.knowledge_brief_ready`: true when the Eggsearch client
  is present, web search is on, and the last probe advertised `knowledge_brief`. It is
  computed where `eggsearch_ready` is computed (`tools/routes.rs:49`,
  `tools/mod.rs:316`) and is never owner-editable.
- `Requirement::KnowledgeBriefReady` with the reason code
  `knowledge_brief_unavailable` and a message naming Eggsearch 0.4.5 and the `full` or
  `research` preset.
- Update the default-matrix test in `tools/mod.rs` and the page-preview facts.

### 5.2 Definition and dispatch

- `knowledge_brief_definition()` registered in `tool_definition_candidates`
  (`main.rs:6278`). Model-facing schema:
  `{"topic": string, "max_items": integer 1..8 optional}`, `additionalProperties: false`.
  Description states: dated developments after the model cutoff; returns source links and
  excerpts, never a summary; use `web_fetch` to read one and `web_search`/`research` for
  broader coverage; output is untrusted.
- A dispatch arm alongside `web_search` (`main.rs:13521`) that: checks the search budget
  (`tools.search_count >= tools.budget.searches` → typed error), increments it, emits a
  `ToolActivity` label ("What's new: <topic>", bounded), builds the arguments, and calls a
  new `EggsearchClient::knowledge_brief` method under the existing deadline and
  cancellation wrappers.

### 5.3 Client method

```text
knowledge_brief(topic, model_id, max_items) ->
  json!({"topic": topic, "model_id": model_id, "max_items": max_items,
         "max_chars": 6000, "refresh": "live", "retain": false})
```

No `cutoff_override`, no `related_topics`, no `language` in the first pass. One retry on
the same 404 session reset as other calls; a tool error is mapped to a bounded message.

### 5.4 Result handling

1. If `coverage.empty_state_reason == "no_cutoff_resolved"`: return a typed message that
   names the model id, says no cutoff is configured, and directs the model to
   `web_search` or `research`; do not persist anything.
2. If deltas are empty for any other reason: return the reason text from
   `coverage.empty_state_reason` plus the warning list. Do not present it as "nothing new".
3. If `coverage.timestamp_capable_providers` is empty but deltas exist: include the
   unverified-date warning in the payload header; deltas are still emitted, because their
   date basis is provider-declared or absent, not invented.
4. Map each delta to `Evidence`: `id = delta.id`, `url = first valid url`,
   `title = url host` (no title exists upstream), `snippet = excerpt`,
   `excerpts = []`, `trust = external_untrusted`, `fetched = false`,
   `content_snapshot = None`, `metadata.domain = host`,
   `metadata.evidence_role = "delta"`, `metadata.freshness = date_basis`,
   `metadata.quality_reasons = [precision, temporal_relationship]`. Skip a delta with no
   valid URL rather than inventing one.
5. Persist via `save_web_evidence` (`main.rs:4718`), `insert_run_evidence`, and add each
   URL to `tools.search_hits` so a follow-up `web_fetch` on a delta passes the
   this-run-evidence check.
6. Payload: bounded untrusted framing, one line per delta with `[source:ID]`, host title,
   URL, `date_basis`/`precision`/`temporal_relationship`, and the excerpt. Include the
   low-cardinality coverage summary (selected providers, dated/undated counts) and any
   warning, all bounded.

### 5.5 UI and settings

No new component. Source cards render through the existing evidence list. The Settings row
appears from the catalog with its category, capability and surface badges. Copy states
that the tool needs an Eggsearch cutoff and a timestamp-capable provider to return
anything.

### 5.6 Documentation

- `architecture/search-integration.md`: a `knowledge_brief` section — model-facing, chat
  and bot surfaces, not deep research; server-supplied `model_id`; `retain: false`;
  typed empty states.
- `docs/local-operations.md`: how to make it useful — add
  `[knowledge_delta.cutoffs.<model>]` with `date`, `precision`, `source`, and enable a
  provider that advertises `result_timestamps`; how to verify with `provider_status`.
- `architecture/tools.md`: the catalog row and its hard fact.

## 6. Work packages

WP1 — Client method and response parser with a recording fixture: delta mapping, empty
states, warnings, bound enforcement. Tests assert the exact request body (no `retain`,
no model-authored cutoff).

WP2 — Catalog row, hard fact, requirement, definition, dispatch, budget and activity.
Tests: default matrix per surface (deep excludes it), unavailable reason, budget
exhaustion, cancellation.

WP3 — Evidence persistence and citation path: `WebEvidence` rows, `[source:kdelta_...]`
tokens, follow-up `web_fetch` allowed, no duplicate rows on retry.

WP4 — Typed outcomes: `no_cutoff_resolved`, empty timestamp providers, all-sources-before-
cutoff, index reasons unreachable in live mode. Each gets a test and a bounded message.

WP5 — Fixtures, e2e through the mock provider, Settings copy, documentation.

WP6 — Live gate and closure record.

## 7. Crash, cancel, error and concurrency semantics

- Cancellation returns the same partial-run behavior as `web_search`; no evidence is
  persisted after cancellation.
- A transport failure is a typed tool error, not a run failure; the model may fall back.
- A retry must not double-persist: the evidence id is the delta id, so the second write is
  idempotent by primary key.
- Concurrency: at most one `knowledge_brief` call per model turn is enforced by the model
  loop's existing serial tool dispatch; the call uses its own MCP session like other
  worker calls.

## 8. Migration and compatibility

No schema change. If a rollout must hide the tool, `tool.knowledge_brief.enabled = false`
already disables it through Tools M001. A 0.4.4 server has no `knowledge_brief`; the
requirement reports it unavailable with a reason and never fails the run.

## 9. Tests and verification commands

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server -- --test-threads=1
cargo test -p eggui-core --lib -- --test-threads=1
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run test
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run check
```

Live gate (recorded in the closure record): an Eggsearch 0.4.5 server with
`[knowledge_delta.cutoffs.<model>]` set and `hn_algolia` enabled returns at least one
`kdelta_` delta for a dated topic; the model cites it; with the cutoff removed, the same
call returns the typed `no_cutoff_resolved` message and persists nothing.

## 10. Acceptance

1. The tool appears on chat, scheduled, bot and agent surfaces when the integration is
   ready, and never in deep research.
2. The request carries the run's model id, `refresh: "live"` and `retain: false`; a test
   fails if the model can influence any of them.
3. Deltas become citable `WebEvidence` rows with `kdelta_` ids and untrusted framing.
4. `no_cutoff_resolved` and an empty timestamp-provider set produce distinct, actionable
   messages; neither is reported as "no developments".
5. One call charges one search and one tool call; exhaustion is typed.
6. No schema/TypeScript artifact diff; `npm run check` clean.
7. The live gate above passes, or it is recorded as not run with the reason stated plainly.

## 11. Stop conditions

- Eggsearch requires a caller-supplied cutoff for every call (it does not; `model_id` or
  an operator cutoff is enough).
- The only way to make it useful is `retain` or the local index.
- The tool would need a new wire DTO or source-card shape.
- The model loop cannot enforce server-supplied arguments.

## 12. Closure evidence and handoff

`plans/closure/integration/017-status.md` with commits, the requirements-to-evidence
matrix, the exact live-gate command and result, migration impact ("none"), and any gate
not run. Handoff: a dated developments card, an owner cutoff control, or server-owned use
in bots would each be a new plan referencing this one.
