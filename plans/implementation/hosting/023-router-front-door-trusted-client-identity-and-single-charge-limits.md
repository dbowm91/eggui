# Hosting H023 — Router front door, trusted client identity, and single-charge rate limits

Status: **ready** (2026-12-14). Planning pass from the 2026-12-14 scalability audit of H011–H021. No control or content schema change is planned.

Repository baseline: `1255777` (branch `feat/reconcile-agent-web-memory-20261122`) plus the uncommitted H018–H021 working tree (2026-12-14). The owner's closure screenshot edits under `plans/closure/**` are not part of this line.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md). Applicable ADRs: [ADR-0042](../../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md) (upstream TLS termination, trusted proxy, sessions, default-deny), [ADR-0045](../../adrs/ADR-0045-account-placement-routing-and-node-lifecycle.md) (stateless router that never opens account content), and [ADR-0046](../../adrs/ADR-0046-control-plane-storage.md) (shared rate buckets and the 30-second revocation bound). No new ADR: this plan implements the existing upstream-proxy and stateless-router decisions. A CDN trust model, multi-router shared login failure state, or a change to where TLS terminates would require a new ADR.

Primary class: edge routing and public static delivery, proxy trust and client identity, and distributed rate accounting.

## 1. Objective

Make the documented public topology usable and safe at scale. Today the router serves only `/api/v1/healthz`, `/api/v1/readyz` and the authenticated proxy fallback, so an unauthenticated browser that reaches the router cannot load the login shell. Behind the example nginx proxy, forwarding headers are read from the leftmost value while nginx's `$proxy_add_x_forwarded_for` preserves a client-supplied prefix, and the router keys its address bucket on the raw TCP peer rather than the effective client. The node also charges an address token for proxied traffic, so one request can consume two address budgets or charge the router's own address, and the failed-login limiter keys on the raw router/nginx peer. Finally, `rate_buckets` rows are never removed. This plan fixes the front door, makes effective client identity non-spoofable, charges the address budget once, bounds the login-failure map, and adds staleness cleanup for rate buckets.

## 2. Readiness and dependencies

- **HARD:** H012 and H021 **closed** (2026-12-14; router, trust token, single account charge); H005's proxy-terminated public surface is implemented even though its closure is conditional on unrelated launchd/p95 items. H006–H011 are closed or conditionally closed with the recorded measurements carried by H022.
- **INTERFACE:** `router::router/proxy_request/forward_request` and `RouterState`; `hosting::{effective_request,is_trusted_proxy}`; `auth::{require_session,login,change_password,RouterTokenConfig,LoginLimiter}`; `rate_limit::{SharedLimits,RateLimiter}`; `deploy/nginx/eggui.conf`; `docs/hosting-deployment.md`; control store rate-bucket and session methods.
- **SOFT:** H022's release baseline for measuring the control-write reduction and the static/API split; H024 (auth cache) uses the effective identity and request ordering established here.
- **OPERATIONAL:** A loopback router/content-node fixture with a configured `EGGUI_ROUTER_TOKEN_FILE` for single-charge proof; a focused browser smoke for the login page served by the router; no external service required for the primary SQLite plenty-of-buckets gates.

## 3. Inspected current-state evidence

Every item below is read from the current tree.

**F1 — The router has no unauthenticated front door.** `router::router` registers only `/api/v1/healthz`, `/api/v1/readyz` and `.fallback(proxy_request)` (`crates/eggui-server/src/router.rs:219-235`). `proxy_request` calls `resolve_account` before any forwarding (`:306-315`); `resolve_account` returns `Ok(None)` when there is no session and the path is not `/api/v1/auth/login` (`:401-465`), which `proxy_request` turns into `401 no_account` (`:306-315`). `run_router` serves only `router::router` and never mounts static assets (`main.rs:1290-1356`). The node's session gate already treats non-`/api/` paths as public app shell (`auth.rs:492-497`), and the node serves embedded assets through `static_response` (`main.rs:25843-25903`), but the router never reaches either. Under the documented nginx → router topology, an unauthenticated browser cannot load the login screen or its assets.

**F2 — Forwarded identity takes the spoofable leftmost value and the router keys limits on the raw peer.** `hosting::effective_request` trusts forwarding headers only when the TCP peer is the configured proxy (`hosting.rs:273-318`), but `first_forwarded_value` splits on commas and takes `.next()` — the leftmost value (`:320-326`). The shipped nginx example sets `proxy_set_header X-Forwarded-For $proxy_add_x_forwarded_for` (`deploy/nginx/eggui.conf:35`), which preserves a client-supplied `X-Forwarded-For` prefix and appends the real client address on the right; taking the leftmost entry lets a client choose the effective address that keys rate limits and controls. `proxy_request` charges `check_address_request` with `peer.0` (the raw TCP peer) rather than the effective client (`router.rs:317-325`), and `forward_request` copies forwarding headers unchanged apart from Host/hop/router-token (`:480-493`). On the node, `admission` computes `effective_request` and charges the address bucket again (`main.rs:25529-25540`), so a router-forwarded request consumes a second address budget (keyed on the effective client if the node trusts the router, or on the router's address if it does not).

**F3 — Login failures key on the proxy peer and the map can grow without bound.** `LoginLimiter` is an in-process `Mutex<HashMap<String, Vec<Instant>>>` keyed by normalized username plus source (`auth.rs:407-480`). `login` derives `source` from `source_of(peer)` (`:622-632`), i.e. the raw TCP peer, so all logins arriving through nginx or the router share the proxy's source key. `record_failure` prunes timestamps per key but never bounds the number of keys, so arbitrary usernames from a proxy add map entries until expiry scanning happens; `failure_count` retains only keys with a live timestamp but the default map has no global cap.

**F4 — Rate buckets never expire.** Control schema 6 creates `rate_buckets(key, refilled_at_ms, tokens_milli, updated_at_ms)` with no expiry index or delete path (`crates/eggui-control/migrations/0006_control.sql:30-35`; Postgres equivalent in `migrations/postgres/0006_control.sql:122-127`). `charge_rate_bucket` performs one upsert plus one update in a transaction on both backends (`crates/eggui-control/src/lib.rs:976-1015`; `postgres/limits.rs:22-55`). A search of both crates finds no `DELETE FROM rate_buckets` in production code; every distinct account or address key that is ever charged stays forever.

**F5 — Documentation disagrees with the code and omits the trust requirements.** `docs/hosting-deployment.md:576` says the default burst is 60 while `rate_limit::REQUEST_BURST` is 600 (`crates/eggui-server/src/rate_limit.rs:30`). `docs/hosting-deployment.md:588` says the router enforces only the source-address bucket without stating how forwarded requests avoid a second address charge or what trust token/config is required. `docs/hosting-deployment.md:282-288` documents the router token file, but the nginx proxy header and effective-source rules are not aligned with right-to-left parsing.

## 4. Invariants and explicit non-goals

- **Public only where the UI needs it.** The router may serve the embedded app shell, static assets, health and readiness without a session. Every `/api/` request other than the explicitly public probes and login path remains authenticated by the node's default-deny gate; the router never opens a content database and never serves account content without resolving an authenticated account.
- **Effective identity comes only from a trusted peer.** An untrusted TCP peer's forwarding headers are ignored entirely. Behind a trusted proxy, the effective client is derived from the rightmost proxy-appended address, never a client-supplied leftmost prefix. The router canonicalizes forwarding headers on the way to the node; clients cannot make a node key a limit on an arbitrary address.
- **One address budget charge per API request.** In the supported router topology with the shared router token configured and validated, the router charges the address bucket once and the node skips its address charge for that verified forwarded request. Direct node traffic still charges at the node. The account budget stays charged exactly once at the node (H021). Static assets served by the router do not open a control-plane write per asset; edge connection limits are documented for flood protection.
- **Login failure state stays bounded and keys on the effective client.** Lockout keys on normalized username plus effective client address (falling back to the peer only when no trusted forwarding context exists); memory is bounded and expired entries are purged. Successful login resets only the matching key.
- **Rate-bucket cleanup is semantically invisible.** A bucket row may be deleted only after it would have fully refilled under every valid configured rate/burst, so deleting it is equivalent to keeping a full bucket. Cleanup never deletes a bucket that could still affect a charge.
- **Non-goals:** sharing login-failure counts across multiple router processes (needs control schema and an ADR/decision), trusting CDNs or an arbitrary proxy chain, changing login lockout limits/window or rate-limit defaults (only correcting the documented burst), adding TLS/ACME (ADR-0042), changing node capacity semantics (H025), changing authorization caching (H024), or adding account/registration/password-reset flows.

## 5. Expected changes

### 5.1 Router front door without opening account content

Factor the embedded static serving used by the node into a shared server function/module so both roles serve identical bytes, ETags, gzip behavior, immutable caching, and path traversal checks. In `router::router`, serve `/api/v1/healthz` and `/api/v1/readyz` as today and handle non-`/api/` paths through that shared static handler before account resolution, preserving method/HEAD/404/304 behavior and the host/origin guard. Keep the `/api/` fallback in `proxy_request` so unauthenticated APIs still fail with the existing refusal (`no_account`/`unauthenticated` as appropriate) and the login route remains forwarded by username. Do not mount a second copy of assets or serve a directory listing. Add a test that `GET /`, a hashed asset, and an extensionless deep route return the same body/headers as the node, while `GET /api/v1/...` without a session is still refused. Update `run_router` if any state is needed for static serving; no account database is opened.

### 5.2 Trusted right-to-left client identity and canonical forwarding

In `hosting::effective_request`, keep the trusted-peer gate unchanged. Parse `X-Forwarded-For` as a comma-separated list and take the **rightmost non-empty** entry as the effective client, parsing IP/`SocketAddr` forms; if the last entry is malformed, do not fall back to an earlier client-supplied value (use the raw peer and keep closed behavior). Apply the same rightmost/last valid rule to `X-Forwarded-Proto`/`X-Forwarded-Host` if multiple values are present, and keep the existing scheme/host validation. The router computes its effective request from its own peer and trusted-proxy config for the host/origin guard and for the address check; it does not call a node. In `forward_request`, replace any client-supplied `x-forwarded-for`, `x-forwarded-proto` and `x-forwarded-host` with the router's canonical effective values (single effective client, scheme, host), while continuing to strip Host, hop headers and any client-supplied router token; continue inserting the placement generation, node id, and configured router token. The node's `effective_request` then sees the router's canonical values when the router is its configured trusted proxy. Update `deploy/nginx/eggui.conf` to the single-upstream form `proxy_set_header X-Forwarded-For $remote_addr;` (and note the rightmost rule in the deployment guide), and correct the guide's proxy-trust chain so operators know the router and node trust configuration and token are required for the documented topology. Tests: a trusted peer with client-supplied `X-Forwarded-For: 203.0.113.9, 198.51.100.7` resolves `198.51.100.7`; an untrusted peer's header is ignored; the router forwards only `198.51.100.7`; a leftmost-spoofed request cannot change the rate key or bypass login lockout.

### 5.3 Single address charge and effective-source limits

- Move the router's address check to the API path after the static dispatch and before/around account resolution so unauthenticated API scans are limited on the effective client; use `effective_request` rather than raw `peer`. Keep health/readyz public probes exempt as today.
- In node `admission`, detect the router-forwarded form (placement generation header plus a valid configured router token) using the same constant-time verification and failure responses as H021. On a verified forwarded request, skip the node address charge because the router already charged it. On direct requests, charge the node address bucket using the effective client. If the router token is unconfigured, do not trust a caller-supplied skip marker: the node keeps charging as before, and the deployment guide states that single-charge accounting requires configuring the shared token on router and nodes (the router continues to send it when configured). Invalid token config fails closed as H021 requires; missing/wrong token on a placement request is refused before account/database work.
- Pass the effective client address (for example in the existing `RequestSecurity` extension or a dedicated request extension inserted by `admission`) to `login`, `logout`/session audit and password-change sources so `LoginLimiter` and audit source fields use the effective client rather than raw `PeerAddr`. Keep a `PeerAddr` fallback for unit tests/direct callers without the extension.
- Bound `LoginLimiter`: cap the number of tracked keys (for example 4,096, matching other bounded maps), purge expired/oldest entries when inserting at the cap, and cap timestamps per key at the failure limit + one for retry-age calculation. Add tests for an effective-source lockout behind a proxy, leftmost-spoof resistance, many usernames staying within the bound, successful reset, and the existing unknown-user timing/response parity.

### 5.4 Rate-bucket staleness cleanup without a schema change

Add a backend method to delete `rate_buckets` rows whose `updated_at_ms` (and `refilled_at_ms`) are older than a conservative horizon. The horizon must be at least the maximum possible full-refill time under valid settings: `MAX_CONFIGURED_BURST = 10,000` at the minimum refill rate of 1/minute is about 6.94 days, so a constant such as 8 days is safe. At or beyond that age a bucket would have been full at the next charge under any valid configuration; deleting it produces the same effective state. Run cleanup periodically from the router and server roles (for example hourly, using the existing async task pattern) or opportunistically in a bounded background task; do not add a synchronous transaction to every charge beyond H024's single-statement charge optimization. Implement SQLite and Postgres methods with bounded batch semantics where needed, and tests that insert old/fresh rows, exercise the cutoff, and prove active buckets keep their token level. No migration: if measurement later shows cleanup scans are too expensive, add an index in a separate schema plan rather than changing schema 9 here.

### 5.5 Documentation and deployment example

Update `docs/hosting-deployment.md` to state: the effective client is taken from the rightmost trusted-proxy value; the nginx single-upstream configuration; which roles trust which peers; the router token requirement for single-charge supplementary address accounting; the router serves public static assets while APIs and login remain gated; login limiter is per-process and keyed on effective source; rate-bucket cleanup horizon; and the true default burst of 600 (with the existing bounds). Update `deploy/nginx/eggui.conf` headers and consider noting edge worker/connection sizing separately from app limits. Do not claim the app terminates TLS.

## 6. Work packages

1. **Shared static front door.** Owner: `main.rs` static functions, `router.rs`, hosting/static tests. Factor assets so router and node share the implementation; route non-API paths in the router without session/account resolution; preserve host/origin guard. Tests: `GET /`, hashed asset, deep route, 304/gzip, traversal refusal, API still protected, node behavior unchanged. Gate: an unauthenticated request to the router returns the shell and asset bytes; no account/control read occurs for static requests.
2. **Trusted right-to-left identity and canonical forwarding.** Owner: `hosting.rs`, `router.rs`, `auth.rs`/admission plumbing, nginx/docs. Implement rightmost parsing, reject malformed fallback to leftmost, canonicalize forwarded headers through the router, and update example/docs. Tests: trusted leftmost spoof ignored, untrusted peer headers ignored, router→node identity preserved, host/origin checks still pass/fail correctly, source recorded for audit/login is effective. Gate: the spoofed-leftmost test fails on the pre-change tree and passes after.
3. **Single address charge and effective login limiter.** Owner: `router.rs`, `main.rs` admission, `auth.rs`, `rate_limit.rs`. Move/router-charge address on effective client; node validates token and skips only verified forwarded traffic; direct node still charges once; pass effective source to login limiter/audit; bound the limiter map. Tests: through-router low address budget consumes N tokens for N requests (not 2N) with token configured; direct node consumes one; token missing/wrong refused; lockout keys on effective client despite spoofed prefix; map bounded. Gate: single-charge and spoof-resistance gates fail on `1255777`.
4. **Rate-bucket cleanup.** Owner: `eggui-control` SQLite/Postgres methods and server/router background scheduling, docs. Implement safe cutoff, periodic invocation, tests on both backends. Gate: old rows deleted, fresh rows retained, full-refill equivalence documented, no schema migration.
5. **Deployment guide and nginx example correction.** Owner: docs. Fix burst 60→600, document trust chain/token/address behavior/static split/cleanup/login limiter, update headers. Gate: documentation and code defaults agree; a reader can configure nginx → router → node with single-charge semantics.
6. **Browser and broad verification.** Owner: implementer. Add a focused browser smoke through the router (unauthenticated `/` shows login, login succeeds, an authenticated API call works), plus server/broad gates. Gate: browser smoke passes; two-node/router tests and auth/rate tests pass.

## 7. Crash, cancel, error and concurrency semantics

- **Control outage on rate check:** existing `SharedLimits` fallback to process-local limits remains; a control error does not turn off limits. Router static serving needs no control read and still works while the control plane is unavailable (API/login fail as before). Token-file errors fail closed with the existing named codes.
- **Static requests / spawn:** concurrent static requests are read-only and do not touch account stores; they remain subject to host/origin checks. Rate-bucket cleanup is idempotent and safe when multiple processes run it; a row deleted while another process charges it is recreated as a full bucket (the intended post-idle state) and the charge proceeds atomically.
- **Proxy chains:** a missing/invalid trusted peer means forwarding headers are ignored, not trusted partially. A malformed rightmost value falls back to the raw peer rather than the leftmost value. Router forwarding failure leaves no partial account/DB work beyond the address charge already made.
- **Login limiter:** concurrent failed logins under one effective source are serialized by the in-process mutex; the cap purge cannot unlock a currently locked key before its window. A process restart clears failures (existing documented behavior); no shared limiter is claimed.
- **Address charge accounting:** with a valid router token, the node never charges the address bucket a second time; if the token is unconfigured, node charging stays fail-safe rather than skipping on a spoofable header.

## 8. Migration and compatibility

No schema or migration change; existing `rate_buckets` rows continue to work and old rows are deleted only after the safe horizon. Single-node/server behavior for static assets stays the same; the router gains the public shell. The nginx example changes to `$remote_addr` and the docs describe rightmost parsing; existing deployments using `$proxy_add_x_forwarded_for` still work securely after the parser change (rightmost is the appended address), though updating the example is recommended to avoid header growth. Router tokens remain optional for existing deployments; configuring them is required for the single-charge guarantee and is documented. Login failure map semantics remain per-process and per username/source, with effective source replacing the proxy peer. No client API changes.

## 9. Focused and broad tests and verification commands

Focused gates are the router, auth, rate-limit, hosting, nginx-config/static and two-node tests. From `/Users/davidbowman/projects/eggui`:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4 router
cargo test -p eggui-server --bin eggui -- --test-threads=4 auth
cargo test -p eggui-server --bin eggui -- --test-threads=4 rate_limit
cargo test -p eggui-server --bin eggui -- --test-threads=4 hosting
cargo test -p eggui-server --bin eggui -- --test-threads=4 two_node
cargo test -p eggui-server --bin eggui -- --test-threads=4
cargo test -p eggui-control --lib
```

Postgres rate-backend cleanup and contract checks: `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1`. MinIO is not required unless a forwarded attachment request is added to the smoke. Browser smoke: run the existing web login flow against the router route (document the exact Playwright invocation in closure); no visual redesign is planned. Record negative proofs on `1255777` for the front-door 401, leftmost-spoof keying, duplicate address charge, and unbounded limiter/rate-bucket rows.

## 10. Documentation

- `docs/hosting-deployment.md`: trusted proxy chain, rightmost effective client, nginx header configuration, router static front door, token requirement for address single-charge, login limiter scope, rate-bucket cleanup, corrected burst 600.
- `deploy/nginx/eggui.conf`: canonical forwarding headers and any operator sizing note.
- `plans/subsystems/hosting-roadmap.md` and `plans/registry.md`: H023 status/links; closure record `plans/closure/hosting/023-status.md`.

## 11. Acceptance

1. An unauthenticated browser/request through the router can load the app shell and static assets (including the login screen) with correct caching/compression; all `/api/` routes still require session/login as before; the router opens no account database. The front-door gate fails on `1255777`.
2. Effective client identity behind a trusted proxy uses the rightmost address; a client-supplied leftmost `X-Forwarded-For` value cannot change the effective client, rate key, or login lockout key; untrusted peers' headers are ignored; the router forwards canonical forwarding headers.
3. With the shared router token configured, a proxied API request consumes exactly one address token (N requests consume N, not 2N) and direct node traffic still consumes one; a missing/wrong token is refused; the address key is the effective client, not the router's peer address. Without a token, no spoofable skip is introduced and docs state the requirement.
4. `LoginLimiter` keys on effective client plus normalized username, stays bounded under many usernames, and preserves existing lockout/reset/unknown-user behavior.
5. `rate_buckets` rows older than the safe full-refill horizon are removed by a periodic bounded cleanup on both backends while fresh/active buckets retain their token level; no schema changes.
6. Documentation burst/defaults/trust rules match the code; focused, two-node, broad server/control gates and the browser smoke pass; closure records negative proofs and exact commands.

## 12. Stop conditions

Stop and re-scope if: serving static assets on the router would require opening account data or weakening host/origin/session checks; right-to-left derivation cannot be made consistent between router and nodes without a new trust model/ADR; a CDN or multi-router deployment becomes part of the requirement; single-charge accounting cannot be distinguished from direct traffic without a spoofable header; rate-bucket cleanup would need a schema migration/index in this pass (split a schema plan) or would delete a bucket that could still affect a charge; the login limiter would need shared storage across routers; or a browser gate reveals a security regression.

## 13. Closure evidence and handoff

Closure evidence: `plans/closure/hosting/023-status.md` with a requirements-to-evidence matrix, exact commands/results, negative proofs on `1255777`, migration impact (none), known risks/limits (per-process login limiter, token-required single-charge, static edge limits), and a `closed | conditionally closed | blocked | corrective pass required` recommendation.

Handoff: H024 builds on the effective request/security extension and request ordering established here; H025 fills the node capacity fields the router still reads for readiness/admin; H026 paginates and bounds the admin/readiness surfaces that now use the same trusted identity. H023 does not change account placement, capacity refusal semantics, or content storage.
