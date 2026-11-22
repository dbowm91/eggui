# Client API M001 Closure — Shared contract and schema

Status: **closed with known limits**.

## Implementation revision

Implementation changes remain in the authorized checkout and are uncommitted; no commit or push was made.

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

## Known limits

- cargo fmt --all -- --check still reports one pre-existing blank-line difference in untouched crates/eggui-integrations/src/openai.rs:1322. The M001 core files were formatted without touching that integration file.
- The prescribed combined strict Clippy gate is not green on the existing workspace. The --no-deps run reports existing findings in server modules agents.rs, bots/context.rs, questions.rs, web_search.rs and pre-existing functions in main.rs; the dependency-inclusive run also reports findings in untouched integrations/store code. Those findings were not changed here.
- No Playwright run was needed for M001; the web UI was intentionally unchanged.

## Recommendation and handoff

**Closed with known limits.** The schema is frozen at schema/client-api.schema.json, the production route table is schema/client-api-routes.json, and the reference profile is architecture/client-api.md. M002 may consume this schema. The documented formatting and Clippy baselines remain open and are not a reason to alter unrelated code.
