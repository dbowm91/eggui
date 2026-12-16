# Hosting H031 — H023 corrective: production peer identity, fail-closed login limiting, and router CSP parity

Status: **closed** (2026-12-15; [closure record](../../closure/hosting/031-status.md)). Corrective to [H023](023-router-front-door-trusted-client-identity-and-single-charge-limits.md), drafted from the 2026-12-15 read-only review of `a4e5097..4875a9d` at HEAD `4875a9d`. The review found that in production the router resolves no transport peer, so trusted client identity, canonical forwarding, single-charge accounting and secure cookie/HSTS decisions are driven by an absent address; that the login limiter silently drops failures for new usernames when the map is at capacity; and that the router's static fallback serves the base app CSP instead of the node's plugin- and worker-aware CSP. H023's required baseline negative proofs and browser login smoke also remain unexecuted. H023 names implementation commit `0d4cf2c` and static-fallback plugin CSP fix `8c3656b`.

Repository baseline: `4875a9d` (branch `feat/reconcile-agent-web-memory-20261122`, with the pre-existing owner closure assets left untouched). No schema migration (control schema stays 9) and no new ADR.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md). Applicable ADRs:
[ADR-0042](../../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md) (accounts, sessions, cookies and remote exposure),
[ADR-0045](../../adrs/ADR-0045-account-placement-routing-and-node-lifecycle.md) (router and content-node roles) and
[ADR-0046](../../adrs/ADR-0046-control-plane-storage.md) (SQLite and Postgres control planes). No new ADR: no schema, placement rule, public route or password contract moves.

Primary class: edge identity resolution, login abuse resistance and static-response security headers.

## 1. Objective

H023 delivered the router front door, trusted-proxy handling, single-charge address accounting, bounded login and rate state, and a static fallback with security headers. The review of `4875a9d` found three correctness defects in that delivery and one evidence gap:

- In production the transport peer is supplied through `ConnectionInfoExt`, but the router reads only `ConnectInfo<SocketAddr>`. Router trust checks therefore see "no peer": forwarded values are ignored or overwritten, address charges are skipped at the router and also suppressed at the node by the verified router token, so a router-forwarded request is charged zero times.
- The login failure map is bounded to 4,096 keys, but when every slot is locked out a failure for an unseen username is discarded instead of being recorded or refused. An attacker can guess passwords for fresh usernames without a lockout until entries expire.
- The router's static fallback hardcodes `plugins::BASE_APP_CSP`, while the node applies the plugin-augmented CSP computed by `plugins::app_csp(widget_origin, preview_origin)` and the no-network CSP for `data-worker-*.js`. A configured plugin or worker served through the router does not get the same CSP as through the node.
- H023's closure still records the baseline negative proofs and browser login smoke as unverified, so the production wiring and full login path were never proved end to end.

This plan makes transport-peer resolution shared and fail-closed, makes login limiting fail closed at capacity, shares one CSP builder between router and node, and discharges H023's unexecuted evidence. It changes no schema, route, cookie name, password format, bundle format or placement rule.

## 2. Readiness and dependencies

- **HARD:** H012 and H021 are closed and the H005 proxy surface is implemented; H023 is conditionally closed and this plan is its corrective pass. H022 is soft (evidence consumer); H024 consumes the effective client identity. H030 (H022 evidence) and H032/H033 (H026/H027 correctives) are independent.
- **INTERFACE:** `crates/eggui-server/src/auth.rs` (`PeerAddr`, login limiter and request security), `router.rs` (proxy, trust, charge and static fallback), `hosting.rs` (forwarding parser, cookie/HSTS derivation), `admin.rs` (audit source), `plugins.rs` (app CSP), `main.rs` (startup roles, static fallback and `AxumService`), the existing `ConnectionInfoExt` inserted by `eggserve-server`, and `plans/closure/hosting/023-status.md`. Documentation interface: `docs/hosting-deployment.md` and `deploy/nginx/eggui.conf`.
- **OPERATIONAL:** SQLite and Postgres control suites for regression; the browser login smoke needs the existing Playwright/browser harness; baseline negative proofs need a clean pre-H023 worktree. No secret is placed in an argument, report, log or plan; reports and screenshots stay under ignored paths or plan closure directories.

## 3. Inspected current-state evidence

Every item below is read from `4875a9d`.

**F1 — The production transport peer is always absent in the router.** `PeerAddr` extracts only `ConnectInfo<SocketAddr>` (`crates/eggui-server/src/auth.rs:251-266`). Both roles run behind `AxumService` (`crates/eggui-server/src/main.rs:26337-26366`, started at `:1358` and `:2276`), which maps the body and calls `oneshot` after `request.map(Body::new)` (`main.rs:26358-26361`). `eggserve-server` inserts only `ConnectionInfoExt` (`eggserve-server-0.5.0/src/interop.rs:395`); the node's `request_peer` handles it (`main.rs:26141-26156`), but the router has no equivalent. Router `proxy_request` and `host_origin_guard` use `PeerAddr` (`router.rs:308-359`, `:679-695`), and `peer.0.is_some()` skips the router's address charge (`router.rs:348-359`); the node skips its own charge when the router token is verified (`auth.rs:406-420`). A router-forwarded request therefore incurs zero address charges. Canonical forwarding also overwrites X-Forwarded-For, the forwarded proto and the host with `0.0.0.0`/`http` (`router.rs:508-534`; the overwrite is at `:529-531`). All clients collapse to one rate/login/audit key and cookie/HSTS decisions follow `http` (`auth.rs:714-716`, `hosting.rs:296-303`). The existing tests hide the defect by inserting `ConnectInfo` manually (`router.rs:1029`, `:1259`, `auth.rs:1803`). The node's admin audit handlers also still read `PeerAddr` (`admin.rs:150`, `:207`, `:665`), so `source_addr` is `None` even for directly observed requests.

**F2 — The login limiter fails open when all keys are locked out.** The failure map is capped at 4,096 keys; `record_failure` returns without recording when it finds no slot (`auth.rs:520-544`, with `None => return` at `:543`). The test `a_full_set_of_active_lockouts_is_not_evicted_for_new_usernames` (`auth.rs:1417-1435`) asserts `failure_count("new-user") == 0`, treating the dropped failure as intended. The login flow checks `retry_after` before password verification and calls `record_failure` after a wrong password (`auth.rs:706-758`). When the map is full, an unseen username has no `retry_after`, its wrong passwords are never counted, and guessing is unlimited for that username while existing lockouts remain.

**F3 — Router static CSP drops plugin and worker parity.** The router's `static_response_with_security_headers` (`router.rs:325`) hardcodes `plugins::BASE_APP_CSP` (`main.rs:26109-26120`). The node's static fallback applies `state.csp` through `with_security_headers_for_scheme` and applies the worker no-network CSP for `data-worker-*.js` (`main.rs:26056-26087`). Router startup (`main.rs:1303-1370`) does not load plugins; `AppState::attach_plugins` computes the node CSP with `plugins::app_csp(widget_origin, preview_origin)` (`main.rs:1143-1149`, `plugins.rs:2283`). A plugin widget or worker served through the router therefore receives a different Content-Security-Policy than the same asset served directly by the node.

**F4 — H023's remaining evidence was not executed.** The H023 closure (`plans/closure/hosting/023-status.md`) records that the required baseline negative runs and browser login smoke remain unverified. Its requirements-to-evidence matrix marks item 6 as conditional for that reason.

## 4. Why H023's gates missed these defects

- The router/auth unit tests build an axum router and insert `ConnectInfo<SocketAddr>` directly, while production enters through `AxumService` and `eggserve-server`'s `ConnectionInfoExt`. No test exercised the real production transport path, so the router's missing peer lookup was invisible.
- The identity tests asserted canonicalization for a peer they supplied; no test asserted that a router-forwarded request produces a non-zero address charge at exactly one layer, or that real forwarded XFF/proto/host values survive canonical forwarding into cookie/HSTS decisions and node audit sources.
- The limiter test checked only that existing lockouts were not evicted and that a new username left `failure_count` at zero; it encoded the silent drop as desired bounded behavior and never asserted that a fresh username is refused while the map is full.
- The plugin CSP parity test (`tests::static_fallback_preserves_the_plugin_augmented_app_csp`) covers only the node fallback. Router static tests use the default CSP with no configured plugin/widget/preview origins and no worker asset, and router startup never loads plugin configuration, so the parity gap was not exercised.
- H023's baseline negative proofs and browser login smoke were left unrun, so there was no end-to-end proof that the new gates fail on the pre-H023 baseline or that real login works through the router.

## 5. Invariants and non-goals

- **Trusted identity stays rightmost-trusted.** Forwarded values are honored only from the configured trusted peer, using the rightmost trusted X-Forwarded-For hop and the effective protocol/host; untrusted headers are ignored. Canonical forwarding carries the real effective client address, protocol and host.
- **One charge at one layer.** A router-forwarded request charges the address bucket once in total; a direct node request charges once; a verified router token suppresses only the node's duplicate address charge; token failures refuse. No path may skip the address charge merely because a transport peer could not be resolved: missing peer makes forwarded values untrusted and charges a fixed bounded sentinel bucket, never zero.
- **Login state stays bounded and fails closed.** Key count and per-key timestamps stay bounded; existing active lockouts are not evicted; at capacity an unseen key is refused with a bounded rate-limit response instead of dropping failures; reset, unknown-user parity and lockout semantics for admitted keys are preserved; no username-existence or timing leak is introduced, including on the at-capacity refusal path.
- **Static-response security is one policy.** Router and node compute the same CSP for the same startup configuration, including plugin/widget/preview origins and the worker `data-worker-*.js` no-network override; HSTS and other security headers still follow the effective HTTPS scheme. Router static serving does not open account storage.
- **No schema, contract or secret change.** Control schema stays 9; no migration, new required environment variable, public route, cookie name, session format, password/PHC parameter, attachment key, admin DTO or bundle format changes; no secret is logged or passed in arguments.
- **Non-goals:** rebuilding plugin configuration loading or moving tenant plugin data onto the router, making the router a TLS terminator, changing H005's proxy-termination contract, extending the login map beyond its bound with a new store, rerunning the full H022 matrix, or changing H024's cache/TTL behavior.

## 6. Expected changes

### 6.1 Shared transport peer resolution and effective identity

- Add one shared transport-peer helper used by both node and router request handling. It reads `ConnectionInfoExt` first (with `ConnectInfo<SocketAddr>` retained as a fallback for axum-native tests/listeners), so both roles resolve the same real peer on the production `AxumService` path.
- Route every identity consumer through the effective-identity result derived from that peer: router `proxy_request` and `host_origin_guard`, address charging, login source and limiter key, audit source, cookie/HSTS scheme decisions in `hosting.rs` and `auth.rs`, and node admin audit handlers (`admin.rs`) that currently read `PeerAddr`.
- Remove the `peer.0.is_some()` skip in the router. The router charges the effective client address unconditionally; the node keeps the verified-router-token exception so the total remains one charge. When no transport peer can be resolved, forwarded headers are treated as untrusted and the address charge keys a single fixed bounded sentinel bucket, so the request is never uncharged or keyed on attacker-controlled header text.
- Ensure canonical forwarding writes the actual effective client address, scheme and host (`router.rs:508-534`) so the node's rate/login/audit key and secure-cookie/HSTS decisions match the router edge decision.
- Add a production-shaped integration test that drives the real `AxumService` + `eggserve-server` path with `ConnectionInfoExt` (not a manual `ConnectInfo`) and verifies forwarding, single charge, secure cookie/HSTS and admin audit source propagation.

### 6.2 Fail-closed login limiter at capacity

- Change the limiter admission path so that when the bounded map has no free slot and the incoming key does not exist, login fails closed with HTTP 429 and a bounded retry-after rather than proceeding to password verification and silently dropping the failure. Existing entries (including locked-out keys) stay unchanged; keys that already have an entry continue to follow the existing lockout/threshold behavior until their entries expire. For every key with no existing entry (whether the username exists or not), apply the capacity refusal before password hashing with the same status, bounded body/retry-after and no password-verification timing difference, so the at-capacity path cannot become a username-existence oracle.
- Keep the failure map bounded (4,096 keys, bounded timestamp history) and keep the existing reset-on-success and unknown-user/wrong-password parity for admitted attempts. Perform admission and failure accounting under the existing short map lock and never hold the lock across Argon2/password verification.
- Update `a_full_set_of_active_lockouts_is_not_evicted_for_new_usernames` to assert the fail-closed refusal for an unseen username (no map mutation, bounded retry response), and add a gate that a fresh username cannot be guessed past the bound while existing lockouts remain intact.

### 6.3 Shared CSP and security-header builder for router and node

- Extract the static-response CSP/security-header selection (currently split between `main.rs` node fallback, `static_response_with_security_headers` in `router.rs`, and `plugins::app_csp` in `plugins.rs`) into one shared helper. Both node and router call it with the same computed app CSP and the same worker-path override, plus the existing scheme-aware security headers.
- Plumb the router startup with the plugin/widget/preview configuration needed to compute the same `plugins::app_csp(widget_origin, preview_origin)` value the node computes, without opening account databases or exposing tenant data to the router. Worker assets matching `data-worker-*.js` receive the same no-network CSP from both roles. If the router cannot obtain that configuration without violating static-shell isolation, invoke the stop condition rather than hardcoding the base CSP.
- Add parity tests for default CSP, configured plugin/widget/preview origins, worker asset override, and HTTPS/HSTS across node and router responses; assert identical relevant security headers and that router static serving opens no account store.

### 6.4 Discharge H023's unexecuted evidence and reconcile records

- Run the baseline negative proofs required by H023 against the pre-H023 baseline named in the H023 plan/closure, showing the new production-peer, single-charge, limiter-capacity and CSP-parity gates fail there, and record exact commands and results.
- Run the browser login smoke through the router front door using the existing harness; record the result and any environment limitation honestly.
- Reconcile `plans/closure/hosting/023-status.md`: replace any claim that is no longer accurate, link the H031 closure, and keep an item unverified only when it could not be executed (state the reason). Update `docs/hosting-deployment.md` or the nginx example only where the corrected peer/CSP behavior changes guidance.

## 7. Work packages

1. **Shared peer resolution and production wiring.** Add the shared transport-peer helper, route `PeerAddr` consumers through it, fix router forwarding/cookie/HSTS/audit propagation, and update `admin.rs` audit sources. Gate: production-shaped `AxumService`/`eggserve` integration test plus auth/router/hosting/admin unit tests.
2. **Single-charge correction.** Remove the router's no-peer charge skip, keep verified-router-token node suppression, implement the bounded sentinel when a peer is missing, and test router-forwarded, direct-node and token-failure paths for exactly one charge or refusal. Gate: address-bucket counter tests.
3. **Login limiter capacity failure mode.** Implement fail-closed admission at capacity, update the full-set test, and add adversarial fresh-username and lockout-preservation tests. Gate: auth limiter tests and login flow tests.
4. **Shared router/node CSP builder.** Extract the shared header/CSP helper, supply router plugin/worker configuration, and add parity/worker/HTTPS/no-account-open tests. Gate: router and static-fallback CSP tests.
5. **Evidence discharge, reconciliation and closure.** Run baseline negative proofs and browser login smoke, update H023 deployment/closure records, run broad gates, and write `plans/closure/hosting/031-status.md` with the works-to-evidence matrix and exact commands/results (including any unverified item and reason).

## 8. Crash, cancel and concurrency semantics

- No durable state or background task is added. Peer resolution is per request and reads connection extensions only; it cannot race with a cross-request cache.
- Login admission and failure accounting run under the existing short limiter lock. Concurrent attempts at capacity all receive the fail-closed refusal; no lock is held across password hashing; existing lockouts and expiry timestamps are never evicted to make room. Rate-bucket cleanup remains H023's bounded hourly path.
- Address charging happens once per forwarded request before the proxy/node request proceeds; a client cancellation after charging does not refund or duplicate the charge. Token verification failure refuses before any node charge.
- The CSP and security-header policy is computed once at startup and is immutable at request time; router and node cannot observe different policies for the same configuration.

## 9. Migration and compatibility

No schema change (control schema stays 9), no migration, no route or DTO change, no new required environment variable and no change to cookie names, session format, password hashing, attachment keys or bundle format. The behavior changes are corrections: the production transport peer comes from `ConnectionInfoExt` (with `ConnectInfo` retained for direct axum tests), forwarded identity is honored only from a trusted resolved peer and not overwritten with `0.0.0.0`/`http`, a router-forwarded request is charged exactly once in total, node admin audit records its source address, at-capacity unseen usernames receive a bounded rate-limit refusal, and router static responses match the node's plugin/worker CSP. Existing deployments that rely on H023's proxy-trust and canonical-forwarding contract keep that contract; no ADR moves.

## 10. Tests and verification commands

- `cargo fmt --all -- --check`
- `cargo clippy --workspace --all-targets -- -D warnings`
- `cargo test -p eggui-server --bin eggui -- auth --test-threads=4`
- `cargo test -p eggui-server --bin eggui -- router --test-threads=4`
- `cargo test -p eggui-server --bin eggui -- hosting --test-threads=4`
- `cargo test -p eggui-server --bin eggui -- --test-threads=4` (full server suite)
- `cargo test -p eggui-control --lib` and `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` (control regression; no schema change)
- The existing repository browser login smoke command referenced by H023, rerun against the router front door.
- The H023 baseline negative-proof commands, rerun in a clean pre-H023 baseline worktree; record the failing assertions there without changing the current branch.

## 11. Acceptance

1. On the production `AxumService` + `eggserve-server` path, both node and router resolve `ConnectionInfoExt`; trusted forwarded values from the configured network are honored, untrusted values ignored, canonical forwarding carries the real client/proto/host, cookie/HSTS decisions follow effective HTTPS, and node admin audit records a real `source_addr`.
2. A router-forwarded request charges the address bucket exactly once in total; a direct node request charges once; token failure refuses; a missing transport peer never skips charging or trusts forwarded headers (fixed bounded sentinel). Counter tests prove no zero-charge or double-charge path.
3. When all 4,096 limiter keys are locked out, an unseen username is refused fail-closed with a bounded retry response, the map is unchanged, existing lockouts remain, and no fresh-username guessing path is unlimited; the refusal is indistinguishable in status, body shape and timing between existing and unknown unseen usernames (no enumeration oracle); the updated limiter test and adversarial tests pass.
4. Router and node static fallbacks emit identical CSP/security headers for the default policy, configured plugin/widget/preview origins and worker assets, including HTTPS/HSTS; router static serving opens no account store.
5. H023's baseline negative proofs fail on the pre-H023 baseline and pass here; the browser login smoke through the router front door is executed and recorded, or explicitly recorded unverified with its environment reason.
6. No schema, route, DTO, cookie/session, password or bundle-format change; H023 closure, deployment docs, registry and roadmap are reconciled; `plans/closure/hosting/031-status.md` records the works-to-evidence matrix and exact commands/results with no secret in any report or log.

## 12. Stop conditions

Stop and re-scope if: resolving the production peer would require modifying or repinning `eggserve-server` beyond consuming its existing `ConnectionInfoExt` or changing an ADR-level dependency contract; giving the router the plugin/worker CSP would require opening account storage, exposing plugin secrets or adding a public route; making the limiter fail closed would require a new shared store/schema or leaking username existence; or a required browser/benchmark environment is unavailable so the baseline negative proofs or login smoke cannot be run (record them unverified, do not claim H023's condition discharged). In those cases complete the safe subset and record the exact stop reason in the H031 closure.

## 13. Closure evidence and handoff

Closure evidence lives in `plans/closure/hosting/031-status.md`: works-to-evidence matrix mapping each acceptance item to code and tests, exact commands and results (focused auth/router/hosting tests, full server suite, control regression, baseline negative proofs, browser login smoke), the production-shaped transport-peer evidence, and explicit statements of anything unverified and why. Reconcile the H023 closure record's conditional items and link this corrective. Handoff: H024's effective-identity assumptions now hold in production; H030's evidence-scope corrections are independent; H032 and H033 are separate corrective lines; H028/H029 consume unaffected state. No secret appears in the closure record, logs, screenshots or commands.
