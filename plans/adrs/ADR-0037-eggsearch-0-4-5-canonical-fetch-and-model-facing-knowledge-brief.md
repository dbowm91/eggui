# ADR-0037 — Eggsearch 0.4.5: the canonical `fetch` surface and a model-facing `knowledge_brief`

Status: **accepted**, 2026-12-01 by owner direction: adopt Eggsearch 0.4.5 and expose
`knowledge_brief` as a model-facing tool, used the way the owner uses Acumen with
ChatGPT. Authorizes [Integration M016](../implementation/integration/016-eggsearch-0-4-5-canonical-tool-surface.md)
and [Integration M017](../implementation/integration/017-model-facing-knowledge-brief.md).
**Amends** [ADR-0002](ADR-0002-narrow-eggsearch-tool-loop.md)'s two-function model loop and
[ADR-0009](ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)'s three-function
regular-search allowlist, for `knowledge_brief` only. It does not widen the deep-research
model surface and does not authorize any other Eggsearch tool.

Related: [ADR-0001](ADR-0001-local-first-rust-server-and-compiled-web-ui.md) (local-first
server), [ADR-0004](ADR-0004-web-search-default-on.md) (search default-on),
[ADR-0005](ADR-0005-expanded-search-budget-and-deep-research.md) (expanded budgets),
[ADR-0013](ADR-0013-exhaustive-deep-research.md) (deep research),
[ADR-0024](ADR-0024-owner-tool-catalog.md) (the tool catalog),
`architecture/search-integration.md`, `docs/local-operations.md`.

## Context

EggUI documents Eggsearch "0.4.4 or later" (`docs/local-operations.md:60`) but enforces
0.4.4's tool names. Readiness is `REQUIRED_TOOLS = ["web_search", "web_fetch"]`
(`crates/eggui-integrations/src/eggsearch.rs:26`), applied both by the capability probe
(`:283`) and by `ensure_session` (`:591`), so a missing advertised name fails the MCP
session before any call. Deep research is gated on the advertised `batch_fetch` string
(`crates/eggui-server/src/main.rs:15039`), and the composer repeats that rule
(`web/src/lib/components/chat/Composer.svelte:111`).

Eggsearch 0.4.5 re-pins the advertised surface. Verified against the `v0.4.5` tag in this
workspace on 2026-12-01 by building it in a scratch directory and probing it over
Streamable HTTP with protocol `2025-03-26`:

- `tools/list` advertises **nine** canonical tools: `build_evidence_bundle`, `fetch`,
  `knowledge_brief`, `provider_status`, `repo_map`, `repo_search`, `research_search`,
  `security_search`, `web_search`. The server log reports
  `advertisement preset=full schema_profile=full advertised=9 hidden=`.
- `web_fetch`, `batch_fetch` and `repo_fetch` are **not advertised**. They still
  dispatch when called by name and keep their request and response shapes: the probe
  returned tool-level validation errors for all three, never an unknown-tool error.
- `fetch` takes one tagged item or a non-empty array of `web`/`repo`/`site` items and
  always returns the batch-style `results[]` envelope. EggUI's existing `batch_fetch`
  payload is accepted verbatim by `fetch`, and the response is byte-identical in shape.
- `[mcp].tool_preset` filters `tools/list` only. A hidden tool still executes, so an
  absent name is presentation, not a capability statement.
- The protocol is unchanged: both releases pin `rmcp` 3.2.0 and negotiate
  `2025-03-26`.

The failure is therefore total, not partial: after the binary is upgraded, every EggUI
search, fetch, research and repository call fails at session open with "Eggsearch MCP is
missing the required `web_fetch` tool", and deep research is disabled on top of that.
The repository's own compatibility claim becomes false the moment the binary moves.

0.4.5 also adds `knowledge_brief`: a cutoff-aware discovery tool that ranks dated
candidate developments against a model knowledge cutoff and returns bounded, cited
deltas with `kdelta_` ids, `coverage`, and `model_resolution`. It never synthesizes an
answer. It does not claim a model lacks a fact; it reports a temporal relationship
between dated evidence and a published cutoff.

The owner names Acumen, a ChatGPT plugin used for the same purpose, as the product
analogue: the model decides that a question turns on what has changed recently and calls
the tool itself, instead of the server always running a brief. That is a model-facing
surface decision, and ADR-0002/ADR-0009 currently limit the model loop to `web_search`,
`web_fetch` and `research`. It needs an ADR.

## Decision

1. **Eggsearch 0.4.5 is supported by capability, not by version.** The client resolves a
   capability set from the advertised names and prefers canonical calls. It never parses
   `server_version` to choose behavior. 0.4.4 stays supported through the same path in
   this release window; dropping it is a separate owner decision, not a side effect.
2. **Readiness requires a fetch-class capability, not a name.** The required set becomes
   `web_search` plus (`fetch` or `web_fetch`). `require_tools` is replaced by capability
   resolution, and the same resolution answers "does this server support the batch/repo
   read paths" so `research_search`, `repo_map` and `repo_fetch` stop being string tests
   scattered across the server and the composer.
3. **`fetch` is the canonical wire call for web, batch and repository reads.** The
   single-URL path sends the tagged `items` envelope and parses `results[0].response`.
   The batch path keeps its parser. When `fetch` is not advertised, the client falls back
   to `web_fetch`, `batch_fetch` and `repo_fetch` with unchanged payloads.
4. **An unadvertised optional tool is not proof of absence.** Because presets hide tools
   without disabling them, the client treats the advertised list as a preference signal
   for optional tools and keeps a callable fallback. Readiness still requires the core
   capability, because a host cannot search without `web_search`.
5. **`knowledge_brief` is authorized as a model-facing tool.** It is available on every
   surface where `web_search` is available (ordinary chat, scheduled runs, bots and
   agents). It is **not** added to deep research's model surface: that loop stays
   `web_search` and `web_fetch`, and deep-research discovery stays server-owned.
6. **The server supplies the cutoff inputs; the model does not.** The run's provider
   model id is sent as `model_id`. `cutoff_override` is not exposed to the model, because
   a model-authored cutoff is precisely the claim the tool exists to avoid. An owner-set
   cutoff is a later, separately planned control.
7. **`retain` is always false and `refresh` is always `live`.** EggUI never writes into
   Eggsearch's local index in this line. A retain path would be persistent state outside
   EggUI's audit, backup and incognito boundaries (ADR-0011, ADR-0027) and needs its own
   decision.
8. **An unusable cutoff is a typed outcome, not an empty success.** 0.4.5 returns
   `isError: false`, `deltas: []` and `coverage.empty_state_reason` after it has already
   queried providers. EggUI must surface `no_cutoff_resolved` and an empty
   `timestamp_capable_providers` as explicit tool messages naming the remedy, so the model
   does not read them as "nothing happened".
9. **Delta evidence joins the existing citation path.** Emitted deltas are persisted as
   `WebEvidence` under their `kdelta_` ids, which already satisfy `valid_evidence_id`
   (`eggsearch.rs:1433`), and are framed as `external_untrusted`. No new wire DTO, event
   or source-card shape is introduced. The delta carries no title and no date value, so
   the card is host-labelled and the temporal basis stays in the bounded payload until a
   later plan adds a dated card.
10. **Budgets and bounds are the run's, not the tool's.** One `knowledge_brief` call
    charges one tool call and one search against `ResearchBudget`
    (`crates/eggui-server/src/web_search.rs:161`), runs under the run's deadline and
    cancellation token, and returns a bounded payload. Exhaustion is a typed tool error,
    as it is for `web_search`.

## Consequences

Positive:

- One capability-driven path supports 0.4.4 and 0.4.5, so the documented "0.4.4 or later"
  claim becomes true instead of being a trap.
- The single-URL parser defect is fixed at the same time: a rename alone would have made
  every single-URL read fail with "no extracted source text" while the tests stayed green.
- The model gains a discovery primitive for "what changed since your cutoff" questions
  that returns citations rather than prose, which matches how `web_search` already works.
- No database migration is expected. The probe result, capability set and readiness stay
  process-local, as they are today.

Negative:

- The client carries two wire spellings until the 0.4.4 floor is dropped. That is one
  resolver plus one fallback per call site, not two implementations.
- `knowledge_brief` is only useful when the operator has a resolvable cutoff and a
  timestamp-capable provider. DeepSeek's catalog rows are `no_published_cutoff`, and the
  default provider set advertises no `result_timestamps`, so the first release will often
  return the typed "not configured" outcome until `docs/local-operations.md` teaches the
  operator setup. That is disclosed, not hidden.
- A model-facing tool widens the allowlist. The mitigation is that it is read-only, it
  cannot be steered by a caller-supplied cutoff, it cannot write to an external index,
  and it returns untrusted evidence with the same framing as search.

Compatibility: 0.4.4 servers keep working through the legacy fallback. 0.4.5 servers work
through `fetch`. A 0.4.5 server started with a `code` or `minimal` preset hides
`knowledge_brief` and `research_search`; the client must not treat that as an outage, and
the plan requires a test for it.

## Alternatives considered

- **Pin 0.4.4 and refuse 0.4.5.** Rejected by owner direction, and it contradicts the
  documented compatibility claim.
- **Version-sniff `server_version` and branch.** Rejected: it makes behavior depend on a
  string the server controls, and it breaks on a backport or a preset change.
- **Rename calls without a capability resolver.** Rejected: the probe would still fail on
  an unadvertised name, and preset-hidden tools would still read as missing.
- **Server-owned brief only.** Rejected by owner direction. It also wastes the model's
  ability to decide when recency matters, which is the Acumen analogue.
- **Model-supplied `model_id` or `cutoff_override`.** Rejected: a model cannot be trusted
  to state its own cutoff, and that is the exact failure the tool documents.

## Affected subsystems

Integration (the client, readiness, deep-research gating, settings copy), Chat and Bots
(the `knowledge_brief` tool surface and budgets), Client API (only if the status DTO
grows; this ADR does not require it), Tools (the catalog row and Settings), and
documentation (`docs/local-operations.md`, `architecture/search-integration.md`).
