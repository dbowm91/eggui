# H001 — The account boundary: bootstrap admin, sessions and login

Status: **closed** (2026-12-07). ADR-0042 was accepted by owner decision, so the
hard dependency held. Implemented: control schema 1, the session gate, the
bootstrap administrator and the browser login. Closure record:
[closure record](../../closure/hosting/001-status.md).

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: [ADR-0042](../../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md)
(accepted 2026-12-07), [ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md) (the contract
this changes).
Research: [2026-12-07 hosted readiness](../../research/2026-12-07-hosted-daemon-and-multi-tenant-readiness.md).

Primary class: security boundary and client-contract change.

## 1. Objective

Give the server a real authentication boundary before it can listen anywhere but
loopback: one bootstrap administrator, hashed passwords, opaque server-side
sessions, a forced first change, default-deny routing, a login screen, and a
test harness that logs in. The content database stays single-tenant in this
milestone; H002 makes account count more than one.

## 2. Readiness and dependencies

- **Hard:** ADR-0042, accepted by owner decision on 2026-12-07. Nothing else
  blocks the start.
- **Interface:** ADR-0029 client schema and generated TypeScript; the existing
  Host/Origin checks; the existing `AppState` and router.
- **Operational:** the e2e suite's server bootstrap; no live deployment is
  required to close, but the browser gate is.

## 3. Inspected current-state evidence

- No authentication exists. `Cargo.toml` declares no password, cookie, session
  or token crate; `crates/eggui-server/src/main.rs` builds 226 `.route(` calls,
  none of them an auth route.
- The listener refuses a non-loopback address
  (`main.rs:22241-22242`), and [runtime and HTTP](../../../architecture/runtime-and-http.md)
  states that every request must carry the exact Host authority and a matching
  Origin for state-changing methods.
- One content store and one provider manager are opened at startup
  (`main.rs:984-985`), and `AppState` holds them as single fields
  (`main.rs:648-703`). This milestone deliberately does not change that.
- 55 Playwright specs navigate directly with `page.goto`; the e2e server is
  started with its own `EGGUI_E2E_CONFIG_DIR` and `EGGUI_E2E_DATA_DIR`.
- Settings are global `app_settings` key/value rows; the owner profile is not an
  account object.
- The control database does not exist. `eggui.sqlite3` is the only database, at
  schema 66, opened with WAL and a five-second busy timeout.

## 4. Invariants and non-goals

- No `/api/v1` route except health, login and the forced-change endpoints is
  reachable without a valid session.
- The default credential never coexists with a non-loopback listener: startup
  reads `must_change_password` and refuses a remote bind while it is set.
- A session token is never stored in plaintext and never appears in a response
  body, log or export.
- A wrong password takes the same time and returns the same error as an unknown
  username.
- **Non-goals:** a second account, per-account data roots, custom roles, global
  providers, TLS termination, a messaging bridge, open signup, email or SSO.
  Those are H002–H005.

## 5. Expected changes

**Control database (`<data_dir>/control.sqlite3`, control schema 1):**

```sql
CREATE TABLE accounts (
  id TEXT PRIMARY KEY,
  username TEXT NOT NULL UNIQUE,
  display_name TEXT NOT NULL,
  password_hash TEXT NOT NULL,
  role TEXT NOT NULL CHECK(role IN ('admin','user')),
  state TEXT NOT NULL CHECK(state IN ('active','disabled')),
  must_change_password INTEGER NOT NULL DEFAULT 0,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL,
  last_login_at_ms INTEGER
);
CREATE TABLE sessions (
  id TEXT PRIMARY KEY,
  account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
  token_hash TEXT NOT NULL UNIQUE,
  created_at_ms INTEGER NOT NULL,
  last_seen_at_ms INTEGER NOT NULL,
  expires_at_ms INTEGER NOT NULL,
  revoked_at_ms INTEGER,
  user_agent TEXT,
  source_addr TEXT
);
CREATE TABLE server_settings (key TEXT PRIMARY KEY, value TEXT NOT NULL);
```

The control database is created with mode 0600 beside `eggui.sqlite3`; its
parent directory keeps the existing 0700 rule.

**Routes** (new, under `/api/v1/auth`): `POST login`, `POST logout`,
`GET me`, `POST password`. Errors are the existing versioned `ApiError` with
stable codes `unauthenticated`, `invalid_credentials`, `password_change_required`,
`weak_password`, `rate_limited`, `account_disabled`.

**Middleware:** resolve the `eggui_session` cookie to a session and account,
reject a revoked/expired/disabled one, insert `AccountContext` into request
extensions, and gate every route. A route without a declared auth policy is a
startup error; the allowlist is health, login, logout and the forced-change
password route.

**Bootstrap:** on startup, if `accounts` is empty, insert `admin` with an
Argon2id hash of `admin`, `role='admin'`, `must_change_password=1`. Print one
warning naming the forced change. If the bind is non-loopback and the row still
has `must_change_password=1`, refuse to start.

**Password rules:** Argon2id with a per-password salt and documented parameters;
minimum 12 characters after the change; the new password must differ from
`admin`; changing it rotates the current session token and revokes every other
session for that account.

**Rate limit:** five failed logins per username and source address per fifteen
minutes, then `rate_limited` with a bounded retry hint; failures are counted
before the hash comparison and never reveal whether the username exists.

**Web:** a `#/login` route outside the app shell, a forced-change screen that
cannot be dismissed, a boot guard that calls `GET me` before loading state, and
a logout action in the owner menu. The existing app shell renders only after the
session resolves.

**Tests:** a shared Playwright `loginAsAdmin(page)` helper used by all 55 specs;
the mock provider and widget servers are unchanged.

## 6. Work packages

1. **Control store and migrations.** Add the control schema above, a separate
   `user_version`, 0600 creation, open/migrate/refuse-newer semantics, and unit
   tests for empty, populated and newer-than-binary databases.
2. **Passwords and bootstrap.** Argon2id hashing, constant-time verification,
   dummy-hash comparison for unknown users, the one-time `admin` row, and the
   non-loopback refusal while `must_change_password` is set.
3. **Sessions.** Token generation, SHA-256 at rest, cookie attributes, absolute
   and idle expiry, the ten-session cap, rotation, revocation and the cleanup of
   expired rows.
4. **Middleware and account context.** A `RequireSession` layer with a declared
   policy per route, the forced-change gate, `AccountContext`, and a test that
   enumerates the router and fails on an undeclared route.
5. **Auth routes and contract.** The four routes, stable error codes, the
   ADR-0029 schema additions, the generated client regeneration and contract
   tests.
6. **Web shell.** Login, forced change, boot guard, logout, session-expiry
   handling on a 401 and the router entry; no content route renders before
   `me` resolves.
7. **Harness and docs.** `loginAsAdmin` for every spec, a server test bootstrap
   helper, the startup warning, `docs/local-operations.md` and
   `architecture/runtime-and-http.md` updates, and the ADR-0042 owner-decision
   record (written at acceptance, 2026-12-07).

## 7. Crash, cancel and concurrency semantics

Login is a single control-database transaction: the session row is committed
before the cookie is set, so a crash cannot leave a cookie without a session.
A crash during a password change leaves the old hash and the old session valid
until the transaction commits. Two simultaneous logins create two independent
sessions; the cap evicts the oldest. A server restart leaves sessions valid
because they are database rows, not memory. Revocation is one conditional
update. No provider call is involved anywhere in this milestone.

## 8. Migration and compatibility

The content database is not migrated. The control database is new. An existing
install upgrades by starting once: the control database is created, the owner
logs in with `admin`/`admin`, and is forced to change. The data, runs and
exports are untouched. A downgrade to a binary without H001 would ignore the
control database; the content stays readable. Document that a remote bind now
requires the change first.

## 9. Tests and verification

Focused: control-store unit tests; password/rate-limit unit tests; middleware
route-enumeration test; session expiry/rotation tests; auth route contract
tests. Browser: login, wrong password, forced change, logout, expired session,
deep link to a protected page redirecting to login. Security: cookie flags under
HTTP and HTTPS, no token in a response body, no username enumeration, and the
non-loopback refusal.

Commands, once implemented:

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4 auth
cargo test -p eggui-server --bin eggui -- --test-threads=4 control
export PATH=/opt/homebrew/opt/node@22/bin:\$PATH
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npm --prefix web run test:e2e
```

## 10. Acceptance

1. A fresh data directory starts, prints the bootstrap warning, and refuses a
   non-loopback bind while the default password stands.
2. `admin`/`admin` logs in once and every route except the change screen,
   logout and health returns `password_change_required` until the change.
3. The new password is at least 12 characters, differs from the default, is
   stored as an Argon2id hash, and rotates the session.
4. An unauthenticated request to any of the 226 existing routes returns
   `unauthenticated`; the route-enumeration test proves none is undeclared.
5. A revoked or expired session fails on the next request; a disabled account
   fails on the next request.
6. The cookie is `HttpOnly`, `SameSite=Lax`, `Path=/`, and `Secure` under
   HTTPS; no response body contains the token.
7. Six failed logins return `rate_limited`, and the same failure is returned
   for an unknown username.
8. All 55 Playwright specs pass through the shared login helper, including a
   cold-start run.
9. The client schema and generated TypeScript include the auth routes and
   types, and the contract gate passes.

## 11. Stop conditions

Stop and re-scope if: any content route can be reached without a session after
the middleware is added; the default credential can coexist with a non-loopback
listener; a token appears in a log or response; the control database requires a
migration of `eggui.sqlite3` (that is H002's decision, not this plan's); the
e2e suite needs a bypass instead of a login helper; or ADR-0042 is revised in a
way that changes the account boundary.

## 12. Closure evidence and handoff

A closure record must list the control schema version, the auth route table, the
exact cookie flags observed in a browser, the route-enumeration count, the
rate-limit measurement, the six-account e2e result and the full gate output. It
must state that H002 (second account) and H005 (remote bind) are not delivered.
H002's implementer needs the account id and data-root fields this plan does not
add; H005 needs the default-password and session behavior this plan fixes.
