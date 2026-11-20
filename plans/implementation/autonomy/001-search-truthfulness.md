# A001 — Search truthfulness and degraded evidence

Status: **implemented; closure recorded** (2026-11-19). No schema change. No ADR is required; this is the trust
prerequisite for the line.
Primary class: reliability.
Owner surface: Integration (search), Tools settings, run diagnostics.
Refs: [autonomy roadmap](../../subsystems/autonomy-roadmap.md),
[spec](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md),
[roadmap](../../002-long-term-roadmap.md),
[capability review](../../research/2026-11-19-autonomous-agent-capability-review.md),
[search architecture](../../../architecture/search-integration.md),
[ADR-0002](../../adrs/ADR-0002-narrow-eggsearch-tool-loop.md),
[ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md).

## 1. Repository baseline

- Branch `main` at `f1b0ffa`; schema 39; migrations through `0039_bot_mcp_capabilities.sql`.
- `AppState.eggsearch` is an optional `EggsearchClient`; readiness is probed per
  run with a 2-second timeout at `crates/eggui-server/src/main.rs:13131`.
- `web_search::filter_evidence` drops weak cards and never resurrects them
  (`crates/eggui-server/src/web_search.rs`).
- `web_fetch` accepts only URLs already in the run's search or resolver hits
  (`main.rs:12166`).
- `GET /api/v1/integrations/eggsearch` reports enabled/configured/tools but not
  provider health.

## 2. Objective

Make the search tool tell the model and the owner the truth: whether search is
ready, whether the result is thin, and whether the provider pool is degraded.
Return a small labelled degraded set instead of an empty success, and let a
fetch recover from a search miss without widening the egress boundary.

## 3. Readiness and dependencies

- **Hard:** none.
- **Interface:** `EggsearchClient`, `FilterOutcome`, `ToolAvailability`,
  `app_settings`, `ToolsSettings.svelte`.
- **Soft:** A002 seeds `model_web_search = 1` on task conversations.
- **Operational:** a live Eggsearch 0.4.4 or a fixture that can return weak
  cards and a degraded provider status.

## 4. Inspected current-state evidence

- 337 filter events in the live database; 268 (79.5%) kept zero cards. Most are
  "N results · 0 kept · N dropped (weak N)"; 38 are "0 results · 0 kept".
- Live `provider_status`: yahoo degraded with 32 consecutive HTTP 500 failures,
  duckduckgo recently 403, startpage healthy, others unconfigured or disabled.
- Run `dad8c82a` concluded "Search is broken" after two empty searches and one
  refused fetch; the reasoning is in the run log.
- The 2-second probe is the only readiness check; a timeout yields an empty tool
  list and removes `web_search`, `web_fetch` and `research` from the schema.

## 5. Invariants

- Search results are untrusted evidence; every card stays framed and labelled.
- A blocklisted or private-address URL is never fetched, listed or unlisted.
- The model is never told a search succeeded when zero cards were returned.
- A readiness failure degrades; it never silently removes the tool.
- No new egress destination and no new credential path.
- The owner can see the same health the model sees.

## 6. Non-goals

- Changing the Eggsearch protocol, adding a new search backend or a new provider.
- Raising the per-run search or fetch budget.
- Model-authored URLs for `web_fetch` beyond the bounded unlisted allowance.
- Rewriting the evidence-card format or the deep-research pipeline.

## 7. Changes

### 7.1 Sticky readiness

- Add `EggsearchReadiness { tools, server_name, server_version, protocol,
  checked_at_ms, last_ok_at_ms, last_error }` to `AppState`, behind a mutex.
- Probe with a 5-second timeout. On success, replace the cache. On failure, use
  the last success when it is at most 10 minutes old; otherwise unavailable.
- `ToolAvailability.eggsearch_ready` is true for a fresh or cached success.
- The readiness state (`ready|cached|degraded|unavailable`) and the cache age
  are logged once at `debug` and carried in the search tool's payload when the
  tool is called; no new event type or column.

### 7.2 Degraded evidence

- `filter_evidence` returns `kept` and `degraded` (at most three cards that
  passed blocklist and duplicate checks but were dropped as weak).
- When `kept` is empty and `degraded` is non-empty, the tool returns
  `degraded_evidence` with the cards, each labelled `weak` and carrying its
  authority, confidence and relevance. The payload says the evidence is thin
  and that the answer should be qualified.
- When both are empty, return `no_relevant_evidence` with the queries, the
  filter trace and the provider summary.
- Add `web_search_degraded_fallback` (default `1`) to the typed settings. Off
  restores the current empty-result behaviour.

### 7.3 Provider health

- `EggsearchClient::provider_status()` reads the existing MCP tool, cached for
  60 seconds.
- `GET /api/v1/integrations/eggsearch` gains
  `providers: [{ id, status, consecutive_failures, recent_failure_class,
  recent_failure_message }]` and `last_probe_ms`.
- A degraded tool result carries a one-line provider summary, never raw error
  text beyond the bounded fields.

### 7.4 Fetch recovery

- Add `web_search_allow_unlisted_fetch` (default `1`). When on, `web_fetch`
  accepts a public HTTP(S) URL that is not in the run's results if it passes the
  existing scheme, host and private-address checks.
- Cap unlisted fetches at two per run; listed fetches keep the current budget.
- The result is framed exactly like a listed fetch; the activity row says
  `fetch (unlisted)`.
- Off restores the current behaviour.

### 7.5 Defaults and surface

- Task conversations created by A002 set `model_web_search = 1`; bot
  conversations already do.
- `ToolsSettings.svelte` shows provider health, the last probe and the last
  error in the integration card.
- The run activity row uses a `search_degraded` phase label when the fallback
  or the unavailable path is taken.

## 8. Ordered work packages

**WP1 — Readiness cache and run status.** Cache type, probe timeout, fallback,
`search_status` on the run, tests for fresh/cached/unavailable.

**WP2 — Degraded filter and payload.** `FilterOutcome.degraded`, the
`degraded_evidence` payload, the setting, tests for weak-only, mixed and empty
sets.

**WP3 — Provider health.** Client call, cache, route field, tool-result summary,
tests for a degraded and an unreachable Eggsearch.

**WP4 — Fetch recovery.** Policy, cap, private-address negatives, activity
label, tests for listed, unlisted and refused URLs.

**WP5 — Settings and diagnostics.** Integration card, Tools row reason, run
label, browser coverage.

## 9. Crash, cancel and concurrency

- The readiness cache is process-local; a restart re-probes. A stale cache is
  never used across a restart.
- A probe in flight does not block a run: the run uses the cache and refreshes
  in the background.
- A cancelled run stops before the next search or fetch; no partial payload is
  written.
- Two runs share the cache; a failed probe does not clear a successful one.

## 10. Migration and compatibility

- No migration. New settings keys are absent by default and read as their
  documented defaults.
- Older clients ignore the new route fields.
- The degraded path is additive: a run with the setting off behaves exactly as
  today.

## 11. Tests and verification commands

- Unit: `web_search` filter matrix; fetch policy; provider-status parsing;
  readiness cache.
- Server: a mocked Eggsearch that times out, then recovers; a run records
  `cached`; a degraded payload.
- Web: `npm --prefix web run check`, `npm --prefix web run test`.
- E2E: `npx playwright test e2e/search-degraded.spec.ts` (new) and the existing
  search specs.
- Gates: `cargo fmt --all -- --check`,
  `cargo clippy --workspace --all-targets -- -D warnings`,
  `cargo test -p eggui-server`, `npm --prefix web run build`.

## 12. Docs

- Update `architecture/search-integration.md` with readiness states, degraded
  evidence and the fetch policy.
- Update the Tools page copy and the owner-facing explanation of a weak result.

## 13. Acceptance

1. A search with 8 weak cards returns three labelled cards and a qualified
   answer path, not an empty result.
2. A search with zero cards returns `no_relevant_evidence` plus provider health.
3. A probe timeout does not remove the search tools; the tool payload says
   `cached` or `unavailable` and the owner can see it.
4. An unlisted public URL can be fetched within the cap; a private address is
   still refused.
5. The owner sees the provider table and the last probe in Settings.
6. All gates above pass, with the e2e evidence captured.

## 14. Stop conditions

- Stop if the degraded fallback can inject an instruction-bearing card without
  the untrusted frame; fix the frame before shipping.
- Stop if the unlisted fetch path cannot keep the private-address refusal on
  every redirect.
- Re-scope if Eggsearch changes its `provider_status` shape; do not invent a
  second health endpoint.

## 15. Closure evidence and handoff notes

Closure evidence: a record under `plans/closure/autonomy/` with the
implementation commit, the requirement-to-evidence matrix, the exact commands
and results, the migration/rollback evidence, the browser captures for UI work,
and the known risks. A plan is not closed by green tests alone.

This plan is the trust prerequisite for A002–A006. It should land first and
alone: no task, memory or delegation code depends on it, but every one of them
is harder to debug while search lies. Keep the change surface to
`web_search.rs`, `main.rs`, `eggsearch.rs`, the settings type and one Settings
component.
