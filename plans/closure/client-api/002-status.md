# Client API M002 Closure — Web UI generated client

Status: **closed**.

## Implementation revision

The M001/M002 implementation was committed as `ba39a43` and pushed to `origin/main`; the formatting/strict-Clippy follow-up was committed as `2763147` and pushed to `origin/main`. The original base was `4abd0c9ac33e9f5d2b68ab4d592b5b14bf1a6334`.

## Contract snapshot and lineage

During generated-client integration, M002 exposed a serialization/nullability mismatch in the initial schema snapshot. The Rust schema source was corrected and the schema regenerated; neither the JSON Schema nor generated TypeScript was hand-edited as a parallel contract. The final frozen input used by the generator is `schema/client-api.schema.json`, SHA-256 `848ddaecb5889147b4d15c7537cded0160720a925b2d4a9a2cb4b4971df3532a`. The route manifest is `schema/client-api-routes.json`, SHA-256 `02c5eef116af9cff5df66261b7f0fac24cfbf85ae8d7c5c6ca9d2d736e88bfcb`. The M001 closure record now records these final snapshots and their lineage into M002.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| TypeScript remains generated from the Rust-owned frozen schema | `web/scripts/client-api-types.mjs` emits and checks `web/src/lib/client-api.generated.ts`. `npm run check:client-api-types` is part of `npm run check` and passes against the final schema hash above. |
| Canonical UI uses generated wire types with its existing relative-URL behavior | `web/src/lib/api.ts` imports generated types; the default stays relative, and an explicit origin is joined without a duplicate slash. The Svelte app does not set a base URL. |
| Unknown event kinds remain tolerated | `api.test.ts` verifies an unknown event is delivered without rejection; no new event branch or rendering behavior was added. |
| Omitted optional question choices fit the existing UI state | `app-state.svelte.ts:3887` normalizes omitted `question.options` to `[]`, matching the existing free-form-question state. The `currentConversation` return type is narrowed to the generated conversation detail shape. Existing supplied choices and UI branches are unchanged. |
| Non-browser local calls preserve admission and SSE behavior | `client_api_reference_smoke_uses_local_admission_and_offline_replay` in `crates/eggui-server/src/main.rs` performs a health read with matching `Host`, creates a conversation with matching `Host` and `Origin`, confirms a POST without `Origin` returns 403 `invalid_origin`, and reads/parses a completed offline SSE frame. It uses fresh data/config directories under `target/` and makes no provider call. |
| No additional UI or security surface | The existing Svelte app remains canonical; no new frontend, SQL migration, route, authentication/CORS change, missing-Origin exception, or non-loopback bind was introduced. |

## Verification

- `cargo run --offline -p eggui-core --bin client-api-schema -- schema/client-api.schema.json` — passed; generated snapshot matches the final hash above.
- `cargo test --offline -p eggui-core -- --test-threads=1` — 22 passed.
- `cargo test --offline -p eggui-server client_api_reference_smoke_uses_local_admission_and_offline_replay -- --test-threads=1` — 1 passed.
- Full `eggui-server` suite with a fresh `EGGUI_DATA_DIR` and `EGGUI_CONFIG_DIR` under `target/` — 887 passed, 4 ignored, 0 failed.
- `npx --yes --package=node@22 -c 'npm run check'` — generated-type drift check passed; `svelte-check` reported 0 errors and 0 warnings.
- `npx --yes --package=node@22 -c 'npm run test'` — 101 files and 1,032 tests passed.
- `npx --yes --package=node@22 -c 'npm run build'` — production build passed.
- Full Playwright suite, one worker and isolated `target/client-api-e2e-full-data` / `target/client-api-e2e-full-config` — 158/158 passed. Tracked screenshots were restored; no screenshot churn is included in this closure.
- `cargo clippy --offline -p eggui-core --all-targets --no-deps -- -D warnings` — passed.
- `cargo clippy --offline -p eggui-core -p eggui-server --all-targets -- -D warnings` — passed with no lint suppressions or threshold reductions.
- `cargo fmt --all --check` — passed.
- `cargo test --offline -p eggui-integrations -- --test-threads=1 --quiet` — 31 passed; `cargo test --offline -p eggui-store -- --test-threads=1 --quiet` — 252 passed.
- Full server suite with fresh `EGGUI_DATA_DIR` and `EGGUI_CONFIG_DIR` under `target/` — 887 passed, 4 ignored, 0 failed.
- `git diff --check` — passed.

## Scope boundaries

Remote access remains unauthorized: Host/Origin admission and loopback binding are unchanged. A future frontend requires its own implementation plan; remote access requires a separate security ADR. These are product scope boundaries, not unresolved M001/M002 verification failures.

## Recommendation and handoff

**Closed.** M001 and M002 prove that the canonical web UI consumes the final Rust-generated local contract and that one offline non-browser client can use its HTTP/SSE surface without weakening loopback Host/Origin admission.
