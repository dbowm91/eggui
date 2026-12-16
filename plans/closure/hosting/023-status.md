# H023 — implementation status: router front door, trusted identity, and single-charge limits

Status: **closed** (reconciled 2026-12-15). The implementation is integrated at `0d4cf2c` with the static-fallback plugin CSP fix at `8c3656b`; the H031 corrective (uncommitted working tree) resolves the production transport peer, fail-closed limiter and router CSP parity, and discharges the previously outstanding baseline negative proofs and browser login smoke. Integrated formatting, warnings-denied clippy, SQLite/Postgres control suites and the full server suite pass. No control/content schema change.

Related: [H023 plan](../../implementation/hosting/023-router-front-door-trusted-client-identity-and-single-charge-limits.md), [H031 closure](031-status.md), [H031 plan](../../implementation/hosting/031-h023-corrective-production-peer-identity-limiter-and-csp-parity.md), [hosting deployment guide](../../../docs/hosting-deployment.md), [nginx example](../../../deploy/nginx/eggui.conf), [H030 closure](030-status.md), [H032 closure](032-status.md), [H033 closure](033-status.md), ADR-0042, ADR-0045 and ADR-0046.

## Delivered

- **Static front door and security headers** (`crates/eggui-server/src/main.rs`, `router.rs`): router and node static fallback use the shared byte/cache/validator/compression handler and shared security-header wrapper. It applies the default app CSP, X-Content-Type-Options: nosniff, Referrer-Policy: no-referrer, and HSTS only for the effective HTTPS scheme. Public static paths are intentionally dispatched before invalid router-token rejection; protected API forwarding still fails closed. Router health/readiness remain public probes. Commit `8c3656b` preserves a plugin-augmented app CSP on the node static fallback; `tests::static_fallback_preserves_the_plugin_augmented_app_csp` covers it. H031 makes the router startup read the same plugin/widget/preview configuration and call the same `plugins::app_csp` builder as the node without opening account storage; `tests::node_and_router_static_fallbacks_agree_on_plugin_csp_and_worker_override` and `node_and_router_static_fallbacks_agree_on_default_csp_and_https_hsts` cover both roles, and `tests::worker_assets_are_recognized_for_their_own_csp` covers `data-worker-*.js`.
- **Trusted identity and address accounting** (`hosting.rs`, `router.rs`, `auth.rs`, `main.rs`): trusted forwarding values are selected from the right, canonicalized on router forwarding, and used for address/login/audit source identity. The production peer comes from the existing `ConnectionInfoExt` inserted by `eggserve-server` (`src/auth.rs:240-280`). The router charges the effective address bucket unconditionally before account resolution; a missing transport peer uses the fixed bounded sentinel `0.0.0.0:0` and ignores forwarded headers rather than trusting them. A verified configured router token suppresses only the node's duplicate address charge; direct-node charging remains. Node admin audit records the transport source (`src/admin.rs:86-150,464-479`; peer resolution in `src/main.rs:26359-26367`).
- **Bounded state and cleanup** (`auth.rs`, `eggui-control/src/backend.rs`, `lib.rs`, `postgres/limits.rs`, `main.rs`): login-failure keys and per-key timestamps are bounded at 4,096 keys and six timestamps per key; active lockouts are never evicted. At capacity an unseen key is refused fail-closed with HTTP 429 and a bounded retry wait before account lookup or Argon2 work, with the same status/body shape/time for existing and unknown unseen usernames. Hourly bounded stale-rate-bucket cleanup is implemented for SQLite and Postgres.
- **Deployment guidance** (`docs/hosting-deployment.md`, `deploy/nginx/eggui.conf`): documents public static/API split, proxy trust, router token, limiter bounds/cleanup, corrected burst/header example, the missing-peer sentinel, single-charge behavior, CSP parity and the hard-crash/limiter limits.

## Requirements-to-evidence matrix

| Acceptance item | Evidence and status |
| --- | --- |
| 1. Anonymous router request serves the app shell/assets, while protected API requests remain gated; static content does not open account storage. | **Met.** `router.rs` dispatches non-API paths before account/session resolution; `router::tests::the_router_serves_the_shared_app_shell_assets_and_deep_routes_without_a_session`; `router::tests::protected_path_without_a_session_is_unauthorized`; `router::tests::a_router_with_an_unusable_token_file_refuses_to_forward` verifies the public shell remains available and an API request returns `router_token_unavailable`. `router::tests::trusted_forwarded_https_static_response_has_hsts_and_default_security_headers` verifies HTTPS HSTS; `tests::static_fallback_preserves_the_plugin_augmented_app_csp` verifies the node fallback keeps the plugin CSP; `tests::node_and_router_static_fallbacks_agree_on_plugin_csp_and_worker_override` and `tests::node_and_router_static_fallbacks_agree_on_default_csp_and_https_hsts` verify router/node parity. Browser login smoke through the HTTPS router front door passed 4 tests in `web/e2e/hosting-h031.spec.ts`. |
| 2. Trusted effective identity uses rightmost forwarding values; untrusted headers are ignored; router forwards canonical values; login uses effective source. | **Met.** `hosting::tests::forwarding_headers_are_honoured_only_from_the_trusted_peer`, `router::tests::production_router_resolves_the_connection_peer_for_charge_and_forwarding`, `router::tests::rightmost_trusted_client_is_canonicalized_for_forwarding_and_address_limits`, `router::tests::missing_transport_peer_uses_the_fixed_sentinel_and_ignores_forwarded_values`, `auth::tests::request_security_makes_the_effective_client_the_login_source`, and `tests::production_admin_audit_records_the_transport_connection_peer`. |
| 3. A router-forwarded request charges the address bucket once with a configured valid token; direct node traffic charges once; token failures refuse. | **Met.** `router::tests::a_request_through_the_router_consumes_exactly_one_account_token`, `router::tests::a_direct_node_request_consumes_exactly_one_account_token`, `router::tests::a_valid_router_token_skips_only_the_nodes_second_address_charge`, `router::tests::the_router_still_enforces_the_source_address_budget_once`, and the router/auth token refusal tests. |
| 4. Login limiter keys on effective client and remains bounded while reset/unknown-user behavior is preserved. | **Met.** `auth::tests::request_security_makes_the_effective_client_the_login_source`, `auth::tests::the_login_failure_map_and_each_key_stay_bounded`, `auth::tests::a_full_set_of_active_lockouts_refuses_new_usernames_and_preserves_lockouts`, `auth::tests::an_empty_admission_reservation_is_released_on_control_failure`, plus existing reset/lockout and wrong-password/unknown-user tests. |
| 5. Stale rate buckets are safely bounded/cleaned on both backends, with no schema changes. | **Met.** `eggui-control/src/lib.rs::stale_rate_bucket_cleanup_is_bounded_and_preserves_fresh_levels`; `eggui-control/src/postgres/limits.rs::stale_rate_bucket_cleanup_is_bounded_and_keeps_fresh_rows`; control SQLite and Postgres suites pass 67/67 each. The diff over `crates/eggui-control/migrations` and `crates/eggui-store/migrations` is empty. |
| 6. Docs, focused/broad gates, browser smoke, and baseline negative proofs. | **Met.** Docs and nginx updated. Formatting, warnings-denied clippy, focused filters, full server suite, SQLite/Postgres control suites pass. Browser login smoke passed 4/4 through the router front door. Baseline negative probes on clean `1255777` failed 4/4 as expected; the existing `auth.spec.ts` envelope difference is recorded below. |

## Exact commands and results

Run from `/Users/davidbowman/projects/eggui` (final integrated tree; H031 changes are uncommitted). Earlier worktree runs produced lower historical counts; the final counts below supersede them.

| Command | Result |
| --- | --- |
| `cargo fmt --all -- --check` | Passed. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Passed. |
| `cargo test -p eggui-server --bin eggui -- router --test-threads=1` | **32 passed, 0 failed** (9.14 s). |
| `cargo test -p eggui-server --bin eggui -- auth --test-threads=1` | **42 passed, 0 failed** (12.01 s). |
| `cargo test -p eggui-server --bin eggui -- hosting --test-threads=1` | **8 passed, 0 failed**. |
| `cargo test -p eggui-server --bin eggui -- plugins --test-threads=1` | **49 passed, 0 failed** (0.54 s). |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1,550 passed, 0 failed, 10 ignored** (367.24 s). |
| `cargo test -p eggui-control --lib` | 67 passed, 0 failed. |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | 67 passed, 0 failed. |
| `git diff --exit-code -- crates/eggui-control/migrations crates/eggui-store/migrations` | Passed; empty migration diff. |
| `git diff --check` | Passed. |

### Baseline negative proofs (executed)

A disposable worktree of clean `1255777db70d142a2869cad71b6480cb791634b` with its own target directory carried the four test-only probes; no product code changed there. Command:

```sh
CARGO_TARGET_DIR=/Users/davidbowman/projects/eggui/target/h023-baseline-neg \
  cargo test -p eggui-server --bin eggui -- h031_baseline_negative --test-threads=1
```

Result: **0 passed, 4 failed**:

- `auth::tests::h031_baseline_negative_login_failure_map_is_bounded`: `baseline login failure map grew to 4097 keys`.
- `router::tests::h031_baseline_negative_leftmost_forwarded_address_is_not_effective`: left `203.0.113.7`, right `198.51.100.1`; `baseline trusted the leftmost X-Forwarded-For value`.
- `router::tests::h031_baseline_negative_shell_and_address_charge`: `baseline router produced no address charge row` (charge assertion reached before the shell assertion; earlier probe observed shell 401 vs 200).
- `router::tests::h031_baseline_negative_spoofed_forwarding_is_canonical`: left `Some("203.0.113.7")`, right `Some("127.0.0.1")`; `baseline router forwarded attacker-supplied X-Forwarded-For`.

The temporary worktree and target directory were removed. On the current tree the production-peer, single-charge, limiter and CSP tests all pass.

### Browser login smoke

Content node + router + nginx TLS proxy at `https://127.0.0.1:8443`; services were stopped after the run.

| Command | Result |
| --- | --- |
| `EGGUI_E2E_BASE_URL=https://127.0.0.1:8443 EGGUI_E2E_IGNORE_HTTPS_ERRORS=1 NODE_EXTRA_CA_CERTS=<abs>/target/h031-browser-smoke/nginx/cert.pem EGGUI_E2E_PORT=8443 EGGUI_MOCK_PROVIDER_PORT=4174 EGGUI_FIXTURE_PLUGIN_PORT=4176 EGGUI_WIDGET_PORT=4285 npx --prefix web playwright test e2e/hosting-h031.spec.ts --reporter=list` | **4 passed**. |
| Existing `web/e2e/auth.spec.ts` through the same router | **3 passed, 1 failed** only because of an observed response-envelope difference (`{"error":{"code":"no_account",...}}` through the router envelope versus direct-node `{code:"unauthenticated"}`). The dedicated H031 spec supplies the login evidence; H031 did not change or mask that envelope, and it is not claimed as fixed. |

## Migration impact

None. No control/content schema version, migration, route contract, DTO or client API changed. Existing rate-bucket rows remain usable; only sufficiently stale rows are removed after the safe full-refill horizon.

## Known risks and remaining verification

- **Address single-charge needs matching deployment configuration.** A router and every content node must use the same configured `EGGUI_ROUTER_TOKEN_FILE`. Without it the node keeps charging safely rather than trusting a caller-supplied skip marker, so total address charges can be two.
- **Login failure state is in-memory and per process.** It is bounded but is not shared across router processes, and a restart clears it. Cross-process login limiting would require a shared store/schema decision outside H023.
- **Static edge limits.** Public shell/assets are served without account/control-plane lookup; deployments still need edge connection/request limits against floods.
- **Existing auth.spec.ts response envelope.** Recorded above as an observed difference; not claimed as a H023/H031 regression and not claimed fixed.
- **Deployment guide is guidance.** A public Internet proxy deployment, systemd/launchd boot and public-URL browser run are not claimed by this closure; the passed browser smoke is a local HTTPS router front door.

## Recommendation

**Closed.** Implementation, production peer identity, single-charge accounting, fail-closed limiter, shared CSP parity, docs, automated gates, executed baseline negative proofs and browser login smoke are complete, with no schema migration. The remaining deployment/edge/limiter-scope limits are operational constraints, not H023 acceptance items.
