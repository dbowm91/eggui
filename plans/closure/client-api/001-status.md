# Client API M001 Closure — Shared contract and schema

Status: **closed**.

## Implementation revision

The M001/M002 implementation was committed as `ba39a43` and pushed to `origin/main`. The formatting/strict-Clippy follow-up was committed as `2763147` and pushed to `origin/main`.

## Final schema snapshot and M002 lineage

M002's generated-client integration exposed a serialization/nullability mismatch in the initial schema snapshot. The schema was corrected at its Rust source and regenerated; it was not hand-edited, and the TypeScript remains generated from the Rust-derived schema rather than a parallel contract. The accepted frozen snapshot used by M002 is `schema/client-api.schema.json`, SHA-256 `848ddaecb5889147b4d15c7537cded0160720a925b2d4a9a2cb4b4971df3532a`. The production-route manifest is `schema/client-api-routes.json`, SHA-256 `02c5eef116af9cff5df66261b7f0fac24cfbf85ae8d7c5c6ca9d2d736e88bfcb`. M002 regenerated its checked-in TypeScript from this final schema and the generated-type drift check passes.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Shared wire DTOs, optional retry hint, event and open content-part model | crates/eggui-core/src/client_api_dtos.rs, crates/eggui-core/src/client_api_inline_dtos.rs and crates/eggui-core/src/client_api.rs; core tests cover optional retry_after_ms, unknown-part round trips, event kinds, all 216 API aliases and 69 inline shapes. |
| Frozen JSON Schema regenerates from Rust | schema/client-api.schema.json and client_api::tests::checked_in_schema_matches_the_rust_wire_types pass. |
| Production routes are classified and locked to fn app | schema/client-api-routes.json and crates/eggui-server/src/client_api_contract.rs; the method/path inventory test passes. |
| Handler JSON remains unchanged for the large groups | Populated conversation, run, agent, bot, memory and library goldens in crates/eggui-server/src/main.rs; focused golden test and complete server suite pass. |
| Local client profile documents admission, streams, bytes and domain/host rule | architecture/client-api.md. |
| M001 does not change the web UI or admission | web/src/lib/api.ts remained unmodified during M001; no Host/Origin admission code was changed. |

## Verification

- cargo run --offline -p eggui-core --bin client-api-schema -- schema/client-api.schema.json — passed; snapshot regenerated.
- cargo test --offline -p eggui-core -- --test-threads=1 — 22 passed against the final schema snapshot.
- cargo test --offline -p eggui-server -- --test-threads=1 --quiet — 886 passed, 4 ignored, 0 failed; used fresh target EGGUI_DATA_DIR and EGGUI_CONFIG_DIR.
- cargo clippy --offline -p eggui-core --all-targets --no-deps -- -D warnings — passed.
- Focused server golden test — passed using fresh target data/config directories.

## Verification follow-up after M002

- `cargo fmt --all --check` — passed after the pre-existing extra blank line in `crates/eggui-integrations/src/openai.rs:1322` was removed.
- `cargo clippy --offline -p eggui-core -p eggui-server --all-targets -- -D warnings` — passed after resolving the existing findings across integrations, store, and server code. No lint suppressions or threshold reductions were added.
- `cargo test --offline -p eggui-integrations -- --test-threads=1 --quiet` — 31 passed.
- `cargo test --offline -p eggui-store -- --test-threads=1 --quiet` — 252 passed.
- Full server suite with fresh `EGGUI_DATA_DIR` and `EGGUI_CONFIG_DIR` under `target/` — 887 passed, 4 ignored, 0 failed.
- M001 itself did not require a Playwright run; M002's full browser suite passed as recorded in its closure.

## Recommendation and handoff

**Closed.** The accepted schema is frozen at `schema/client-api.schema.json`, the production route table is `schema/client-api-routes.json`, and the reference profile is `architecture/client-api.md`. M002 consumes the final Rust-generated schema snapshot documented above; formatting and strict Clippy gates now pass.
