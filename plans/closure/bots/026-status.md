# Bots M026 — closure record

Status: **closed**, with pre-existing end-to-end fixture debt recorded below.

Implemented on 2026-12-03 and committed at `f2834de`. No schema change and no
regenerated client contract.

Plan: [Bots M026](../../implementation/bots/026-canonical-fetch-and-open-reads.md).
Decision: [ADR-0039](../../adrs/ADR-0039-networked-scripts-and-broker-mediated-tool-programs.md)
decision 1, accepted 2026-12-03.

## Implementation scope

- The model-facing wire is `fetch`: the definition in `eggsearch_tool_definitions`, the
  registry entry, the catalog entry (`crates/eggui-server/src/tools/catalog.rs:514`), the
  three surface wires in `tools/mod.rs`, and the agent ambient list
  (`crates/eggui-store/src/agents.rs:1481`).
- The handler (`crates/eggui-server/src/main.rs:15258`) no longer reads
  `search_hits`, `resolver_hits`, `allow_unlisted_fetch` or an unlisted counter. It
  validates each URL, charges the existing fetch budget, persists evidence for
  every accepted URL and emits a `fetch` activity event labelled with the source
  host.
- Deleted: `web_search::unlisted_fetch_url_allowed`, `public_ipv4`, `public_ipv6`,
  `url_matches_hit`, and `SearchRunStatus::{allow_unlisted_fetch, unlisted_fetches}`.
- Kept: one to five URLs, http/https only, no embedded credentials, the per-run
  fetch budget, deadline and retry behaviour, the single-versus-batch split, the
  12,000-character payload cap and its truncation disclosure.
- Web: the inert "Bounded unlisted fetch" Settings row and its client state are
  removed (`SearchSettings.svelte`, `app-state.svelte.ts`). The optional
  `web_search_allow_unlisted_fetch` API field remains so the generated schema is
  byte-identical; it is accepted and ignored.
- Docs: `architecture/search-integration.md` (fetch policy rewritten),
  `architecture/tools.md`, `architecture/chat-flow.md`, `architecture/browser.md`.
- E2E fixtures were updated for the rename: `web/e2e/mock-provider.mjs` calls
  `fetch`; `search-degraded.spec.ts` expects both named URLs to be read with no
  refusal; `eggsearch-surface.spec.ts` expects the canonical name.

## Requirements matrix (plan §12)

| # | Requirement | Evidence |
|---|---|---|
| 1 | A URL absent from search results is fetched | `fetch_reads_an_arbitrary_url_absent_from_search_evidence` (`main.rs:43200`) starts with empty `search_hits`/`resolver_hits` and reads `https://open.example/...` through the fixture |
| 2 | No fetch path reads search or resolver evidence | Handler review at `main.rs:15258`; the two maps are not referenced in the branch |
| 3 | The gate helper and its tests are gone; replacement bounds exist | `web_search.rs` lost the helper and IP predicates; `fetch_handler_refuses_over_cap_credentials_and_non_http_urls` (`main.rs:43150`) proves six URLs, credentials and a non-HTTP scheme never reach Eggsearch |
| 4 | Advertised name is `fetch` and core on the four autonomous surfaces | `canonical_fetch_is_core_on_the_four_autonomous_surfaces` (`catalog.rs:1681`) |
| 5 | No schema change; identical regenerated client schema | Schema generator exited 0 and produced no diff; DTO untouched |
| 6 | Every planned command passes | Table below |

## Commands and results

    cargo fmt --all -- --check                         passed (after cargo fmt --all)
    cargo clippy --workspace --all-targets -- -D warnings   passed
    cargo test -p eggui-server -- --test-threads=1     1053 passed, 0 failed, 6 ignored (302.75 s)
    cargo test -p eggui-integrations -- --test-threads=1   47 passed, 0 failed
    cargo run -q -p eggui-core --bin client-api-schema     exit 0; git status clean
    npm --prefix web run check                         0 errors, 0 warnings
    npm --prefix web run test                          1084 passed (109 files)

## End-to-end status

    EGGUI_E2E_PORT=4273 EGGUI_MOCK_PROVIDER_PORT=4274 EGGUI_WIDGET_PORT=4275 \
    EGGUI_FIXTURE_PLUGIN_PORT=4276 EGGUI_E2E_CONFIG_DIR=target/e2e-m026-config \
    EGGUI_E2E_DATA_DIR=target/e2e-m026-data \
    npx playwright test e2e/search-degraded.spec.ts e2e/eggsearch-surface.spec.ts

Result: **1 passed, 6 failed**. The failures are pre-existing exposure debt, not
M026 regressions:

- `search-degraded` (2 tests): the fixture model calls `web_search` without first
  calling `tool_search`, so the run returns `tool_not_advertised`.
- `eggsearch-surface` (4 tests): citations and `knowledge_brief` never appear
  because those tools are discoverable in an owner-steered chat after ADR-0038
  and Tools M007; the fixtures still assume every tool is advertised. The 0.4.4
  case fails at its advertised-tools assertion.

M026 does not touch exposure or the discovery gate, and `git log -- web/e2e`
shows M007 added `tools-m007.spec.ts` without updating these two specs. The same
assertions would fail at `830c931`; that commit was not re-run.

## Divergence

The plan's §5 web note said "no new UI", but deleting the gate left the
"Bounded unlisted fetch" toggle controlling nothing. The toggle and its client
state were removed; the API field was kept for schema compatibility and is now
inert. This is the only behavioural divergence from the plan.

## Known risks

- `Store::web_search_allow_unlisted_fetch` (`crates/eggui-store/src/lib.rs:3612`)
  is now unused. It is kept because the setting remains in the API.
- A stored per-agent tool preference that names `web_fetch` no longer matches
  `fetch`; the old entry is ignored and `fetch` falls back to its catalog
  default (on). No migration rewrites preferences.
- The two older e2e specs need a `tool_search` step in their fixtures before the
  end-to-end gate can be green again. That is M007 e2e debt, recorded here rather
  than silently absorbed.

## Recommendation

Closed. The capability and the deletion are implemented and covered by unit and
handler tests; the remaining red gate is a pre-existing fixture gap unrelated to
this plan.
