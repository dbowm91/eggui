# H023 — implementation status: router front door, trusted identity, and single-charge limits

Status: **conditionally closed** (reconciled 2026-12-15). The implementation is integrated at `0d4cf2c` with the static-fallback plugin CSP fix at `8c3656b`; integrated formatting, warnings-denied clippy, SQLite/Postgres control suites and the full server suite pass. The required baseline negative runs and browser login smoke remain unverified; see known risks.

Related: H023 plan at ../../implementation/hosting/023-router-front-door-trusted-client-identity-and-single-charge-limits.md; hosting guide at ../../../docs/hosting-deployment.md; ADR-0042, ADR-0045 and ADR-0046.

## Delivered

- **Static front door and security headers** (crates/eggui-server/src/main.rs, router.rs): router and node static fallback use the shared byte/cache/validator/compression handler and shared security-header wrapper. It applies the default app CSP, X-Content-Type-Options: nosniff, Referrer-Policy: no-referrer, and HSTS only for the effective HTTPS scheme. Public static paths are intentionally dispatched before invalid router-token rejection; protected API forwarding still fails closed. Router health/readiness remain public probes. Commit `8c3656b` preserves a plugin-augmented app CSP on the node static fallback; `tests::static_fallback_preserves_the_plugin_augmented_app_csp` covers it.
- **Trusted identity and address accounting** (hosting.rs, router.rs, auth.rs): trusted forwarding values are selected from the right, canonicalized on router forwarding, and used for address/login/audit source identity. A verified configured router token suppresses only the node's duplicate address charge; direct-node charging remains.
- **Bounded state and cleanup** (auth.rs, eggui-control/src/backend.rs, lib.rs, postgres/limits.rs, main.rs): login-failure keys/timestamps are bounded, and hourly bounded stale-rate-bucket cleanup is implemented for SQLite and Postgres.
- **Deployment guidance** (docs/hosting-deployment.md, deploy/nginx/eggui.conf): documents public static/API split, proxy trust, router token, limiter bounds/cleanup, and corrected burst/header example.

## Requirements-to-evidence matrix

| Acceptance item | Evidence and status |
| --- | --- |
| 1. Anonymous router request serves the app shell/assets, while protected API requests remain gated; static content does not open account storage. | router.rs:297-316 dispatches non-API paths before account/session resolution; router::tests::the_router_serves_the_shared_app_shell_assets_and_deep_routes_without_a_session; router::tests::protected_path_without_a_session_is_unauthorized; router::tests::a_router_with_an_unusable_token_file_refuses_to_forward verifies the public shell remains available and an API request returns router_token_unavailable. The parity test checks representation/security headers and body; router::tests::trusted_forwarded_https_static_response_has_hsts_and_default_security_headers verifies HTTPS HSTS; tests::static_fallback_preserves_the_plugin_augmented_app_csp verifies the node fallback keeps the plugin CSP. Browser login smoke is not run. |
| 2. Trusted effective identity uses rightmost forwarding values; untrusted headers are ignored; router forwards canonical values; login uses effective source. | hosting::tests::forwarding_headers_are_honoured_only_from_the_trusted_peer; router::tests::rightmost_trusted_client_is_canonicalized_for_forwarding_and_address_limits; auth::tests::request_security_makes_the_effective_client_the_login_source. |
| 3. A router-forwarded request charges the address bucket once with a configured valid token; direct node traffic charges once; token failures refuse. | router::tests::a_request_through_the_router_consumes_exactly_one_account_token; router::tests::a_direct_node_request_consumes_exactly_one_account_token; router::tests::a_valid_router_token_skips_only_the_nodes_second_address_charge; router/auth token refusal tests. |
| 4. Login limiter keys on effective client and remains bounded while reset/unknown-user behavior is preserved. | auth::tests::request_security_makes_the_effective_client_the_login_source; auth::tests::the_login_failure_map_and_each_key_stay_bounded; existing login-reset, lockout, and wrong-password/unknown-user parity gates passed in auth and the full-server suite. |
| 5. Stale rate buckets are safely bounded/cleaned on both backends, with no schema changes. | eggui-control/src/lib.rs: stale_rate_bucket_cleanup_is_bounded_and_preserves_fresh_levels; eggui-control/src/postgres/limits.rs: stale_rate_bucket_cleanup_is_bounded_and_keeps_fresh_rows; full server/control SQLite and Postgres suites passed. The diff over crates/eggui-control/migrations and crates/eggui-store/migrations is empty. |
| 6. Docs, focused/broad gates, browser smoke, and baseline negative proofs. | Docs/nginx updated. Formatting, clippy, focused gates, full server suite, SQLite and Postgres control suites passed on the integrated branch (including `8c3656b`). Browser smoke and actual negative runs on baseline are outstanding; no failure is claimed for unrun checks. |

## Exact commands and results

Run from /Users/davidbowman/projects/eggui/.worktrees/h023 unless noted.

| Command | Result |
| --- | --- |
| cd web && npm ci && npm run build | Passed. Node v20.20.2 emitted package engine warnings (some packages request Node 22+); npm reported two audit advisories. |
| cargo fmt --all -- --check | Passed (exit 0), rerun after the static-header change. |
| cargo clippy --workspace --all-targets -- -D warnings | Passed (exit 0), rerun after the static-header change. |
| cargo test -p eggui-server --bin eggui -- --test-threads=4 router | Passed after final change: 26 passed, 0 failed (filter includes router, two-node, and related auth tests). |
| cargo test -p eggui-server --bin eggui -- --test-threads=4 auth | Passed earlier in this worktree: 35 passed, 0 failed. |
| cargo test -p eggui-server --bin eggui -- --test-threads=4 rate_limit | Passed earlier: 12 passed, 0 failed. |
| cargo test -p eggui-server --bin eggui -- --test-threads=4 hosting | Passed earlier: 8 passed, 0 failed. |
| cargo test -p eggui-server --bin eggui -- --test-threads=4 two_node | Passed earlier: 4 passed, 0 failed. |
| cargo test -p eggui-server --bin eggui -- --test-threads=4 | Passed after final change: 1,492 passed, 0 failed, 10 ignored (380.27 s). |
| cargo test -p eggui-control --lib | Passed earlier: 62 passed, 0 failed. |
| EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1 | Passed earlier: 62 passed, 0 failed. |

Integrated-branch validation (2026-12-15, from `/Users/davidbowman/projects/eggui`):

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed. |
| `cargo test -p eggui-control --lib` | 65 passed. |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | 65 passed. |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1,525 passed, 0 failed, 10 ignored** (342.98 s), including `tests::static_fallback_preserves_the_plugin_augmented_app_csp`. |

## Baseline negative proofs

The required red-runs on baseline 12557777db70d142a2869cad71b6480cb791634b were not performed in this session. Specifically, there is no observed baseline failure for: (1) router shell returning 401, (2) leftmost XFF spoofing, (3) duplicate address charging, or (4) unbounded login/rate-bucket state. The plan's inspected old-code descriptions are not substitutes for executed negative proofs. A separate baseline checkout would be needed to run those tests; it was not created because this session was constrained to the H023 worktree.

## Migration impact

None. No control/content schema version, migration, route contract, or client API changed. Existing rate-bucket rows remain usable; only sufficiently stale rows are removed after the safe full-refill horizon.

## Known risks and remaining verification

- **Browser login smoke:** not run. The required in-app mcp_browser tool was not present among callable tools; discovery returned only the separate Chrome/Edge browser extension and unrelated browser-scenario tooling. No router-plus-content-node browser fixture was established, and this session did not switch browser surfaces or claim a UI result.
- **Baseline negative proofs:** not run, as detailed above. Baseline worktree authorization is needed to complete them without leaving the assigned H023 tree.
- **Address single-charge deployment:** requires a matching configured router token on router and nodes. Without it, the node continues to charge safely rather than trusting a caller-supplied skip marker.
- **Login failure state:** bounded but remains in-memory/per-process; it is not shared across router processes.
- **Static edge limits:** public shell/assets are served without account/control-plane lookup; deployments still need edge connection/request limits against floods.
- **Web toolchain:** the successful build used Node 20 despite package engine warnings and reported two npm audit advisories.

## Recommendation

**Conditionally closed.** Implementation and all executable automated gates available here pass, with no migration impact. Do not claim full H023 acceptance until the baseline negative proofs and browser login smoke are completed or explicitly waived.
