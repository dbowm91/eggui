# A001 — Search truthfulness and degraded evidence: closure record

Status: **implemented; full gate closure remains blocked** (2026-11-19).
Plan: [A001 — Search truthfulness and degraded evidence](../../implementation/autonomy/001-search-truthfulness.md).
Architecture: [Search integration](../../../architecture/search-integration.md).

Implementation commit: **none**. No commit or push was made; the checkout remains at HEAD main, f1b0ffa (implementation changes are uncommitted).

## What changed

- Added a process-local Eggsearch capability/readiness cache, asynchronous refresh,
  and a bounded status route with readiness timestamps, last error, and provider
  health. Provider status uses Eggsearch's existing MCP tool and is cached for 60
  seconds; no new endpoint or egress destination was added
  (crates/eggui-server/src/main.rs:4255,
  crates/eggui-integrations/src/eggsearch.rs:303).
- Search payloads state readiness. When no strong card survives, the default-on
  fallback returns at most three blocklist-checked weak cards, explicitly labelled
  and framed as untrusted; with no fallback cards (or fallback disabled), the
  payload reports no_relevant_evidence, the filter trace, and provider health
  (crates/eggui-server/src/main.rs:12254,
  crates/eggui-server/src/main.rs:12335,
  crates/eggui-server/src/web_search.rs:45).
- Added default-on web_search_degraded_fallback and
  web_search_allow_unlisted_fetch settings using existing app_settings.
  Unlisted fetches are capped at two per run and still pass the existing public
  HTTP(S), host, and private-address checks; activity labels them
  fetch (unlisted) (crates/eggui-store/src/lib.rs:3304,
  crates/eggui-server/src/main.rs:12459).
- Settings shows readiness, probe time, provider failures, and owner guidance for
  weak evidence; the recovery controls can be disabled independently
  (web/src/lib/components/settings/SettingsPage.svelte:324,
  web/src/lib/components/settings/SettingsPage.svelte:359).
- Extended the MCP fixture for degraded provider state, weak cards, empty results,
  and fetch-destination tracking. Added Settings, weak-only, unlisted/private, and
  empty-result/provider-health browser scenarios. Test provider mocks now honor
  the dispatch-request event sequence, fixing three existing bot dispatch tests
  after readiness activity became an earlier run event
  (web/e2e/search-degraded.spec.ts:42,
  web/e2e/search-degraded.spec.ts:94,
  web/e2e/search-degraded.spec.ts:157,
  crates/eggui-server/src/main.rs:30864).

## Acceptance evidence

| Criterion | Evidence |
|---|---|
| Eight weak cards do not become an empty success; at most three labelled, untrusted cards are returned and the answer is qualified. | web_search::tests::weak_only_filter_outcome_is_capped_at_three_cards (crates/eggui-server/src/web_search.rs:1787); browser scenario at web/e2e/search-degraded.spec.ts:94. |
| An empty result reports no_relevant_evidence, its zero-card trace, and bounded provider health. | Browser scenario at web/e2e/search-degraded.spec.ts:157 asserts Filter: total=0 kept=0 and the degraded Yahoo summary. |
| Readiness is visible and cached readiness expires rather than being silently treated as ready forever. | readiness_cache_keeps_recent_success_and_expires_to_unavailable (crates/eggui-server/src/web_search.rs:1743); status API and Settings browser scenario show current readiness and last probe. |
| An unlisted public URL can be fetched; a private URL is refused and never reaches the fetch destination. | Browser scenario at web/e2e/search-degraded.spec.ts:94 asserts the refusal text and that the mock fetch log contains only the public URL. Server cap/policy are at crates/eggui-server/src/main.rs:12459. |
| Owner sees provider health and the recovery options. | Settings browser scenario at web/e2e/search-degraded.spec.ts:42; captured image: [settings-search-health.png](001/screenshots/settings-search-health.png) (1280×720). |
| No migration or schema change is required. | A001 added no migration and did not raise the schema version; the version is now 44 after the later autonomy milestones (crates/eggui-store/src/lib.rs:51), and no A001 migration path changed. search_truthfulness_settings_default_on_and_persist verifies both defaults and persisted opt-out (crates/eggui-store/src/lib.rs:17290). |

## Verification

| Command | Result |
|---|---|
| EGGUI_DATA_DIR=$PWD/target/a001-test-data EGGUI_CONFIG_DIR=$PWD/target/a001-test-config cargo test -p eggui-server | **865 passed, 0 failed, 4 ignored** (final default/parallel run). |
| EGGUI_DATA_DIR=$PWD/target/a001-test-data EGGUI_CONFIG_DIR=$PWD/target/a001-test-config cargo test -p eggui-server -- --test-threads=1 --quiet | **865 passed, 0 failed, 4 ignored** (serial run). |
| npm --prefix web run check | Passed: 0 Svelte/type errors and 0 warnings. |
| npm --prefix web run build | Passed. Existing Rollup dependency-comment and chunk-size warnings remain. |
| node --check web/e2e/mock-provider.mjs && npx playwright test e2e/search-degraded.spec.ts --list | Passed; 3 A001 tests discovered. |
| npx playwright test e2e/search-degraded.spec.ts e2e/foundation.spec.ts --grep 'search|research' (fresh isolated data/config; ports 4303–4306) | **17 passed**: 3 A001 scenarios and 14 existing search/research scenarios. |
| rustfmt --edition 2024 --check crates/eggui-store/src/lib.rs crates/eggui-integrations/src/eggsearch.rs crates/eggui-server/src/web_search.rs crates/eggui-server/src/main.rs | Passed. |
| git diff --check | Passed. |
| cargo fmt --all -- --check | **Blocked before this change**: the installed rustfmt already reports drift in files unmodified since HEAD (crates/eggui-integrations/src/openai.rs, crates/eggui-store/src/bot_mcp.rs, crates/eggui-server/src/pets.rs, crates/eggui-server/src/questions.rs). A001-owned files pass the scoped check above and were left formatted. |
| EGGUI_DATA_DIR=$PWD/target/a001-rust-data EGGUI_CONFIG_DIR=$PWD/target/a001-rust-config cargo clippy --workspace --all-targets -- -D warnings | **Blocked by untouched lints**: openai.rs:497 (needless_option_as_deref) and eggui-store/src/bot_mcp.rs:165,496,544 (too_many_arguments). A targeted server clippy attempt is blocked by the same dependency lints. |
| cd web && npm exec --yes --package=node@22 -- node node_modules/vitest/vitest.mjs run src --pool=forks --maxWorkers=2 | **989 passed** across 89 test files (0 failed). The plain `npm test` path uses the host Node runtime, whose Undici build cannot start Vitest workers; Node 22 runs the suite. |

Exact passing browser invocation (fresh isolated data/config and non-default ports):

~~~sh
cd /Users/davidbowman/projects/eggui/web && mkdir -p /Users/davidbowman/projects/eggui/target/a001-e2e-data-mvs-57942-closure /Users/davidbowman/projects/eggui/target/a001-e2e-config-mvs-57942-closure && EGGUI_E2E_PORT=4303 EGGUI_MOCK_PROVIDER_PORT=4304 EGGUI_WIDGET_PORT=4305 EGGUI_FIXTURE_PLUGIN_PORT=4306 EGGUI_E2E_DATA_DIR=/Users/davidbowman/projects/eggui/target/a001-e2e-data-mvs-57942-closure EGGUI_E2E_CONFIG_DIR=/Users/davidbowman/projects/eggui/target/a001-e2e-config-mvs-57942-closure npx playwright test e2e/search-degraded.spec.ts e2e/foundation.spec.ts --grep 'search|research'
~~~

## Migration and rollback

No SQL migration was added or changed, no schema version was raised, and the
migration directory is unchanged. Both switches live in the existing settings
store, default to on, and are verified to persist. The owner can restore the
previous behavior by turning off Weak evidence fallback and/or Allow unlisted
public fetch in Settings (also verified through the settings PATCH scenario);
code rollback needs no database migration or data rewrite.

## Known limits / closure status

- A first parallel server run after the fixture-sequence repair had one
  configured_mock_provider_run_is_persisted_before_replay failure. It passed
  in isolation and on the final default full-suite rerun; treat that as a
  possible transient suite flake.
- Browser qualification used the local MCP/provider fixture, not a live
  Eggsearch service.
- Strict workspace formatting and clippy remain red on files unmodified since
  HEAD, so those two gates cannot pass on this checkout without unrelated
  cleanup that is out of A001's scope. The Vitest gate passes on Node 22. This
  record therefore does not claim fully green administrative closure.
- Existing unrelated modified and untracked planning/integration files in the
  checkout were left untouched. No commit or push was made.

## Final line gates

The whole A001–A008 line was gated together after this milestone landed. The
current numbers are in the roadmap's
[final line gates](../../subsystems/autonomy-roadmap.md#final-line-gates); the
table above is this milestone's own point-in-time measurement.
