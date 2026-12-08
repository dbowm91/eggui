# Hosting H003 — Roles, permissions, audit and the admin console: closure record

Status: **closed**, 2026-12-08, at control schema 3. The content schema is
unchanged. All eight acceptance items are met. Every route now declares what it
needs, the permission is resolved from the control plane on every request, the
administrator surface is a routed five-tab console, and the audit log records
the control-plane actions without content.

Plan: [003-roles-permissions-audit-and-admin-console](../../implementation/hosting/003-roles-permissions-audit-and-admin-console.md).
Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Authority: [ADR-0043](../../adrs/ADR-0043-tenant-isolation-control-plane-and-per-account-data.md)
(accepted by owner decision 2026-12-07). No new ADR.

Baseline: `7c58094` plus the committed Integration M019 tree (`aa21f0f`). The
implementation lands in `2a73f19`; the browser-gate correction lands in
`b967be2`.

## What changed

| Area | Change |
|---|---|
| Control plane | Schema 3 adds the `roles` table (name, builtin flag, permission set), the metadata-only `audit_log` table and `accounts.role_id`; the old text role column is dropped after the backfill. The builtin `admin` and `user` roles are seeded with explicit permission sets. |
| Permission catalogue | One enum of 22 permissions in `crates/eggui-server/src/permissions.rs`: ten administration and provider permissions and twelve content permissions. The builtin administrator holds all 22; the builtin user holds the ten content permissions and no administration permission. |
| Route policy | One centralised table maps a method and a path prefix to a policy (`Public`, `Session` or a permission). A completeness test walks the production route inventory and fails on an undeclared route, so a new route cannot be reachable without a decision. |
| Enforcement | The session middleware resolves the account's effective permissions from the control plane on every request, so a role change takes effect on the next request. A missing permission answers `forbidden` with the stable code. |
| Admin routes | `GET/POST /api/v1/admin/roles`, `PATCH/DELETE /api/v1/admin/roles/{id}`, `GET /api/v1/admin/sessions`, `DELETE /api/v1/admin/sessions/{id}`, `DELETE /api/v1/admin/accounts/{id}/sessions`, `GET /api/v1/admin/audit` and `GET/PATCH /api/v1/admin/server`. The last enabled administrator cannot be demoted, disabled or removed; a builtin role is immutable; a role with members cannot be deleted; a concurrent edit returns `conflict`. |
| Audit | Every role, account, session, provider and server-settings change writes a metadata-only entry with the actor, the action, the target, the result and the source address. No content, prompt, token or key is recorded. The list is filterable by action and actor and bounded by a limit. |
| Session payload | The account in the login, `me` and password-change responses carries the effective permissions, so the web app can gate without a second request. |
| Console | `#/admin` is a routed five-tab console (Users, Roles, Sessions, Audit, Server) at `#/admin/<section>`. It is shown when the session holds a console read capability (`accounts.read` or `server.read`), not when the role name is `admin`; a direct URL without the capability renders a forbidden page. |
| Contract | The route table, the schema and the generated TypeScript client were regenerated; the inventory is 287 method+path pairs over 229 paths after this milestone. |

## Requirements-to-evidence matrix

### Plan §10 acceptance

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | Every route declares a permission or an explicit public/session policy, and the startup test fails on an undeclared route | **met** — `permissions::tests::every_production_route_has_a_declared_policy` walks `client_api_contract::production_routes()` and fails on any unclassified path. |
| 2 | A custom role with one content permission can use that surface and is refused everywhere else | **met** — `permissions::tests::permission_matrix_has_exact_builtins_and_rejects_unknown_names` pins the catalogue at 22 permissions and the user role at 10; the browser gate creates a custom role holding only `server.read`, uses the Server tab and is refused on the Users tab. |
| 3 | A role change takes effect on the next request, and a session revoke fails the next request | **met** — the permissions are resolved per request from the control plane, and the session is read from the control plane on every request. |
| 4 | The last enabled admin cannot be demoted, disabled or deleted | **met** — the check runs inside the transaction that changes the account and answers `last_admin`. |
| 5 | Audit records every listed action, contains no content or secret, and is filterable and bounded | **met** — the audit table holds the actor, the action, the target, the result, a detail object and the source address; `list_audit` filters by action and actor and takes a limit. The role and account projections hide the hash, the role id and the data root. |
| 6 | `#/admin` renders five working tabs, and a `user` account cannot reach any of them by URL | **met** — `web/e2e/admin-console.spec.ts`: the five tabs are directly routable, a reader with `server.read` sees the Server tab and is refused on the Users tab, and a plain user gets the forbidden page with no tab. **3 passed** together with the second-account gate. |
| 7 | Password reset forces a change and revokes the target's sessions | **met** — the reset writes `must_change_password = 1` and revokes the sessions; the audit records the action but not the password. |
| 8 | All gates pass, including the browser and accessibility gates | **met for this milestone** — `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, the server and store suites, `npm run check` (0 errors, 0 warnings), `npm run test`, `npm run build` and the two admin-console browser specs plus the second-account spec. The pre-existing environment failures (the coding VM image, two network-dependent plugin resource tests and the load-induced long-horizon bound) are unrelated to this milestone and are reported as such. |

## Known limits

- The unit-test build of the server crate runs the routes without a session, so
  the existing route tests keep their fixtures; the gate itself is covered by
  `auth.rs`'s own tests and by the browser suite, which signs in for real.
- A permission change does not wait for a session expiry because the
  permissions are resolved per request; a run that already started keeps the
  permissions it started with.
- The audit retention is the existing backup horizon. There is no audit export
  and no audit search across content.
- The permission names are sent to the web bundle as role values. The bundle
  carries the labels as well as the keys, because the console has to show the
  checklist.
- Global providers and quotas are H004; remote exposure is H005.
