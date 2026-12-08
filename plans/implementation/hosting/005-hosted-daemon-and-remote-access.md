# H005 — Hosted daemon and remote access

Status: **conditionally closed** (2026-12-08). Implemented and gated. The public-URL browser gate ran and passed 4/4 over real HTTPS through an ephemeral tunnel in front of a local proxy, and the committed systemd unit booted in a Linux guest and was still active after a real reboot with the installed file byte-identical to the committed one. The committed launchd unit was never booted — this host cannot create the account the plist requires — so §10 item 9 is half met. The trusted proxy stays loopback-only by owner decision (2026-12-08), so the proxy and the app are assumed to run on the same host. Closure record: [closure record](../../closure/hosting/005-status.md).

Baseline `7c58094` plus the uncommitted Integration M019 tree; preserve it.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decision: [ADR-0042](../../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md)
(accepted 2026-12-07).
Research: [2026-12-07 hosted readiness](../../research/2026-12-07-hosted-daemon-and-multi-tenant-readiness.md).

Primary class: deployment and network security.

## 1. Objective

Make the server safe to run as a supervised daemon behind HTTPS on a remote
host: an explicit public URL, a TLS-terminating reverse proxy, cloud load
balancer or WAF upstream (the app ships no TLS listener), origin and Host
allowlists, secure cookies and HSTS, rate limits, a one-process-per-data-dir
lock, health and readiness, service units for systemd and launchd, and an
honest backup/upgrade/restore procedure. The remote surface is the existing web
app, installable and usable on a phone; a messaging bridge is not in scope.

## 2. Readiness and dependencies

- **Hard:** H001 closed (sessions and forced change); H002 closed (data-dir lock,
  control plane, multi-account startup).
- **Interface:** H003's Server tab and session list; H004's quotas.
- **Operational:** a real Linux host or a macOS host with launchd for the unit
  gate; a TLS-terminating proxy (Caddy or nginx) for the proxy gate.

## 3. Inspected current-state evidence

- The listener refuses every non-loopback address
  (`crates/eggui-server/src/main.rs:22241-22242`); `docs/local-operations.md`
  line 27 documents it as a supported limit.
- Every request must carry the exact Host authority; state-changing methods
  require the matching same-origin Origin; CORS is disabled; CSP keeps
  `frame-ancestors 'none'` ([runtime and HTTP](../../../architecture/runtime-and-http.md)).
- There is no TLS listener, no public-URL setting, no forwarded-header trust and
  no HSTS; the CSP is built once from the loopback origin.
- `eggui serve` runs in the foreground; there are no systemd or launchd units in
  the tree, and no data-directory process lock. Two processes on one data
  directory would both run the scheduler.
- The web app is responsive but has no installable manifest or service worker;
  session listing arrives with H003.
- 55 Playwright specs assume a loopback base URL and no login; H001 adds the
  login helper.
- `eggui doctor` checks local operations but has no public-exposure checks.

## 4. Invariants and non-goals

- A non-loopback bind is refused unless an HTTPS public URL is configured and
  `--trust-proxy` names the forwarding peer. Plain HTTP on a public interface
  never starts, and the app never terminates TLS itself.
- A non-loopback bind is refused while the bootstrap password is unchanged.
- Only the configured public origin is accepted; forwarded headers are honoured
  only from the trusted proxy.
- Cookies are `Secure` on HTTPS; HSTS is sent on every HTTPS response.
- One process per data directory, enforced by a lock, not by documentation.
- A failed startup check names the exact remedy and exits non-zero.
- **Non-goals:** Windows service units, a messaging bridge, push notifications,
  built-in TLS or ACME, a multi-node cluster, a load balancer inside the app, or
  a public landing page. A mobile app is not required; the responsive web app is the surface.

## 5. Expected changes

**Startup contract:** `--bind` accepts a non-loopback address only with
`--public-url https://host[:port]` and `--trust-proxy`, meaning a TLS-terminating
reverse proxy, cloud load balancer or WAF forwards to this listener. Without
both, startup exits with a named error. There is no `--tls-cert`/`--tls-key` in
this line: certificate issuance, renewal and storage belong to the upstream
layer. The same check refuses a remote bind while
`accounts.must_change_password = 1`.

**Origin and Host:** the allowed host set is derived from the public URL plus
the bind authority; the allowed origin set is the public origin plus the bind
origin on loopback. `X-Forwarded-Proto`, `X-Forwarded-Host` and
`X-Forwarded-For` are read only when the peer is the configured proxy (loopback
by default). A request with a mismatched Host or Origin is refused before any
handler, including the SSE routes.

**Cookies and headers:** `Secure` on HTTPS, `HttpOnly`, `SameSite=Lax`, HSTS
with a one-year max-age on HTTPS, and the existing CSP unchanged except its
origin. No inline script is introduced.

**Rate limits:** login is H001's; this plan adds a per-account API budget
(e.g. 600 requests per minute, burst 60), a per-account SSE cap (e.g. 8 live
streams) and a global per-address budget. Exceeding one returns `rate_limited`
with `Retry-After`. Limits are settings under the Server tab.

**Process supervision:** `server.lock` is acquired with an exclusive file lock
before the store opens; a second process exits with `data_dir_in_use`.
`SIGTERM` triggers graceful shutdown: stop accepting, settle or cancel runs per
the existing semantics, flush, release the lock. Health `/api/v1/healthz` stays
public and minimal; readiness `/api/v1/readyz` reports control schema, account
count and migration state without account data.

**Deployment artifacts:** `deploy/systemd/eggui.service` (dedicated user,
`Restart=always`, `EnvironmentFile` for secrets, journal logging) and
`deploy/launchd/io.eggui.server.plist` (RunAtLoad, KeepAlive). Documentation
covers Caddy and nginx snippets, firewall, file permissions, backup before
upgrade, restore on a stopped server, and the default-password gate.

**Remote surface:** an installable web-app manifest and icons, the existing
responsive layout, and a Sessions panel (H003) that lists devices and revokes
one or all. No push service.

**Doctor:** checks bind/public URL consistency, proxy trust, the default
password state, control schema, account count, data-dir permissions, lock
state, disk headroom and the open-runtime bound.

## 6. Work packages

1. **Bind, public URL and proxy trust.** The startup matrix, trusted-proxy peer
   check, forwarded-header parsing and the refusal messages.
2. **Origin/Host allowlist and headers.** Public and loopback origins, SSE
   parity, secure cookies, HSTS and the CSP origin update.
3. **Rate limits.** Account, address and SSE limits, settings, `Retry-After`
   and the audit of repeated failures.
4. **Process lock, health and graceful shutdown.** Lock acquisition, readiness
   payload, signal handling and the restart test.
5. **Service units and deployment docs.** systemd and launchd units, proxy
   snippets, firewall and permissions, upgrade/backup/restore runbook.
6. **Device sessions and installable web app.** Sessions panel wiring, manifest,
   icons and a mobile-viewport pass over the authenticated shell.
7. **Doctor and startup diagnostics.** The new checks and their exact remedies.
8. **Tests and the remote browser gate.** The bind matrix, proxy headers,
   origin refusal, cookie flags, rate limits, two-process refusal and a Chromium
   run against the public URL through the proxy.

## 7. Crash, cancel and concurrency semantics

Startup is ordered: config validation, lock, control database, account
enumeration, listener. A crash after the lock releases it; a stale lock is
harmless because the OS releases file locks on process death. Restart with an
in-flight run leaves it replayable and marked interrupted per the existing run
semantics. Graceful shutdown bounds the settle window and then cancels; a
second server never shares the scheduler. Rate-limit state is in memory and
resets on restart, which is acceptable for a single-process deployment and
stated in the docs.

## 8. Migration and compatibility

No content schema change. Control schema may gain settings rows only. An
existing loopback install upgrades without a new flag and continues to work;
choosing a remote bind requires the new flags. A deployment that terminates TLS
at a proxy but forgets `--trust-proxy` fails closed on the Origin check rather
than silently accepting HTTP. Reverting the binary leaves the data intact; the
service unit and public URL are configuration, not data.

## 9. Tests and verification

Focused: startup matrix (loopback, public without URL, public with proxy, a
`--tls-cert` flag rejected as unknown, default password), forwarded-header trust, origin/host rejection,
cookie flags, HSTS, rate limits, lock, readiness. Browser: login over HTTPS
through the proxy, SSE reconnect, session list and revoke, mobile viewport.
Operational: systemd unit starts on boot on a Linux host; launchd starts on a
macOS host; `doctor` reports every check.

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4 startup
cargo test -p eggui-server --bin eggui -- --test-threads=4 rate_limit
export PATH=/opt/homebrew/opt/node@22/bin:\$PATH
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
EGGUI_E2E_BASE_URL=https://eggui.example.test npm --prefix web run test:e2e
```

## 10. Acceptance

1. A non-loopback bind without an HTTPS public URL and `--trust-proxy` exits
   non-zero with a named error; plain HTTP on a public interface never listens;
   a `--tls-cert` flag is rejected as unknown.
2. A non-loopback bind is refused while the bootstrap password is unchanged.
3. A request with a foreign Host or Origin is refused before any handler; SSE
   is covered.
4. Cookies are `Secure` on HTTPS; HSTS is present; CSP keeps
   `frame-ancestors 'none'`.
5. Account, address and SSE limits return `rate_limited` with `Retry-After`.
6. A second process on the same data directory exits `data_dir_in_use`;
   `SIGTERM` shuts down gracefully and releases the lock.
7. `doctor` reports each exposure check with a remedy; readiness names the
   migration state without account data.
8. The public-URL Chromium gate logs in, streams an answer, reconnects and
   revokes a device session.
9. The systemd unit starts on boot on a Linux host, and the launchd unit starts
   on a macOS host; both are recorded with the exact commands.

## 11. Stop conditions

Stop and re-scope if: any public request reaches a handler without the Host/
Origin check; a forwarded header is trusted from a non-proxy peer; the cookie is
not `Secure` on HTTPS; the lock cannot be acquired before the scheduler starts;
the proxy gate cannot be run on a real host; or built-in TLS is demanded in v1
without a separate dependency decision.

## 12. Closure evidence and handoff

The closure record must include the startup matrix, the proxy header test, the
cookie/HSTS evidence, the rate-limit measurements, the two-process result, the
service-unit start evidence and the public-URL browser run. It must state that
Windows service units, a messaging bridge, built-in TLS and built-in ACME are
not delivered.
