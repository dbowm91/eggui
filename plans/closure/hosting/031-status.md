# H031 — implementation status: production peer identity, fail-closed login limiting, and router CSP parity

Status: **closed** (2026-12-15; implemented in the uncommitted working tree). The production transport-peer resolution, canonical forwarding and single address charge, fail-closed login limiter, shared router/node CSP, H023 baseline negative proofs and HTTPS browser login smoke are complete. H023's conditional items are discharged and [H023](023-status.md) is closed. No control/content schema migration, route, DTO, cookie/session, password, attachment-key or bundle-format change.

Related: [H031 plan](../../implementation/hosting/031-h023-corrective-production-peer-identity-limiter-and-csp-parity.md), [H023 closure](023-status.md), [H023 plan](../../implementation/hosting/023-router-front-door-trusted-client-identity-and-single-charge-limits.md), [H030 closure](030-status.md), [H032 closure](032-status.md), [H033 closure](033-status.md), [hosting roadmap](../../subsystems/hosting-roadmap.md), [deployment guide](../../../docs/hosting-deployment.md), and [nginx example](../../../deploy/nginx/eggui.conf).

## What landed

- **Production transport peer and canonical identity.** `auth::transport_peer`, `auth::preferred_peer` and `auth::request_peer` resolve the peer from the existing `ConnectionInfoExt` inserted by `eggserve-server`, with `ConnectInfo` retained for direct axum tests (`crates/eggui-server/src/auth.rs:240-280`). The router reads that peer instead of skipping when it is absent; it charges the effective address bucket unconditionally before forwarding, replaces incoming `X-Forwarded-For`/`-Proto`/`-Host` with canonical effective values, and derives cookie/HSTS scheme from the effective HTTPS scheme (`src/router.rs:374-620`, `src/hosting.rs`). When no transport peer can be resolved, forwarded headers are untrusted and the router charges the fixed sentinel `0.0.0.0:0` rather than attacker-controlled header text. The node keeps the verified-router-token exception, so a configured router+node pair charges exactly one address token in total; direct node requests charge once, and token refusal charges nothing. Node admin audit records the effective transport source (`src/admin.rs:86-150,464-479`; peer resolution in `src/main.rs:26359-26367`).
- **Fail-closed login limiter at capacity.** `LoginFailureLimiter` has a 4,096-key bound and six timestamps per key (`src/auth.rs:495-610`). Active lockouts are never evicted to make room. Once the map is full of active lockouts, an unseen key is refused with the same bounded HTTP 429 `rate_limited` response and `Retry-After` before account lookup or Argon2 work; existing keys keep their normal threshold/expiry semantics. An empty admission reservation is released on control/verification error, and concurrent attempts cannot bypass the bound. The refusal path runs before account lookup and hashing and is identical for existing and unknown unseen usernames, so it adds no username-existence or timing oracle.
- **Shared router/node CSP and security headers.** The router startup reads the same plugin configuration, widget origin and preview origin as the content node and computes `plugins::app_csp(widget_origin, preview_origin)` without opening an account database or starting a plugin sandbox (`src/main.rs:1348-1390`). Router and node static fallbacks emit identical app CSP and security headers; worker assets matching `data-worker-*.js` receive `plugins::WORKER_ASSET_CSP` at both roles; HSTS follows the effective HTTPS scheme. Public router static serving still does not open account storage and protected API paths remain gated.
- **H023 evidence discharge.** Four baseline negative probes were executed on a clean baseline and all failed as expected; the router-front-door browser login smoke passed over real HTTPS. The existing `web/e2e/auth.spec.ts` run through the router had three passes and one observed response-envelope difference (noted below; not changed by H031).

## Requirements-to-evidence

| Acceptance item | Evidence and status |
|---|---|
| 1. Production `AxumService`+`eggserve-server` path resolves `ConnectionInfoExt` on router and node; trusted forwarding is honored, untrusted ignored, canonical forwarding, cookie/HSTS and admin audit source | **Met.** `router::tests::production_router_resolves_the_connection_peer_for_charge_and_forwarding`, `router::tests::missing_transport_peer_uses_the_fixed_sentinel_and_ignores_forwarded_values`, `router::tests::rightmost_trusted_client_is_canonicalized_for_forwarding_and_address_limits`, `tests::production_admin_audit_records_the_transport_connection_peer`, `tests::the_request_peer_is_the_transport_connection_address`, `auth::tests::request_security_makes_the_effective_client_the_login_source`, `hosting::tests::forwarding_headers_are_honoured_only_from_the_trusted_peer`. |
| 2. Router-forwarded and direct node requests charge the address bucket once in total; token failure refuses; missing peer never skips charging or trusts headers | **Met.** `router::tests::a_request_through_the_router_consumes_exactly_one_account_token`, `router::tests::a_direct_node_request_consumes_exactly_one_account_token`, `router::tests::the_router_still_enforces_the_source_address_budget_once`, `router::tests::a_valid_router_token_skips_only_the_nodes_second_address_charge`, `router::tests::missing_transport_peer_uses_the_fixed_sentinel_and_ignores_forwarded_values`, and the router-token refusal tests. |
| 3. At 4,096 active lockouts an unseen username is refused fail-closed, map unchanged, lockouts preserved, no unlimited guessing, no enumeration oracle | **Met.** `auth::tests::a_full_set_of_active_lockouts_refuses_new_usernames_and_preserves_lockouts` asserts the bounded refusal, unchanged map/lockouts and same refusal for existing/unknown unseen usernames; `auth::tests::the_login_failure_map_and_each_key_stay_bounded`; `an_empty_admission_reservation_is_released_on_control_failure`; `request_security_makes_the_effective_client_the_login_source`. Admission runs before lookup and hashing in `src/auth.rs:812-835`. |
| 4. Router and node static fallbacks emit identical default/plugin/preview/worker CSP and security headers, including HTTPS/HSTS; router static opens no account store | **Met.** `tests::node_and_router_static_fallbacks_agree_on_plugin_csp_and_worker_override`, `tests::node_and_router_static_fallbacks_agree_on_default_csp_and_https_hsts`, `tests::static_fallback_preserves_the_plugin_augmented_app_csp`, `tests::worker_assets_are_recognized_for_their_own_csp`, `plugins::tests::app_csp_adds_only_the_exact_frame_origins`, `router::tests::trusted_forwarded_https_static_response_has_hsts_and_default_security_headers`, `router::tests::the_router_serves_the_shared_app_shell_assets_and_deep_routes_without_a_session`, `router::tests::protected_path_without_a_session_is_unauthorized`. |
| 5. H023 baseline negative proofs fail at baseline and pass here; browser login smoke through the router is executed and recorded | **Met.** Baseline `1255777`: 0 passed / 4 failed for the injected probes below. Browser smoke: 4 passed in `e2e/hosting-h031.spec.ts` against the HTTPS router front door at `https://127.0.0.1:8443`. |
| 6. No schema/route/DTO/cookie/session/password/bundle change; H023 closure, deployment docs, registry and roadmap reconciled; closure record has exact commands/results and no secret | **Met.** Migration diff empty; control schema 9. Reconciled [H023](023-status.md), [H031 plan](../../implementation/hosting/031-h023-corrective-production-peer-identity-limiter-and-csp-parity.md), [deployment guide](../../../docs/hosting-deployment.md), [registry](../../registry.md), [roadmap](../../subsystems/hosting-roadmap.md), and this record. No secret appears in any command, log, report, screenshot or this closure. |

## Exact commands and results

Final host: Apple M4 Pro, macOS 26.6.2 arm64; run from `/Users/davidbowman/projects/eggui`.

| Command | Result |
|---|---|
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

### Baseline negative proofs

A disposable worktree of clean `1255777db70d142a2869cad71b6480cb791634b` with its own `CARGO_TARGET_DIR` carried only the four test-only negative probes; no product code was changed there, and the probes are not retained in the branch (only the recorded failure assertions below remain). Command:

```sh
CARGO_TARGET_DIR=/Users/davidbowman/projects/eggui/target/h031-baseline-neg \
  cargo test -p eggui-server --bin eggui -- h031_baseline_negative --test-threads=1
```

Result: **0 passed, 4 failed**. The failing assertions were:

- `auth::tests::h031_baseline_negative_login_failure_map_is_bounded`: `baseline login failure map grew to 4097 keys`.
- `router::tests::h031_baseline_negative_leftmost_forwarded_address_is_not_effective`: left `203.0.113.7`, right `198.51.100.1` — `baseline trusted the leftmost X-Forwarded-For value`.
- `router::tests::h031_baseline_negative_shell_and_address_charge`: `baseline router produced no address charge row` (the charge assertion was reached before the shell assertion; the earlier probe observed shell 401 versus 200).
- `router::tests::h031_baseline_negative_spoofed_forwarding_is_canonical`: left `Some("203.0.113.7")`, right `Some("127.0.0.1")` — `baseline router forwarded attacker-supplied X-Forwarded-For`.

The temporary worktree and target directory were removed. On the current tree the corresponding production-peer, single-charge, fail-closed limiter, CSP parity and shell tests all pass.

### Browser login smoke through the router front door

Content node + router + nginx TLS proxy on `https://127.0.0.1:8443` (loopback certificate under `target/h031-browser-smoke/nginx/`), then:

```sh
EGGUI_E2E_BASE_URL=https://127.0.0.1:8443 \
EGGUI_E2E_IGNORE_HTTPS_ERRORS=1 \
EGGUI_E2E_PORT=8443 \
EGGUI_MOCK_PROVIDER_PORT=4174 \
EGGUI_FIXTURE_PLUGIN_PORT=4176 \
EGGUI_WIDGET_PORT=4285 \
NODE_EXTRA_CA_CERTS=/Users/davidbowman/projects/eggui/target/h031-browser-smoke/nginx/cert.pem \
  npx --prefix web playwright test e2e/hosting-h031.spec.ts --reporter=list
```

Result: **4 passed**. The smoke exercises the public shell and login through the router front door, a protected API after login, and the router static/worker CSP headers. Services were stopped after the run.

The existing `web/e2e/auth.spec.ts` through the same router produced **3 passed, 1 failed**; the single failure is an observed response-envelope difference (`{"error":{"code":"no_account",...}}` through the router envelope versus direct-node `{code:"unauthenticated"}`) not changed or masked by H031. The dedicated H031 spec covers browser login and is the H023 discharge evidence.

## Migration impact

None. No control/content schema version, migration, route/DTO, cookie name/session format, password/PHC parameter, attachment key or bundle-format change. The fixes are corrections within the accepted ADR-0042/ADR-0045/ADR-0046 proxy, session and stateless-router contracts.

## Known risks and limits

- **Address single-charge requires matching deployment configuration.** A router and every content node must share the configured `EGGUI_ROUTER_TOKEN_FILE`. Without it the node keeps charging safely rather than trusting a caller-supplied skip marker; the total can then be two charges.
- **Login failure state is in-memory and per process.** It is bounded at 4,096 keys per process but is not shared across router processes, and a restart clears it. There is no cross-process login limiter in this plan (would be a schema/shared-store decision).
- **Public static serving still needs edge limits.** Router-served shell/assets open no account/control storage, so deployments must configure connection/request/flood limits at the proxy or firewall.
- **Existing auth.spec.ts envelope difference** is recorded above and is outside H031; it is not claimed as a regression introduced by H031 or as fixed. No claim is made that the whole existing web auth suite is green through the router.
- **Deployment guide remains guidance.** Systemd/launchd boots and a public Internet proxy deployment are not claimed by this closure; the passed browser smoke is a local HTTPS router front door.

**Closed.** H031's corrections and evidence pass, the four baseline negative probes fail on clean `1255777`, and the HTTPS browser login smoke passes. H023's conditional evidence items are discharged; no schema migration or secret exposure.
