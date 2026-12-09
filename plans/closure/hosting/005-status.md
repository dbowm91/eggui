# Hosting H005 — Hosted daemon and remote access: closure record

Status: **conditionally closed** (2026-12-08). The server is safe to run as a supervised daemon behind a
TLS-terminating reverse proxy, and the safety rules are enforced in code and covered by unit tests.
Two acceptance items are only partly met, and both are stated as such below:

- **§10 item 8** (public-URL browser gate) **ran and passed** over real HTTPS, but through an
  ephemeral Cloudflare quick tunnel in front of a local nginx — proxy-path evidence, not a host
  EggUI operates.
- **§10 item 9** (service units) is **half met**: the committed systemd unit boots on a Linux
  guest and is still active after a real reboot; the committed launchd unit was **not** booted,
  because this host cannot create the `/Users/eggui` account the plist requires.

A real defect was found and fixed while running the gates: the server never saw the transport
peer address, so forwarded headers were never trusted, the scheme was always `http`, and every
client shared one rate-limit bucket. A second real defect — the documented Linux install left the
service home unwritable, so the committed unit crash-looped — was found by the systemd gate and
fixed in the deployment documentation.

Plan: [005-hosted-daemon-and-remote-access](../../implementation/hosting/005-hosted-daemon-and-remote-access.md).
Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decision: [ADR-0042](../../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md)
(accepted by owner decision 2026-12-07). No new ADR.

Baseline: the H004+H005 merge, commit `bd29f70`. The implementation landed
in two worker trees that were merged against the common base `5ea6aa7`; the
shared `hosting.rs` and `rate_limit.rs` modules exist in both trees and
H005's versions are the strict supersets, so they are the ones kept.

Implementation commits on this branch:

| Commit | Subject |
|---|---|
| `bd29f70` | feat(hosting): global providers with grants, quotas, and the hosted daemon (H004, H005) |
| `87f1229` | fix(hosting): read the peer address from the transport connection |
| `6f93b14` | fix(docs): create the service home with the service user's ownership |

## What changed

| Area | Change |
|---|---|
| Startup contract | `hosting::validate_startup` refuses a non-loopback bind without an HTTPS public URL (`public_bind_requires_public_url`), without a trusted proxy (`public_bind_requires_trust_proxy`), or while the bootstrap password is unchanged (`public_bind_bootstrap_password_unchanged`). A non-HTTPS public URL is `public_url_must_use_https` and a malformed one is `invalid_public_url`. Each refusal carries the exact remedy (`crates/eggui-server/src/hosting.rs:53-58`). `parse_bind` no longer rejects a public socket, because the safety gate is the combined configuration, not the address alone. |
| Configuration | `--public-url` and `--trust-proxy` on the command line, `EGGUI_PUBLIC_URL` and `EGGUI_TRUST_PROXY` in the environment, and `public_url` / `trust_proxy` in the config file. The trusted proxy defaults to loopback (`hosting.rs:273`). |
| Peer address | The server runs on `eggserve`, not on axum's own listener, so axum never inserted `ConnectInfo` and the peer was always `0.0.0.0:0`. `request_peer` reads the transport connection address through `eggserve_server::interop::ConnectionInfoExt`, falls back to axum's `ConnectInfo`, and finally to the unspecified address (`crates/eggui-server/src/main.rs:23406-23428`). Before this fix, forwarded headers from the trusted proxy were ignored, the request scheme was always `http` (no `Secure` cookie, no HSTS), and every client shared one rate-limit bucket. |
| Origin and Host | `HostOriginAllowlist` derives the allowed host set from the public URL plus the bind authority and the allowed origin set from the public origin plus the loopback origin. `X-Forwarded-Proto`, `X-Forwarded-Host` and `X-Forwarded-For` are read only when the peer is the configured proxy. A mismatched Host or Origin is refused before any handler. |
| Cookies and headers | `hosting::session_cookie_secure` sets `Secure` on HTTPS (`hosting.rs:342`); the session response carries it. `hosting::hsts_header_value` sends HSTS on every HTTPS response (`hosting.rs:346`). The CSP keeps `frame-ancestors 'none'` and no inline script is introduced. |
| Rate limits | `rate_limit.rs` charges an account budget (600 requests per minute, burst 600 — `rate_limit.rs:17,27`), a global per-source-address budget with the same shape, and a per-account SSE stream cap (8 — `rate_limit.rs:29`). `scheduled_tasks.rs` acquires an SSE permit before the stream starts and answers `rate_limited` with `Retry-After` when it cannot. The five budgets are editable in the Server tab, validated on write, restored from the control database at startup and refused with a remedy when malformed. |
| Process supervision | Startup is ordered: configuration validation, the private directories, the exclusive file lock on `server.lock`, the control database, the account enumeration, then the listener. `local_ops::server_lock` acquires the lock before the store opens; a second process on the same data directory exits with `data_dir_in_use`. `SIGTERM` runs `graceful_shutdown_sequence`: stop accepting, settle, then cancel. The lock is released by the operating system when the process dies, so a stale lock is harmless. |
| Health and readiness | `GET /api/v1/healthz` stays public and minimal. `GET /api/v1/readyz` is public and returns the control schema version, the account count and the migration state — no account data. It answers `readiness_unavailable` when the control plane cannot be read. |
| Doctor | `doctor_hosting` (`crates/eggui-server/src/local_ops.rs:1329`) reports the hosted bind configuration, the public URL, the trusted-proxy state, the bootstrap-password state, the startup refusal with its remedy, the data-directory lock, and the disk headroom. A control database whose password state cannot be read is a failure with a remedy, not a warning. |
| Deployment artifacts | `deploy/systemd/eggui.service` (dedicated user, `Restart=always`, `EnvironmentFile`, journal logging, `ProtectSystem=strict`), `deploy/launchd/io.eggui.server.plist` (`RunAtLoad`, `KeepAlive`), `deploy/nginx/eggui.conf` and `deploy/caddy/eggui.caddy`. `docs/hosting-deployment.md` and `docs/local-operations.md` carry the runbook: firewall, file permissions, backup before upgrade, restore on a stopped server, and the default-password gate. |
| Remote surface | The installable web-app manifest and icons land with H001's PWA work; the Sessions panel that lists devices and revokes one or all is H003's admin console. |
| Contract | The route table, the schema and the generated TypeScript client were regenerated. The inventory is 296 method+path pairs over 235 paths after both hosting milestones. |

## Requirements-to-evidence matrix

### Plan §10 acceptance

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | A non-loopback bind without an HTTPS public URL and `--trust-proxy` exits non-zero with a named error; plain HTTP on a public interface never listens; a `--tls-cert` flag is rejected as unknown | **met** — `hosting::tests::startup_matrix_allows_loopback_without_public_configuration` (`hosting.rs:448`) and `hosting::tests::startup_refusals_name_their_remedies` (`hosting.rs:467`) cover the matrix and the refusal codes; `hosting::tests::tls_certificate_flag_is_rejected_as_an_unknown_cli_option` (`hosting.rs:513`) covers the rejected flag. `main.rs` maps a refusal through `startup_refusal_message` to `{code}: {message}; remedy: {remedy}` and exits non-zero before the listener starts. |
| 2 | A non-loopback bind is refused while the bootstrap password is unchanged | **met** — `validate_startup` takes the bootstrap `must_change_password` flag and returns `public_bind_bootstrap_password_unchanged`. `main.rs` calls it twice: the first pass, before any directory work, checks the URL and the proxy requirement with the flag still unknown; the second pass, after the control plane has been opened and `auth::bootstrap` has reported the flag, enforces the password refusal. `auth::ensure_bind_allowed` is a second, independent guard on the same bind. |
| 3 | A request with a foreign Host or Origin is refused before any handler; SSE is covered | **met** — `hosting::tests::allowlists_accept_the_public_and_loopback_authorities_only` (`hosting.rs:526`) covers the allowlist and `hosting::tests::forwarding_headers_are_honoured_only_from_the_trusted_peer` (`hosting.rs:552`) covers the proxy trust. The admission check runs in the request middleware, ahead of the router, so it also covers the SSE routes. |
| 4 | Cookies are `Secure` on HTTPS; HSTS is present; CSP keeps `frame-ancestors 'none'` | **met, and observed live** — `main.rs` sets `secure_cookies` from `hosting::session_cookie_secure(&effective.scheme)`, adds `hosting::hsts_header_value(scheme)` to every HTTPS response, and the existing CSP tests assert `frame-ancestors 'none'`. Live headers through the public origin: `strict-transport-security: max-age=31536000; includeSubDomains`, `x-content-type-options: nosniff`, `content-security-policy: … frame-ancestors 'none'`, and `set-cookie: eggui_session=…; Secure` (see Public-URL browser gate). |
| 5 | Account, address and SSE limits return `rate_limited` with `Retry-After` | **met** — `rate_limit::tests::account_budget_allows_burst_then_returns_retry_after_and_recovers` (`rate_limit.rs:510`), `address_budget_is_global_per_source_and_separate_per_address` (`:523`), `concurrent_requests_share_one_budget_without_oversubscription` (`:567`), `sse_cap_refuses_ninth_stream_and_drop_releases_a_slot` (`:541`) and `retry_after_rounds_up_subsecond_waits` (`:601`); `main.rs::tests::rate_limit_response_has_error_code_and_retry_after_header` (`main.rs:30878`) covers the HTTP answer. **The peer-address fix (87f1229) is what makes the address budget per client**: before it, every request arrived with the peer `0.0.0.0:0` and all clients shared one bucket. |
| 6 | A second process on the same data directory exits `data_dir_in_use`; `SIGTERM` shuts down gracefully and releases the lock | **met** — `main.rs` takes `local_ops::server_lock(&data_dir)` and `try_lock_exclusive()` before the store opens and maps the failure to `data_dir_in_use: Another EggUI server is using this data directory.`; `hosting::tests::graceful_shutdown_orders_stop_settle_then_cancel` (`hosting.rs:609`) pins the shutdown order. **Exercised live**: a second server on the running deployment's data directory exited 1 with `Error: "data_dir_in_use: Another EggUI server is using this data directory."` |
| 7 | `doctor` reports each exposure check with a remedy; readiness names the migration state without account data | **met** — `doctor_hosting` reports the bind, public URL, proxy trust, password state, startup refusal, lock and disk headroom, and pushes a failure string with the remedy when the password state cannot be read; `hosting::tests::readiness_contains_only_version_aggregate_count_and_migration_state` (`hosting.rs:588`) pins the readiness payload to the schema version, the aggregate count and the migration state. `eggui doctor` run against the live deployment reported every check with its remedy (it exits 1 while the running server holds the data-directory lock, which is the expected refusal). |
| 8 | The public-URL Chromium gate logs in, streams an answer, reconnects and revokes a device session | **met as proxy-path evidence, not as a hosted-deployment claim** — the gate ran and passed 4/4 over real HTTPS; see Public-URL browser gate below. The origin was a Cloudflare quick tunnel in front of a local nginx. That proves the origin, Host/Origin allowlist, forwarded-header trust, cookie hardening, streaming, cursor resume and session revocation work across a TLS-terminating proxy. It does not prove anything about a host EggUI operates, a real certificate, or a real WAF. |
| 9 | The systemd unit starts on boot on a Linux host, and the launchd unit starts on a macOS host; both are recorded with the exact commands | **half met** — the systemd half is met and recorded with the exact commands (see Service-unit evidence). The launchd half was **not performed**: this host cannot create the `/Users/eggui` account the committed plist needs and `sudo` requires a password. No adapted plist was substituted. |

### Startup matrix (from `hosting.rs:448-511`)

| Bind | Public URL | Trusted proxy | Bootstrap password | Result |
|---|---|---|---|---|
| `127.0.0.1:4173` | — | — | unchanged | allowed (loopback is not public) |
| `0.0.0.0:4173` | `https://eggui.example.test` | `127.0.0.1:443` | changed | allowed |
| `0.0.0.0:4173` | — | `127.0.0.1:443` | changed | refused `public_bind_requires_public_url` |
| `0.0.0.0:4173` | `http://…` | `127.0.0.1:443` | changed | refused `public_url_must_use_https` |
| `0.0.0.0:4173` | `https://…` | — | changed | refused `public_bind_requires_trust_proxy` |
| `0.0.0.0:4173` | `https://…` | `127.0.0.1:443` | unchanged | refused `public_bind_bootstrap_password_unchanged` |
| `127.0.0.1:4173` | `https://eggui.example.test/app` | — | changed | refused `invalid_public_url` (origin only) |

### Proxy header test

`hosting::tests::forwarding_headers_are_honoured_only_from_the_trusted_peer` (`hosting.rs:552`) pins
that the forwarded proto/host/address headers are applied only for the configured trusted peer and
ignored for every other peer. `hosting::is_trusted_proxy` (`hosting.rs:273`) compares the peer
address, which is the address `request_peer` now reads from the transport connection
(`main.rs:23406`). The trusted peer is loopback only; there is no allowlist for a non-loopback
proxy address, so a proxy on another host is not supported. The owner confirmed on 2026-12-08 that
loopback-only is the accepted behaviour.

## Public-URL browser gate

Command, run against the running deployment:

~~~sh
EGGUI_E2E_BASE_URL="$URL" npx playwright test hosting-h005.spec.ts --reporter=list
~~~

with `URL=https://segment-andrew-recordings-gotta.trycloudflare.com`, the deployment being a
local nginx on `127.0.0.1:8081` proxying to the EggUI server on `127.0.0.1:8080` started with
`--public-url "$URL" --trust-proxy`, reached through a Cloudflare quick tunnel.

Result — **4 passed (9.6s)**, exit 0:

| Test | Result |
|---|---|
| `hosting-h005.spec.ts:27` the deployment answers the public origin with a hardened session cookie | passed (845ms) |
| `hosting-h005.spec.ts:50` the browser loads the app on the public origin with a live session | passed (2.6s) |
| `hosting-h005.spec.ts:56` a run streams an answer and the event cursor resumes where it stopped | passed (1.8s) |
| `hosting-h005.spec.ts:100` an administrator revokes a device session and the revoked session is refused | passed (2.1s) |

Live headers observed through the tunnel:

~~~text
HTTP/2 200
strict-transport-security: max-age=31536000; includeSubDomains
content-security-policy: default-src 'self'; … frame-ancestors 'none'
x-content-type-options: nosniff
set-cookie: eggui_session=…; Path=/; HttpOnly; SameSite=Lax; Max-Age=2592000; Secure
~~~

Evidence log: `target/h005-live-evidence.log` and `target/e2e-h005.log`. The spec is committed at
`web/e2e/hosting-h005.spec.ts` (commit `0f50703`).

**What this does not prove.** A quick tunnel is an ephemeral proxy path, not a host EggUI
operates: the certificate is issued by the tunnel operator, the origin is a local process, and no
firewall, WAF, log aggregation, backup schedule or uptime record was involved.

## Service-unit evidence

The committed unit `deploy/systemd/eggui.service` was installed on an Ubuntu 24.04.5 LTS arm64
guest (booted under qemu with HVF and edk2 UEFI) and verified after a **real reboot**:

~~~sh
# in the guest
sudo bash /home/ubuntu/provision.sh    # installs the committed unit and the documented paths
sudo systemctl reboot
bash /home/ubuntu/verify.sh            # the state after that reboot
~~~

Result after the reboot (full log in `target/h005-systemd-evidence.log`):

~~~text
systemctl is-enabled eggui.service   -> enabled
systemctl is-active  eggui.service   -> active
systemctl show -p NRestarts          -> NRestarts=0
systemctl show -p ExecMainStatus     -> ExecMainStatus=0
systemctl show -p ActiveState        -> ActiveState=active
systemctl show -p SubState           -> SubState=running
systemctl show -p User -p Group      -> User=eggui  Group=eggui
sha256sum /etc/systemd/system/eggui.service
  -> 698f3da9cdeccbb72d983bb093cce1da6de852ab6757080e0fa3be81b69e04cc
sha256sum <the committed file from the repository>   -> the same checksum
curl http://127.0.0.1:4173/api/v1/healthz            -> healthz=200
journalctl -b -u eggui.service -> "Started eggui.service - EggUI server (loopback)."
journalctl --list-boots        -> boot -1 and boot 0, i.e. the unit survived a real reboot
~~~

The installed unit is byte-identical to the committed `deploy/systemd/eggui.service`.

**The gate also found a real deployment defect.** Before the fix the unit crash-looped:

~~~text
Dec 08 21:45:18 eggui-h005 eggui[672]: Error: "Local operation lock file could not be opened."
Dec 08 21:45:18 eggui-h005 systemd[1]: eggui.service: Main process exited, code=exited, status=1/FAILURE
~~~

The data-directory lock file is written *next to* the data directory
(`/var/lib/eggui/.data.server.lock`, `local_ops.rs:1953-1959`), so the service home must be
writable by the service user. The documented install created only the data and config directories,
and GNU `install -d` applies its ownership and mode to the last path component only, so
`/var/lib/eggui` was left `root:root` and the unit could not write its own lock.
`docs/hosting-deployment.md` now lists the service home explicitly and says why it must be owned
by the service user (commit `6f93b14`). The unit itself was not changed.

**The launchd half was not performed.** The committed `deploy/launchd/io.eggui.server.plist`
loads `/opt/homebrew/bin/eggui` for the macOS user whose home is `/Users/eggui`. On this host:

~~~sh
$ mkdir /Users/eggui   -> mkdir: /Users/eggui: Permission denied   (/Users is root:admin 0755)
$ sudo -n true          -> sudo: a password is required
~~~

No adapted plist was substituted and no uncommitted variant was booted; the committed file was not
started here.

## Gates

Every row below was run in this session: the Rust and web gates on the tree at `6f93b14`,
and the aggregate browser suite on the tree that carries
[Chat M021](../../implementation/chat/021-route-bound-first-message.md). The commits between them
add the M030 browser gate and its screenshots, the closure records and Chat M021, and change no
Rust that the store and server suites measure.

| Gate | Result |
|---|---|
| `cargo fmt --all -- --check` | **pass** |
| `cargo clippy --workspace --all-targets -- -D warnings` | **pass** (exit 0) |
| `cargo test -p eggui-server --bin eggui -- --test-threads=2` | **1288 passed, 0 failed, 10 ignored** (511.50s, exit 0) on an otherwise quiet machine. An earlier run under heavy load failed only `memory_eval::long_horizon::long_horizon_standard`, a 120-second bound on a load-sensitive timing guard; it passes when the machine is not competing with another build. |
| `cargo test -p eggui-store -- --test-threads=4` | **397 passed, 1 failed** — `tests::retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories`. Re-run on a quiet machine: the same 397 passed, 1 failed, the same guard (205.76s, exit 101, `target/store-rerun-quiet.log`). The same test failed at the pre-hosting baseline `aa21f0f` (376 passed, 1 failed — the same test; `target/prehost-store.log`) and at `bb163f4` (391 passed, 2 failed), so it predates this milestone. The store suite is **not green**. |
| `npm --prefix web run check` | **0 errors, 0 warnings** |
| `npm --prefix web run test` | **1199 passed** across 129 files |
| `npm --prefix web run build` | **pass** |
| `npx playwright test --reporter=list` (aggregate) | **green** — 248 tests: 247 passed, 1 skipped, 0 failed (16.4m), exit 0 (`target/e2e-m021-final.log`), on the tree that carries [Chat M021](../../implementation/chat/021-route-bound-first-message.md). The fourteen failures the routing defect caused are cured by that plan; the skip is `web/e2e/live-eggsearch.spec.ts:29`, which needs a live Eggsearch. The exact command, with its ports and its fresh data and config directories, is in the Aggregate browser suite section below. |
| `npx playwright test hosting-h005.spec.ts` over the public origin | **4 passed** (9.6s) |

## Aggregate browser suite

The whole browser suite was run in this session against the tree that carries
[Chat M021](../../implementation/chat/021-route-bound-first-message.md), with fresh data and
config directories:

~~~sh
cd web
EGGUI_E2E_PORT=4680 EGGUI_MOCK_PROVIDER_PORT=4681 EGGUI_WIDGET_PORT=4682 \
EGGUI_FIXTURE_PLUGIN_PORT=4683 \
EGGUI_E2E_DATA_DIR=target/e2e-data-m021final EGGUI_E2E_CONFIG_DIR=target/e2e-config-m021final \
  npx playwright test --reporter=list > ../target/e2e-m021-final.log 2>&1
echo "AGGREGATE_EXIT=$?" >> ../target/e2e-m021-final.log
~~~

Result: **247 passed, 1 skipped, 0 failed (16.4m), exit 0** (`target/e2e-m021-final.log`) — 248
tests in all, on the tree that carries
[Chat M021](../../implementation/chat/021-route-bound-first-message.md). The skip is
`web/e2e/live-eggsearch.spec.ts:29`, which needs a live Eggsearch the gate does not run.

The aggregate at this milestone's own tree was **not green**: **229 passed, 15 failed, 1 skipped
(25.9m), exit 1** (`target/e2e-final.log`). Fourteen of those failures — 10 in
`web/e2e/bots.spec.ts`, 1 in `web/e2e/m018-context-bound.spec.ts:213` and 3 in
`web/e2e/pets.spec.ts` — were **a defect in the web app that predates this milestone**: when the
owner sends a message before the app has applied the `#/chat/<id>` route, the composer creates a
**new** conversation instead of the one the route names. The bot never receives the message, never
adopts its model binding, and every wake it schedules is skipped with `no_model`. The fifteenth
was a load-sensitive timeout in `web/e2e/foundation.spec.ts:382`. A focused re-run of the failing
files on a quiet machine, with fresh data directories and its own ports (`target/e2e-focus.log`),
separated the two: that timeout passed on its own (19.7s), and the other fourteen reproduce on a
quiet machine, so they were not load artifacts.

Chat M021 corrects the defect in the product rather than in the harness, and the aggregate is
green with it. None of H005's own gates — the startup matrix, the proxy-trust rule, the rate-limit
budgets, the data-directory lock, health and readiness, `doctor`, the public-URL browser gate or the
service units — is touched by that defect.

The same case reproduces at `bb163f4` and at the pre-hosting baseline `aa21f0f`: the bot's
conversation keeps only the onboarding message, the owner's message lands in a new conversation,
`bots.model_connection_id` and `bots.model_id` stay NULL, and the wake row reads
`skipped`/`no_model` (`target/e2e-baseline-db-evidence.txt`, `target/e2e-baseline-bots-one.log`).
At `aa21f0f` the Chat M021 browser gate itself fails: the routed conversation ends with no run and
the bot never adopts a model binding (`target/e2e-prehost-browser.log`). The code on the path that carries the owner's first message is unchanged between `aa21f0f` and this
branch's hosting line: `sendMessage()` and `selectConversation()` in
`web/src/lib/app-state.svelte.ts`, `createConversation()` in `web/src/lib/api.ts` and the whole of
`web/src/lib/router.svelte.ts` are byte-identical between the two refs, `onRouteChange` changed only
to add H003's routed screens, and the route effect in `web/src/App.svelte` gained only H001's
`!app.session` guard — the `app.booting` gate that held the route back is unchanged. The store's
`bot_for_conversation` and `set_bot_model_binding` are byte-identical,
`crates/eggui-server/src/bots/wakes.rs` is byte-identical, and the run handler's binding adoption in
`crates/eggui-server/src/main.rs` differs by one added workspace-notification line and nothing else.
None of H005's own gates — the startup matrix, the proxy-trust rule, the rate-limit budgets, the
data-directory lock, health and readiness, `doctor`, the public-URL browser gate or the service units
— is touched by that defect.

## Known limits

- The upstream proxy owns TLS. The app ships no TLS listener, no certificate issuance and no ACME.
- The trusted proxy address is the loopback peer. A proxy on another host is not supported; the
  deployment therefore assumes the proxy and the app run on the same machine. **This is the
  owner's decision, not an open gap**: on 2026-12-08 the owner was asked whether to widen the
  trust to an explicit non-loopback IP/CIDR allowlist and chose to keep loopback-only, matching
  the plan's boolean `--trust-proxy` and the hardcoded `127.0.0.1:0` trusted peer.
- The public-URL gate ran through an ephemeral quick tunnel, not a host EggUI operates.
- The launchd unit was never booted.
- The aggregate browser suite is green on this branch: **247 passed, 1 skipped, 0 failed** (`target/e2e-m021-final.log`). It was not green when this milestone closed: 14 of its 15 failures were a pre-existing web-app defect that sent an owner message to a new conversation when the app had not yet applied the `#/chat/<id>` route, so the bot never received it and its wakes were skipped with `no_model`. The case was reproduced at the pre-hosting baseline `aa21f0f`, and the code on that path had no diff between `aa21f0f` and this branch's hosting line, so the defect predated this milestone. [Chat M021](../../implementation/chat/021-route-bound-first-message.md) corrected it in the product, not in the harness.
- The rate-limit state is in memory and resets on restart, which is acceptable for the
  single-process deployment this plan assumes and is stated in the operations guide.
- The refusal codes are stable strings, and the remedy text is part of the startup message, so an
  operator sees the exact fix.
- `--public-url` is a startup flag, not a runtime setting; changing it needs a restart. The
  `public_url` server setting that H003 added is separate and is reported by `doctor`.
- Windows service units, a messaging bridge, built-in TLS and built-in ACME are **not delivered**.

## Recommendation

**Conditionally closed.** Every safety rule in the plan is enforced in code and covered by tests;
the public-URL browser gate ran and passed over real HTTPS; the committed systemd unit boots on
Linux and survives a real reboot, with the installed file byte-identical to the committed unit.
The closure stays conditional because the launchd half of §10 item 9 was never performed and the
public-URL gate used an ephemeral tunnel rather than a host EggUI operates, and because the store
suite is still red for a reason that predates this milestone: its load-sensitive p95 guard failed
the same way at the pre-hosting baseline `aa21f0f`. The aggregate browser suite is green as well —
the fourteen failures the pre-existing routing defect caused are cured by
[Chat M021](../../implementation/chat/021-route-bound-first-message.md), which fixes the product
rather than the harness.
