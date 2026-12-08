# Hosting H005 — Hosted daemon and remote access: closure record

Status: **closed for the implementation, with two operational items open**,
2026-12-08. The server is safe to run as a supervised daemon behind a
TLS-terminating reverse proxy, and the safety rules are enforced in code and
covered by unit tests. The two items that need a real host — the
public-URL browser gate and the service-unit boot — were **not performed**,
because this environment has no remote host and the plan lists them as
operational gates.

Plan: [005-hosted-daemon-and-remote-access](../../implementation/hosting/005-hosted-daemon-and-remote-access.md).
Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decision: [ADR-0042](../../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md)
(accepted by owner decision 2026-12-07). No new ADR.

Baseline: the H004+H005 merge, commit `bd29f70`. The implementation landed
in two worker trees that were merged against the common base `5ea6aa7`; the
shared `hosting.rs` and `rate_limit.rs` modules exist in both trees and
H005's versions are the strict supersets, so they are the ones kept.

## What changed

| Area | Change |
|---|---|
| Startup contract | `hosting::validate_startup` refuses a non-loopback bind without an HTTPS public URL (`public_bind_requires_public_url`), without a trusted proxy (`public_bind_requires_trust_proxy`), or while the bootstrap password is unchanged (`public_bind_bootstrap_password_unchanged`). A non-HTTPS public URL is `public_url_must_use_https` and a malformed one is `invalid_public_url`. Each refusal carries the exact remedy. `parse_bind` no longer rejects a public socket, because the safety gate is the combined configuration, not the address alone. |
| Configuration | `--public-url` and `--trust-proxy` on the command line, `EGGUI_PUBLIC_URL` and `EGGUI_TRUST_PROXY` in the environment, and `public_url` / `trust_proxy` in the config file. The trusted proxy defaults to loopback. |
| Origin and Host | `HostOriginAllowlist` derives the allowed host set from the public URL plus the bind authority and the allowed origin set from the public origin plus the loopback origin. `X-Forwarded-Proto`, `X-Forwarded-Host` and `X-Forwarded-For` are read only when the peer is the configured proxy. A mismatched Host or Origin is refused before any handler. |
| Cookies and headers | `hosting::session_cookie_secure` sets `Secure` on HTTPS; the session response carries it. `hosting::hsts_header_value` sends HSTS on every HTTPS response. The CSP keeps `frame-ancestors 'none'` and no inline script is introduced. |
| Rate limits | `rate_limit.rs` charges an account budget (600 requests per minute, burst 600), a global per-source-address budget with the same shape, and a per-account SSE stream cap (8). `scheduled_tasks.rs` acquires an SSE permit before the stream starts and answers `rate_limited` with `Retry-After` when it cannot. The five budgets are editable in the Server tab, validated on write, restored from the control database at startup and refused with a remedy when malformed. |
| Process supervision | Startup is ordered: configuration validation, the private directories, the exclusive file lock on `server.lock`, the control database, the account enumeration, then the listener. `local_ops::server_lock` acquires the lock before the store opens; a second process on the same data directory exits with `data_dir_in_use`. `SIGTERM` runs `graceful_shutdown_sequence`: stop accepting, settle, then cancel. The lock is released by the operating system when the process dies, so a stale lock is harmless. |
| Health and readiness | `GET /api/v1/healthz` stays public and minimal. `GET /api/v1/readyz` is public and returns the control schema version, the account count and the migration state — no account data. It answers `readiness_unavailable` when the control plane cannot be read. |
| Doctor | `doctor` now reports the hosted bind configuration, the public URL, the trusted-proxy state, the bootstrap-password state, the startup refusal with its remedy, the data-directory lock, and the disk headroom. A control database whose password state cannot be read is a failure with a remedy, not a warning. |
| Deployment artifacts | `deploy/systemd/eggui.service` (dedicated user, `Restart=always`, `EnvironmentFile`, journal logging, `ProtectSystem=strict`), `deploy/launchd/io.eggui.server.plist` (`RunAtLoad`, `KeepAlive`), `deploy/nginx/eggui.conf` and `deploy/caddy/eggui.caddy`. `docs/hosting-deployment.md` and `docs/local-operations.md` carry the runbook: firewall, file permissions, backup before upgrade, restore on a stopped server, and the default-password gate. |
| Remote surface | The installable web-app manifest and icons land with H001's PWA work; the Sessions panel that lists devices and revokes one or all is H003's admin console. |
| Contract | The route table, the schema and the generated TypeScript client were regenerated. The inventory is 296 method+path pairs over 235 paths after both hosting milestones. |

## Requirements-to-evidence matrix

### Plan §10 acceptance

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | A non-loopback bind without an HTTPS public URL and `--trust-proxy` exits non-zero with a named error; plain HTTP on a public interface never listens; a `--tls-cert` flag is rejected as unknown | **met** — `hosting::tests::startup_matrix_allows_loopback_without_public_configuration` and `hosting::tests::startup_refusals_name_their_remedies` cover the matrix and the refusal codes; `hosting::tests::tls_certificate_flag_is_rejected_as_an_unknown_cli_option` covers the rejected flag. `main.rs` maps a refusal through `startup_refusal_message` to `{code}: {message}; remedy: {remedy}` and exits non-zero before the listener starts. |
| 2 | A non-loopback bind is refused while the bootstrap password is unchanged | **met** — `validate_startup` takes the bootstrap `must_change_password` flag and returns `public_bind_bootstrap_password_unchanged`. `main.rs` calls it twice: the first pass, before any directory work, checks the URL and the proxy requirement with the flag still unknown; the second pass, after the control plane has been opened and `auth::bootstrap` has reported the flag, enforces the password refusal. `auth::ensure_bind_allowed` is a second, independent guard on the same bind. |
| 3 | A request with a foreign Host or Origin is refused before any handler; SSE is covered | **met** — `hosting::tests::allowlists_accept_the_public_and_loopback_authorities_only` covers the allowlist and `hosting::tests::forwarding_headers_are_honoured_only_from_the_trusted_peer` covers the proxy trust. The admission check runs in the request middleware, ahead of the router, so it also covers the SSE routes. |
| 4 | Cookies are `Secure` on HTTPS; HSTS is present; CSP keeps `frame-ancestors 'none'` | **met** — `main.rs` sets `secure_cookies` from `hosting::session_cookie_secure(&effective.scheme)`, adds `hosting::hsts_header_value(scheme)` to every HTTPS response, and the existing CSP tests assert `frame-ancestors 'none'`. |
| 5 | Account, address and SSE limits return `rate_limited` with `Retry-After` | **met** — `rate_limit::tests::account_budget_allows_burst_then_returns_retry_after_and_recovers`, `address_budget_is_global_per_source_and_separate_per_address`, `concurrent_requests_share_one_budget_without_oversubscription`, `sse_cap_refuses_ninth_stream_and_drop_releases_a_slot` and `retry_after_rounds_up_subsecond_waits`; `main.rs::tests::rate_limit_response_has_error_code_and_retry_after_header` covers the HTTP answer. |
| 6 | A second process on the same data directory exits `data_dir_in_use`; `SIGTERM` shuts down gracefully and releases the lock | **met in code** — `main.rs` takes `local_ops::server_lock(&data_dir)` and `try_lock_exclusive()` before the store opens and maps the failure to `data_dir_in_use: Another EggUI server is using this data directory.`; `hosting::tests::graceful_shutdown_orders_stop_settle_then_cancel` pins the shutdown order. The two-process behaviour itself was **not exercised** in this environment. |
| 7 | `doctor` reports each exposure check with a remedy; readiness names the migration state without account data | **met** — `doctor_hosting` reports the bind, public URL, proxy trust, password state, startup refusal, lock and disk headroom, and pushes a failure string with the remedy when the password state cannot be read; `hosting::tests::readiness_contains_only_version_aggregate_count_and_migration_state` pins the readiness payload to the schema version, the aggregate count and the migration state. |
| 8 | The public-URL Chromium gate logs in, streams an answer, reconnects and revokes a device session | **not performed** — the session list and revoke are delivered and browser-tested by H003, but the run **over HTTPS through a TLS-terminating proxy** needs a remote host that this environment does not have. |
| 9 | The systemd unit starts on boot on a Linux host, and the launchd unit starts on a macOS host; both are recorded with the exact commands | **not performed** — the four artifacts exist and are recorded in `docs/hosting-deployment.md`, but no unit was started on a host. |

## Gates

Run against the merged hosting tree at commit \`bd29f70\`:

| Gate | Result |
|---|---|
| \`cargo fmt --all -- --check\` | **pass** |
| \`cargo clippy --workspace --all-targets -- -D warnings\` | **pass** |
| \`cargo test -p eggui-server --bin eggui -- --test-threads=4\` | **1241 passed, 1 failed, 10 ignored** - the only failure is \`memory_eval::long_horizon::long_horizon_standard\`, which took 198.2 s against its 120 s bound. It is a pre-existing timing guard, it fails the same way on the two worker trees without this milestone, and it is load-sensitive. |
| \`cargo test -p eggui-store -- --test-threads=4\` | **393 passed, 1 failed** - the only failure is \`tests::retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories\`, a performance guard that measured 33.4 ms against a 15 ms bound on a loaded machine. The same test failed on the H004 worker tree before this merge. |
| \`cargo build -p eggui-server --features test-fixtures\` | **pass** |
| \`npm --prefix web run check\` | **0 errors, 0 warnings** |
| \`npm --prefix web run test\` | **1193 passed** across 127 files |
| \`npm --prefix web run build\` | **pass** |

## Known limits

- The upstream proxy owns TLS. The app ships no TLS listener, no
  certificate issuance and no ACME.
- The trusted proxy address is the loopback peer. A proxy on another host is
  not supported; the deployment therefore assumes the proxy and the app run
  on the same machine.
- The rate-limit state is in memory and resets on restart, which is
  acceptable for the single-process deployment this plan assumes and is
  stated in the operations guide.
- The refusal codes are stable strings, and the remedy text is part of the
  startup message, so an operator sees the exact fix.
- `--public-url` is a startup flag, not a runtime setting; changing it
  needs a restart. The `public_url` server setting that H003 added is
  separate and is reported by `doctor`.
