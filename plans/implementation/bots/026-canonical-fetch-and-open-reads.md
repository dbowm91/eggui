# Bots M026 — Canonical `fetch` and open reads

Status: **closed** (2026-12-03), implemented and committed at `f2834de`; closure
record at [plans/closure/bots/026-status.md](../../closure/bots/026-status.md).
No schema and no client-API change; one recorded divergence (the inert Settings
control was removed, the API field retained). Repository baseline `cc0b7a4`,
clean tree.

Source roadmap: [bots-roadmap](../subsystems/bots-roadmap.md).
Applicable ADRs: ADR-0039 decision 1; [ADR-0037](../adrs/ADR-0037-canonical-tool-surface-and-knowledge-brief.md)
(the canonical surface this completes); ADR-0038 (exposure tiers, unchanged except
for the rename).
Process: [planning process](../003-planning-process.md) §2.

Primary class: capability — one tool's reach, no new storage.

## 1. Objective

Make Eggsearch's canonical `fetch` the model-facing read tool and delete the
provenance gate. After this plan, a run can read any http or https page it names;
the only refusals are malformed input, embedded credentials, more than five URLs,
and the existing byte and time caps.

The upstream call is already canonical. `batch_fetch_focused` sends tool name
`fetch` when the capability is advertised and falls back to `batch_fetch` only
for older servers, and `EggsearchClient::fetch` reads the canonical envelope
(`results[0].response`) with the legacy shape as a fallback
(`crates/eggui-integrations/src/eggsearch.rs`, `batch_fetch_focused` and
`fetch`). What is old is our facade and its authorization rule.

## 2. Readiness and dependencies

- **Hard:** ADR-0039 decision 1 accepted.
- **Interface:** the Eggsearch capability probe (`resolve_capabilities` reports
  `fetch` or `web_fetch`); both paths already exist, so the rename does not
  depend on the upstream version.
- **Operational:** none. The owner's server on 127.0.0.1:4173 must not be restarted
  for this plan; tests use the fixture provider and a local eggsearch fixture.

## 3. Inspected current-state evidence

- `main.rs:6236` `eggsearch_tool_definitions()` declares `web_fetch` whose
  description and parameter text say "from this run's search results".
- `main.rs:15281`ff gates every URL: it looks the URL up in `tools.search_hits`
  and `tools.resolver_hits`, refuses an unlisted URL unless
  `search_status.allow_unlisted_fetch`, refuses a third unlisted URL, and then
  calls `web_search::unlisted_fetch_url_allowed`.
- `crates/eggui-server/src/web_search.rs:534`–`556` implements that check:
  scheme, URL credentials, then a public-IPv4/IPv6 test for a literal host. The
  comment states Eggsearch still owns DNS resolution and redirect checks.
- `main.rs:14016` maps the catalog id to `ToolHandler::WebFetch`.
- `crates/eggui-server/src/tools/catalog.rs` lists `web_fetch` as a
  discoverable entry with `CoreReason::SurfaceMechanism` and core on the autonomous
  surfaces, so it appears in `core_wires()` and in the M007 round-one measurement.
- Tests that encode the gate: `main.rs:25324`
  (`web_fetch_allowlist_preserves_query_and_port_but_ignores_fragments`),
  `main.rs:25588` (`parse_web_fetch_args_accepts_one_to_five_urls_and_dedupes`)
  and `main.rs:31094` (`web_fetch_tool_payload_truncation_is_disclosed`).
- `architecture/search-integration.md:64` describes the evidence-bound read and
  its one-step escalation.

## 4. Invariants and non-goals

**Invariants.** Eggsearch remains the fetcher and the owner of DNS and redirect
checks. The tool stays read-only: GET-like reads only, no request headers, no POST.
At most five URLs per call, the existing per-item character cap, the existing
deadline, and the existing payload truncation disclosure. The run's fetch count is
still recorded for cost accounting; it is no longer an authorization counter.

**Non-goals.** Adding headers, cookies, methods or authentication. Changing
`web_search`, `research` or `knowledge_brief`. Changing the exposure tiers or
the round-one budget beyond the renamed wire. Adding a URL registry, allowlist or
per-run policy. Changing Eggsearch's own destination policy.

## 5. Expected changes

- **Protocol:** none. The tool name changes from `web_fetch` to `fetch`; the
  parameters stay `url` and `urls` with the same bounds.
- **Storage:** none.
- **Server:** the definition, the registry entry, the catalog entry and the handler.
  The handler loses the `search_hits`/`resolver_hits` lookup, the
  `allow_unlisted_fetch` branch and the unlisted counter, and calls
  `state.eggsearch.fetch` for one URL and the batch form for several.
- **Search:** `unlisted_fetch_url_allowed`, `public_ipv4` and `public_ipv6`
  are deleted when nothing else uses them.
- **Web:** any label sourced from the tool id becomes `fetch`; no new UI.
- **Docs:** `architecture/search-integration.md` and `architecture/tools.md`.

## 6. Ordered work packages

**WP1 — Rename the surface.** Change the definition name and descriptions, the
registry id, the catalog entry and every core-wire reference. Update the M007 tests
that name the wire, without asserting a frozen core list. Acceptance: a discovery
call returns `fetch`; no `web_fetch` appears in an advertised set.

**WP2 — Delete the gate.** Remove the three refusal branches and call the client
directly. Keep argument parsing and the five-URL cap. Acceptance: a URL absent from
`search_hits` is fetched; the fixture records no "not in this run's search
results" error; the `search_status` unlisted fields are removed if unused.

**WP3 — Delete the destination helper and its tests.** Remove
`unlisted_fetch_url_allowed` and the public-IP helpers, and replace the three
gate tests with: arbitrary URL accepted, six URLs refused, credentials-in-URL
refused, non-http scheme refused, truncation still disclosed.

**WP4 — Docs and evidence.** Update the two architecture documents and record the
commands and results in the closure record.

## 7. Crash, cancel, error and concurrency semantics

No new durable state, so no recovery change. A cancelled run stops as today. An
Eggsearch error is a tool result, not a run failure. Concurrent fetches are bounded
by the existing per-run fetch budget; the deletion does not raise it.

## 8. Migration and compatibility

No migration. A stored transcript that names `web_fetch` is historical text; a
live model call to `web_fetch` is refused as an unknown tool, which is acceptable
because runs are not resumed across the rename. If a compatibility alias is wanted
later, it must be hidden from advertisement and covered by its own test.

## 9. Tests

- Unit: argument parsing (one to five, dedupe, fragment handling), scheme and
  credential refusal.
- Handler: an unlisted URL is fetched through the eggsearch fixture; the response
  is framed as untrusted text; truncation is disclosed.
- Catalog: the renamed entry keeps its tier and core rule; `core_wires()` names
  `fetch` on the four autonomous surfaces.
- Regression: the M007 round-one measurement still runs and reports the renamed
  wire.

## 10. Verification commands (planned)

    cargo fmt --all -- --check
    cargo clippy --workspace --all-targets -- -D warnings
    cargo test -p eggui-server -- --test-threads=1
    cargo test -p eggui-integrations -- --test-threads=1
    cargo run -q -p eggui-core --bin client-api-schema
    npm --prefix web run check

The schema command must reproduce the file byte-for-byte; the rename does not touch
the client contract.

## 11. Docs

`architecture/search-integration.md`: replace the evidence-bound section with the
open-read rule and what Eggsearch still owns. `architecture/tools.md`: the core
wire table and any sentence naming `web_fetch`.

## 12. Acceptance

1. A URL that never appeared in search results is fetched successfully.
2. No fetch path reads `search_hits` or `resolver_hits`.
3. `unlisted_fetch_url_allowed` and its tests are gone; the replacement tests
   cover scheme, credentials, the five-URL cap and truncation.
4. The advertised name is `fetch`; discovery finds it; the four autonomous
   surfaces list it in `core_wires()`.
5. No schema change and an identical regenerated client schema.
6. Every command in §10 passes on the committed tree.

## 13. Stop conditions

Stop if the fetch handler turns out to share state with `web_search` in a way that
cannot be separated without changing search behavior; if Eggsearch's canonical
`fetch` cannot return a single document for an arbitrary URL (then the plan is
re-scoped against the capability probe); or if a reviewer proposes keeping any
destination rule — that is an ADR-0039 change, not a work-package detail.

## 14. Closure and handoff

Closure needs the implementation commit, a requirements-to-evidence matrix for
§12, the exact commands and results, the renamed docs, and a note on any call site
that still says `web_fetch`. A divergence from this plan is recorded in the plan,
not silently absorbed.
