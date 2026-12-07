# H003 — Roles, custom permissions, audit and the admin console

Status: **blocked on H002 closure** (2026-12-07), planning only. No schema,
route or web change is implemented. Baseline `7c58094` plus the uncommitted
Integration M019 tree; preserve it.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: [ADR-0042](../../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md)
(accepted 2026-12-07), [ADR-0043](../../adrs/ADR-0043-tenant-isolation-control-plane-and-per-account-data.md)
(accepted 2026-12-07).
Research: [2026-12-07 hosted readiness](../../research/2026-12-07-hosted-daemon-and-multi-tenant-readiness.md).

Primary class: authorization model and owner-facing administration.

## 1. Objective

Replace the builtin `admin`/`user` text column with a permission catalogue and
named custom roles, enforce a declared permission on every route, make role
changes and session revocation effective on the next request, add an
append-only audit, and complete the `#/admin` console: users, roles, sessions,
audit and server settings. The admin console never reads another account's
content.

## 2. Readiness and dependencies

- **Hard:** H002 closed (accounts, data roots, `AccountContext`, minimal admin
  API and `#/admin`).
- **Interface:** H001's session middleware; H002's control schema; the ADR-0029
  client contract; the existing Settings tab shell (Chat M012) — the admin
  console is a separate `#/admin` route, not a Settings tab.
- **Operational:** a browser gate for every admin tab and an accessibility scan.

## 3. Inspected current-state evidence

- Accounts carry a text `role` with only `admin` and `user`; there is no
  permission table and no route declares a permission beyond the session gate.
- The router has 226 `.route(` calls; no permission metadata exists, so a
  missing check would be invisible.
- `app_settings` is a global key/value table; there is no server-versus-account
  settings split.
- There is no audit table and no session listing; H001 stores sessions but
  exposes only the current one.
- The web shell has a Settings page with routed tabs (Chat M012) and no
  `#/admin` route.
- Bot capability grants (Bots M005) already use an argument-hash, single-use
  approval model; the policy UI is planned separately as Bots M029 and shares
  the permission vocabulary but not the storage.

## 4. Invariants and non-goals

- Default deny: a route without a declared permission fails at startup, not at
  request time.
- Unknown permission names fail closed; a custom role cannot invent one.
- The builtin `admin` role holds every permission explicitly, not by bypass;
  the builtin `user` role holds content permissions only.
- A role change, disable or session revoke takes effect on the next request.
  Permissions are resolved per request from the control plane.
- The last enabled administrator cannot be demoted, disabled or deleted.
- Audit is append-only and metadata-only: actor, action, target, result, time,
  source address. It never contains content, prompts, tokens or provider keys.
- **Non-goals:** per-bot policy modes (Bots M029), global providers and quotas
  (H004), TLS and remote bind (H005), SSO, email, billing, impersonation.

## 5. Expected changes

**Control schema 3:**

```sql
CREATE TABLE roles (
  id TEXT PRIMARY KEY,
  name TEXT NOT NULL UNIQUE,
  builtin INTEGER NOT NULL DEFAULT 0,
  permissions_json TEXT NOT NULL,
  created_at_ms INTEGER NOT NULL,
  updated_at_ms INTEGER NOT NULL
);
CREATE TABLE audit_log (
  id TEXT PRIMARY KEY,
  actor_account_id TEXT,
  action TEXT NOT NULL,
  target TEXT,
  result TEXT NOT NULL,
  detail_json TEXT,
  source_addr TEXT,
  created_at_ms INTEGER NOT NULL
);
ALTER TABLE accounts ADD COLUMN role_id TEXT REFERENCES roles(id);
```

Builtins `admin` and `user` are seeded; `accounts.role_id` is backfilled from
the old text column, which is dropped.

**Permission catalogue** (server constants, one enum):
`server.read`, `server.manage`, `accounts.read`, `accounts.write`,
`roles.read`, `roles.write`, `sessions.read`, `sessions.revoke`,
`audit.read`, `providers.global.read`, `providers.global.write`,
`providers.global.use`, `chat.use`, `memory.use`, `bots.use`,
`agents.use`, `coding.use`, `space.use`, `library.use`, `schedules.use`,
`mcp.use`, `tools.configure`. The admin role holds all; the user role holds
`chat.use` through `tools.configure` and no administration permission.

**Route declarations:** every route gains a permission (or `Public`/`Session`
for health, login and the forced change). The startup test enumerates the
router and fails on an undeclared path. A `require_permission` extractor
returns `forbidden` with a stable code.

**Admin routes** under `/api/v1/admin`: users list/create/update/disable/enable/
password-reset, roles list/create/update/delete, sessions list/revoke, audit
list with filters, and server settings read/write. Creating or editing a role
validates every permission name.

**`#/admin`:** a routed tabbed page (Users, Roles, Sessions, Audit, Server)
using the existing tablist pattern. Users shows account, role, state, last
login and session count. Roles shows builtin/custom, member count and a
permission checklist. Sessions shows device, source, last seen and revoke.
Audit is a bounded, filterable list. Server shows the public URL, registration
policy and the control-plane schema version; editing requires `server.manage`.

**Password reset:** an admin writes a temporary password and
`must_change_password=1`; the target's sessions are revoked. No email. The
audit records the action but not the password.

## 6. Work packages

1. **Control schema 3 and role backfill.** Roles, `role_id`, audit table,
   builtin seeding, backfill and a migration test with existing accounts.
2. **Permission catalogue and enforcement.** The enum, `require_permission`,
   per-route declarations, a startup completeness test over every route, and
   a matrix test for every permission.
3. **Role administration.** Create/update/delete custom roles, builtin
   immutability, last-admin protection, member counts and validation.
4. **Session administration.** List live sessions, revoke one or all, and show
   the current session distinctly; revocation is immediate.
5. **Audit.** Append on login, logout, password change/reset, account and role
   changes, session revoke, provider and server-settings writes; bounded
   filters; retention is the existing backup horizon; no content fields.
6. **Admin console UI.** The five tabs, error/loading states, keyboard and
   accessibility, and the `#/admin` route guard by permission.
7. **Client contract and tests.** Schema additions, generated client,
   permission-denied tests, browser gates for each tab, and a second-account
   test where a `user` sees no admin route.

## 7. Crash, cancel and concurrency semantics

Role writes are single transactions; two admins editing one role last-write
wins with an `updated_at` check that returns `conflict`, never a silent
overwrite. A role deletion with members is refused. Changing the last admin is
refused inside the transaction. A permission change does not wait for session
expiry because permissions are resolved per request; an in-flight run keeps the
permissions it started with and is not retroactively refused mid-call. Audit
writes are synchronous with the action they record; a failed audit write fails
the action for security-relevant changes.

## 8. Migration and compatibility

The control schema moves from 2 to 3; the content schema is untouched. Existing
accounts keep their effective role (admin stays admin, user stays user). A
control database at v3 cannot be opened by an H002 binary; `doctor` reports the
version and refuses. The web bundle routes `#/admin` only when the account holds
`accounts.read` or `server.read`; a direct URL without permission renders a
forbidden page, not a redirect loop.

## 9. Tests and verification

Focused: role migration; permission matrix; route completeness; last-admin
protection; revocation immediacy; audit completeness and redaction; role
conflict. Browser: each admin tab, a custom role with one permission, a denied
route, and a second account that cannot see the console. Security: audit has no
content; password reset returns no hash; a role change invalidates the old
permission on the next request.

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4 permission
cargo test -p eggui-server --bin eggui -- --test-threads=4 audit
export PATH=/opt/homebrew/opt/node@22/bin:\$PATH
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npm --prefix web run test:e2e
```

## 10. Acceptance

1. Every route declares a permission or an explicit public/
   session policy; the startup test fails on an undeclared route.
2. A custom role with one content permission can use that surface and is
   refused everywhere else.
3. A role change takes effect on the next request; a session revoke fails the
   next request.
4. The last enabled admin cannot be demoted, disabled or deleted.
5. Audit records every listed action, contains no content or secret, and is
   filterable and bounded.
6. `#/admin` renders five working tabs; a `user` account cannot reach any of
   them by URL.
7. Password reset forces a change and revokes the target's sessions.
8. All gates pass, including the browser and accessibility gates.

## 11. Stop conditions

Stop and re-scope if: a route cannot declare a permission without changing its
contract; a permission name leaks into the web bundle beyond a label; the last
admin can be removed; audit needs content to be useful (that would violate the
privacy invariant); or the admin console becomes a content browser.

## 12. Closure evidence and handoff

The closure record must include the permission matrix, the route-completeness
count, the audit sample, the last-admin test, the revocation measurement and the
five browser tabs. It must state that global providers and quotas are H004 and
that remote exposure is H005. H004 needs the `providers.global.*` permissions
and the admin server-settings surface this plan builds.
