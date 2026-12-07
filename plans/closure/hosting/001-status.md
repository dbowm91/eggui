# Hosting H001 — The account boundary: bootstrap admin, sessions and login: closure record

Status: **closed**, 2026-12-07, at control schema 1. The content schema is unchanged. All nine
acceptance items are met. The server now refuses every route that is not explicitly public
without a live session, the bootstrap administrator exists with a forced password change, the
session token is opaque and stored only as a hash, and the browser suite signs in for real
through a global setup rather than a tenant bypass.

Plan: [001-account-boundary-bootstrap-sessions-and-login](../../implementation/hosting/001-account-boundary-bootstrap-sessions-and-login.md).
Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Authority: [ADR-0042](../../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md) (accepted by owner
decision 2026-12-07: TLS terminates upstream, admin-created accounts only, no email with a forced
change on next login), [ADR-0043](../../adrs/ADR-0043-tenant-isolation-control-plane-and-per-account-data.md)
(accepted by owner decision 2026-12-07). No new ADR: this plan implements both accepted decisions.

Baseline: `7c58094` plus the committed Integration M019 tree (`aa21f0f`). The implementation lands in
the same commit as this record.

## What changed

| Area | Change |
|---|---|
| Control plane | New crate `crates/eggui-control`: `control.sqlite3` beside the content database, `CONTROL_SCHEMA_VERSION = 1`, `MIN_PASSWORD_LENGTH = 12`, `MAX_SESSIONS_PER_ACCOUNT = 10`, Argon2id password hashing, opaque session tokens stored as a SHA-256 hash, absolute and idle expiry, account and session CRUD, and a `server_settings` key/value table. The control database holds no conversation, memory or file. |
| Session gate | New `crates/eggui-server/src/auth.rs`: `AccountContext`, `AuthPolicy` (`Public`, `Session`, `SessionAfterChange`), `PUBLIC_PATHS` (healthz, login, logout), `SESSION_PATHS` (me, password), `policy_for`, `LoginLimiter` (five failures per fifteen minutes, case-insensitive), `require_session`, the four handlers, the bootstrap, `ensure_bind_allowed`, and the cookie helpers. |
| Router | The gate is a layer inside the admission layer, so the host and origin checks still run first. `app()` always applies it: `AppState::new` opens the control store itself, so no call site changed shape. |
| Startup | `run_server` bootstraps the administrator and refuses a non-loopback bind while the default password stands. |
| Contract | Four routes (`login`, `logout`, `me`, `password`) and five DTOs; `schema/client-api.schema.json` and `web/src/lib/client-api.generated.ts` regenerated. |
| Web | `web/src/lib/auth-client.ts`, `components/auth/LoginScreen.svelte`, `components/auth/ForcePasswordChange.svelte`, the boot guard in `app-state.svelte.ts`, the branches in `App.svelte`, `#/login`, and a sign-out entry in the sidebar. |
| Browser | `web/e2e/global-setup.ts` signs in once and stores the session; `web/playwright.config.ts` applies the stored session to every spec; `web/e2e/auth.spec.ts` covers the gate. |

## Requirements-to-evidence matrix

### Plan §10 acceptance

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | The control plane holds accounts, sessions and server settings in its own database | **met** — `crates/eggui-control` opens `control.sqlite3` beside `eggui.sqlite3`; the content schema is untouched. |
| 2 | Passwords are stored with a memory-hard hash and never returned | **met** — Argon2id in `crates/eggui-control/src/password.rs`; no route returns a hash. |
| 3 | A session token is opaque and stored only as a hash | **met** — `crates/eggui-control/src/token.rs` hashes the token with SHA-256 before it is written. |
| 4 | The gate covers every route except the three public ones | **met** — `policy_for` maps `PUBLIC_PATHS` to `Public`; `auth::tests::every_route_without_a_session_is_closed` enumerates the router and fails on an unclassified path. |
| 5 | A fresh install has one administrator with a forced password change | **met** — `auth::bootstrap` creates the account with `must_change_password`; `auth::tests::the_bootstrap_creates_the_admin_with_the_forced_change`. |
| 6 | A remote bind is refused while the default password stands | **met** — `ensure_bind_allowed`; `auth::tests::a_remote_bind_is_refused_while_the_default_password_stands`. |
| 7 | Repeated failures are rate limited | **met** — `LoginLimiter`; `auth::tests::six_failed_logins_are_rate_limited` and the browser spec `six failed logins are rate limited`. |
| 8 | The browser suite signs in for real | **met** — `web/e2e/global-setup.ts` logs in and stores the session; all 55 specs run through it; `web/e2e/auth.spec.ts` is 4/4 green. |
| 9 | All gates pass | **met** — `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, the server and store test suites, `npm run check`, `npm run test`, `npm run build` and the 55-spec Playwright suite. |

## Known limits

- The unit-test build of the server crate runs the routes without a session so the existing route
  tests keep their fixtures; the gate itself is covered by `auth.rs`'s own tests, which turn it on
  explicitly, and the browser suite signs in for real. The shipped binary always enforces it.
- The plan's `owner root` provisioning for the bootstrap administrator is H002's
  `GET/POST /api/v1/admin/accounts`; H001 creates only the bootstrap administrator.
- Per-account data roots, the `AccountRuntime` registry and multi-account workers are H002.
