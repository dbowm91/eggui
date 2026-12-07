# ADR-0042 — Remote exposure, accounts and sessions for a hosted daemon

Status: **accepted** by owner decision, 2026-12-07. Accepted with four answers
recorded under "Owner decision" below; decision 10 was amended at acceptance to
match the TLS answer. No schema, route or behaviour change is implemented
yet — H001 implements this ADR.
Baseline `7c58094` plus the uncommitted Integration M019 working tree; every one of those changes is preserved.

Related: [ADR-0019](ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) (the
owner object this boundary protects), [ADR-0020](ADR-0020-owner-bot-capability-grants.md)
(Rule of Two and approvals), [ADR-0029](ADR-0029-local-frontend-client-contract.md) (the
client contract that gains auth routes), [ADR-0043](ADR-0043-tenant-isolation-control-plane-and-per-account-data.md)
(how accounts are isolated).

## Owner decision

The owner reviewed this ADR and [ADR-0043](ADR-0043-tenant-isolation-control-plane-and-per-account-data.md)
on 2026-12-07 and **accepted both**, with four answers that bound the accepted
text:

1. **TLS terminates upstream.** The deployment runs behind a proper reverse
   proxy, a cloud deployment or a WAF, and that layer terminates TLS. The app
   trusts the configured upstream. Built-in TLS and ACME are not part of this
   line.
2. **Admin-created accounts only, for now.** There is no self-registration route
   and no signup UI in v1; open registration is a later decision.
3. **Limits are narrow.** An app-imposed limit applies only to admin-provided
   global models that the admin grants to other accounts. A BYO provider has no
   app-imposed limit. Storage bytes per account and the number of coding
   workspaces (per-user VMs) are admin-settable. There is no app-level
   concurrency quota.
4. **No email.** No delivery, no verification mail, no self-service reset. An
   admin reset sets a temporary password and forces a change at next login.

These are owner decisions, not plan suggestions. Where an answer changed a
decision, that decision is marked *amended at acceptance*; the rest of the text
stands as written.

## Context

EggUI is a loopback-only, single-owner application by design. The listener
refuses a non-loopback bind (`crates/eggui-server/src/main.rs:22241-22242`), every
request must carry the exact Host authority, state-changing requests must carry
the matching Origin, and there is no CORS. Those controls are sound for one
owner on one machine and useless for a remote server: a public listener with no
authentication is an open database.

The owner now wants a daemon-run stack on a remote server, simple enough for a
single person to self-host and robust enough to offer publicly. That requires a
real account boundary. The owner has specified the first-run experience: an
`admin` account with password `admin`, a forced password change, an admin tab
that adds users, moves them between admin and user roles, and optionally creates
custom roles; every account remains BYO-model, while an admin may add global
providers and allow other accounts to use them.

Prompt-injection risk is not the driver here; the existing capability grants
and Rule of Two already cover [C] actions. The driver is the network boundary:
who is allowed to speak to this process at all.

## Decision

1. **An account is the authentication and ownership boundary.** One account has
   one username, one password hash, one role, one lifecycle state
   (`active`/`disabled`) and one data root. Usernames are unique and
   1–64 characters. An account is not a team; organisation accounts are a later
   decision. There is no self-registration route: an administrator creates every
   account (owner answer, 2026-12-07).
2. **First run creates exactly one administrator.** When the control database
   has no accounts, startup creates `admin` with password `admin` and
   `must_change_password = 1`. The default is a bootstrap credential, not a
   supported deployment: a non-loopback listener is refused until the password
   is no longer the default, and the only routes available to a forced-change
   session are the change screen, logout and health.
3. **Passwords are Argon2id hashes.** Minimum 12 characters after the forced
   change; the new password must differ from `admin`; no password is ever
   logged, returned or exported. An admin reset writes a temporary password and
   sets `must_change_password = 1`; there is no email delivery in this line
   (owner answer, 2026-12-07): the administrator hands the temporary password
   over out of band, there is no verification mail and no self-service
   recovery, and the reset forces a change at the next login.
4. **Sessions are opaque, server-side and revocable.** A 256-bit random token is
   sent in an `HttpOnly`, `SameSite=Lax`, `Path=/` cookie; `Secure` is set
   whenever the public URL is HTTPS. Only a SHA-256 hash is stored. Absolute
   lifetime 30 days, idle lifetime 7 days, at most ten live sessions per
   account. The token rotates on login, on password change and on role change.
   No JWT and no client-readable session state.
5. **Default deny at the router.** Every `/api/v1` route except health, login and
   the forced-change endpoints requires a valid session. Missing, expired,
   revoked or disabled-account sessions return a stable `unauthenticated`
   error. Admin routes live under `/api/v1/admin` and require an explicit
   permission; a route without a declared permission is a startup error.
6. **CSRF stays same-origin.** The existing exact Host and Origin checks remain;
   `SameSite=Lax` and JSON-only request bodies stay. A public deployment sets an
   explicit allowed-origin list from the configured public URL. There is no
   CORS and no cross-origin cookie.
7. **Roles are permission bundles, checked on the server.** Builtins are
   `admin` (all permissions) and `user` (all content permissions, no
   administration). Custom roles are named permission sets; unknown permissions
   fail closed. Permissions are resolved per request, so a role change or
   disable takes effect on the next request without waiting for expiry.
8. **Administration is a control-plane surface.** The admin tab at `#/admin`
   lists accounts and roles, creates and disables accounts, assigns roles,
   resets passwords, lists and revokes sessions, manages global providers and
   reads the audit. It never reads another account's conversations, memory,
   files or provider secrets. Operator-level filesystem access is out of scope.
9. **Providers remain BYO per account; global providers are an admin grant.**
   Each account keeps its own `providers.toml`. An admin may register a global
   provider in a private server file and grant its use to specific accounts or
   roles. A model call to a global provider is refused when the grant, the
   account state or the provider state no longer allows it. Keys never leave
   the server.
10. **TLS terminates upstream; the app trusts the configured proxy.**
    *Amended at acceptance (owner answer, 2026-12-07).* This line ships no TLS
    listener, no certificate handling and no ACME: a reverse proxy, a cloud
    deployment or a WAF terminates TLS and forwards to the app over loopback or
    a private network. A non-loopback bind requires `--public-url https://…` and
    `--trust-proxy`; plain HTTP on a public interface is refused at startup.
    `Secure` cookies, HSTS and the CSP origin follow from the declared public
    URL. `X-Forwarded-Proto`, `X-Forwarded-Host` and `X-Forwarded-For` are
    honoured only when the peer is the configured proxy; a header from any other
    peer is ignored. Built-in TLS is a separate later decision, not a v1
    feature.
11. **Every security-relevant action is audited.** Login success and failure,
    logout, password change and reset, account create/disable, role change,
    session revoke, provider create/grant/revoke, and server settings writes are
    appended to an owner-visible audit with actor, action, target, result, time
    and source address. Content is never copied into the audit.
12. **The client contract changes explicitly.** Auth and admin routes are added
    to the ADR-0029 schema and the generated TypeScript client. All 55 Playwright
    specs gain one bootstrap login helper; no spec bypasses authentication.

## Consequences

- The single-owner experience remains: after the forced change, the account
  behaves exactly like today's owner, with the same routes and data.
- A remote deployment is safe only when authentication, upstream TLS and the
  origin allowlist are all configured; the startup checks fail closed.
- The admin tab is a second product surface with its own review burden. It is
  deliberately read-only toward other accounts' content.
- The test harness grows a login bootstrap and the schema snapshot grows auth
  routes. Existing route-count assertions change.
- A forgotten admin password has no self-service recovery in v1; recovery is a
  local CLI action on the server.

## Alternatives considered

1. **No authentication, rely on the reverse proxy.** Rejected: the app would be
   safe only by deployment accident, and a proxy misconfiguration exposes every
   route.
2. **HTTP Basic auth.** Rejected: no logout, no session revocation, no roles, no
   forced change, and credentials on every request.
3. **OIDC/SSO from the start.** Rejected for v1: it adds an external identity
   dependency to the simplest self-hosted case. The account model leaves room
   for an OIDC linker later.
4. **JWT sessions.** Rejected: revocation and role changes need a server-side
   record; an opaque token is simpler and fail-closed.
5. **Admin impersonation ("view as user").** Rejected: it destroys the privacy
   invariant the admin console otherwise keeps.
6. **Built-in TLS in v1.** Not chosen (owner answer, 2026-12-07): certificate
   issuance, renewal and storage stay outside the process, and a deployment that
   already terminates TLS is the simpler self-hosted case. A built-in listener
   remains a separate later decision.

## Compatibility

Additive at the data level: a new `control.sqlite3`, no change to the existing
content schema in this ADR. This decision supersedes the loopback-only rule
stated in `architecture/runtime-and-http.md` and `docs/local-operations.md`;
H005 amends both documents. **Acceptance alone changes no behaviour:** the
listener still refuses a non-loopback bind
(`crates/eggui-server/src/main.rs:22241-22242`) until H001 ships authentication
and H005 ships the proxy contract, and that refusal stays the fail-closed
default in the meantime. Behaviour changes for every existing install when H001
lands: the owner must log in and change the default password once. The portable
export and backup formats are unchanged until ADR-0043 defines the account data
root.

## Residual risks

- The default bootstrap credential is visible in documentation. The non-loopback
  refusal and forced change are the mitigations, and the refusal covers only a
  direct non-loopback bind: an owner who proxies the loopback port to the
  internet before changing the password is still exposed.
- TLS, certificates and the outer request path belong to the upstream proxy,
  cloud load balancer or WAF. A proxy that forwards `X-Forwarded-*` from an
  untrusted peer, or that exposes the app port directly, defeats the origin and
  scheme checks; the app can trust only the peer it is configured with.
- Session theft through XSS remains possible if a future UI defect permits
  script injection; CSP, sanitized Markdown and `HttpOnly` bound it but do not
  eliminate it.
- Rate limiting is per account and per address; a distributed credential-stuffing
  attack against a public instance is only slowed, not stopped.
- The admin remains a highly privileged single point of failure. Audit and
  least-privilege custom roles reduce, but do not remove, that concentration.

## Affected subsystems

Runtime and HTTP, client API, web shell and router, settings, providers,
scheduled tasks, bots and agents (owner resolution), local operations, backups
and export.
