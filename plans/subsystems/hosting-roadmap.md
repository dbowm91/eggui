# Hosting Roadmap

Status: **accepted direction**, 2026-12-07. [ADR-0042](../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md)
and [ADR-0043](../adrs/ADR-0043-tenant-isolation-control-plane-and-per-account-data.md)
are **accepted** by owner decision. H001–H003 are **closed**; H004 and H005 are
**conditionally closed** (2026-12-08) with closure records. The H004 store-suite
load-sensitive p95 guard failed, as it did at the pre-hosting baseline `aa21f0f`;
H005's public-URL browser gate ran and passed over real HTTPS in front of a
local proxy, and the committed systemd unit booted in a Linux guest and was
still active after a real reboot, but the committed launchd unit was never
booted, because this host cannot create the account the plist requires. The
aggregate browser suite is green: [Chat M021](../closure/chat/021-status.md)
corrects, in the product, the owner-message routing defect that 14 of its 15
failures had exposed, and the suite now runs **248 tests: 247 passed, 1 skipped,
0 failed** (16.4m, exit 0). That shared gate no longer precedes this milestone
line; the store suite's p95 guard does, so it is recorded as a known limit rather
than claimed as green.

Baseline `7c58094` plus the uncommitted Integration M019 working tree.

## Owner / invariants

Turn a loopback-only single-owner app into a daemon that one person can
self-host on a server and that can also serve a public installation with several
accounts, without abandoning the current single-owner experience.

- One account is one owner: one username, one password hash, one role, one data
  root, one set of conversations, memory, bots and providers.
- Authentication is default-deny. A route without a declared session and
  permission requirement is a startup error.
- The default `admin`/`admin` credential is a bootstrap, not a deployment:
  a non-loopback listener is refused while the password is still default.
- The admin console never reads another account's content. Audit records
  actions, not transcripts.
- Provider secrets never leave the server and never enter an export, a log, a
  screenshot or another account's file.
- Per-account isolation is a directory boundary, not a predicate that every
  query must remember.
- One process owns one data directory. The scheduler never runs twice.
- Existing single-owner data is adopted by copy, verified, and left intact as a
  rollback until the owner deletes it.
- A public deployment is HTTPS-only, and TLS terminates upstream: a reverse
  proxy, a cloud load balancer or a WAF, never this process. Plain HTTP on a
  non-loopback interface is refused at startup.
- Limits protect the administrator's own keys, not the user's choice: a quota
  applies only to a granted global provider. A BYO provider is never counted or
  refused.

## Milestones

**H001 — The account boundary: bootstrap admin, sessions and login** (security;
ready — ADR-0042 accepted 2026-12-07). Schema: a new `control.sqlite3`, version 1. One
administrator created on first run as `admin`/`admin` with a forced change;
Argon2id hashes; opaque server-side sessions in an `HttpOnly` cookie; login,
logout, me and change-password routes; default-deny middleware over all 226
existing routes; `#/login` and the forced-change screen; a login helper for all
55 Playwright specs; the ADR-0029 schema and generated client change. The
existing content database is untouched and still single-tenant. See
[H001](../implementation/hosting/001-account-boundary-bootstrap-sessions-and-login.md).

**H002 — Tenant isolation and account provisioning** (security and storage;
blocked on H001 closure — ADR-0043 accepted 2026-12-07). Control schema version 2 and the per-account
data root; `AccountPaths`; an `AccountRuntime` registry that replaces the single
`AppState` content services; lazy open with a 32-database bound; multi-account
workers and scheduler; account-scoped caches and leases; a one-time adoption of
the legacy database and directories; a minimal `#/admin` users list that creates
and disables accounts and sets the builtin `admin`/`user` role; server backup,
restore and `doctor` coverage. See
[H002](../implementation/hosting/002-tenant-isolation-and-account-provisioning.md).

**H003 — Roles, custom permissions, audit and the full admin console** (security
and UI; blocked on H002). Control schema version 3. A server-side permission
catalogue, custom roles as named permission sets, per-route permission
declarations, immediate revocation, account password reset, session listing and
revocation, the audit view and the complete `#/admin` surface. See
[H003](../implementation/hosting/003-roles-permissions-audit-and-admin-console.md).

**H004 — Provider access: per-account BYO, global providers and quotas**
(capability; **conditionally closed**, 2026-12-08; control schema version 4, plus the content-store migrations 0068 and 0069 that this plan's §8 does not anticipate).
Delivered per-account `providers.toml`; an admin-managed global provider
catalogue whose secrets live only in a private server file; account and role
grants enforced at dispatch; model-picker labelling; usage attribution; a daily
token cap over granted global-provider use only; and admin-settable storage and
coding-workspace limits. BYO providers stay unlimited. The store-suite
load-sensitive p95 guard failed, as it did at the pre-hosting baseline `aa21f0f`.
A concurrent-upload deadlock that this milestone's storage-quota work
introduced was found by running the gates and fixed, with a regression test. The
aggregate browser suite is green with [Chat M021](../closure/chat/021-status.md):
**248 tests, 247 passed, 1 skipped, 0 failed** (16.4m, exit 0).
Hard: H002 closed. See [H004](../implementation/hosting/004-provider-access-byo-global-and-quotas.md)
and the [closure record](../closure/hosting/004-status.md).

**H005 — Hosted daemon and remote access** (operations; **conditionally
closed**, 2026-12-08; no content-schema change). Delivered non-loopback bind
behind an HTTPS public URL and trusted TLS-terminating proxy; origin and Host
allowlists; secure cookies and HSTS; login and API rate limits; a data-directory
process lock; systemd and launchd units; health and readiness; device-session
management; upgrade, backup and restore documentation; and `eggui doctor`
checks. The public-URL browser gate ran and passed 4/4 over real HTTPS through
an ephemeral tunnel in front of a local proxy, and the committed systemd unit
booted in a Linux guest and was still active after a real reboot with the
installed file byte-identical to the committed one. The committed launchd unit
was never booted, so §10 item 9 is half met. The trusted proxy is the loopback peer, and
the owner confirmed on 2026-12-08 that it stays loopback-only rather than gaining a
non-loopback allowlist, so the proxy and the app are assumed to share a host. The
aggregate browser suite is green with [Chat M021](../closure/chat/021-status.md):
**248 tests, 247 passed, 1 skipped, 0 failed** (16.4m, exit 0).
Hard: H001 and H002 closed. See
[H005](../implementation/hosting/005-hosted-daemon-and-remote-access.md) and the
[closure record](../closure/hosting/005-status.md).

## The close-first items outside this subsystem

The 2026-12-07 competitive review raised five gaps. Three are planned outside
the hosting line and can land on the single-tenant tree:

- **Policy UI over capability grants** —
  [Bots M029](../implementation/bots/029-capability-policy-modes.md): allow /
  ask / block modes over the shipped MCP-invocation grant surface, without
  weakening ADR-0020. Ready.
- **Demonstration capture** —
  [Bots M030](../implementation/bots/030-demonstration-capture.md): an
  owner-chosen run becomes a bounded, redacted playbook **draft** without a
  model call. **Conditionally closed** (2026-12-08; [closure record](../closure/bots/030-status.md)).
  A browser gate captures a completed run as a draft from the bot memory panel
  and shows that the capture never promotes it. Acceptance item 1 is met only
  on the per-step-evidence path; fallback
  tool-call steps carry no evidence and deterministic admission refuses the
  draft. The store suite's p95 guard is still red, for a reason that predates
  this milestone; the aggregate browser suite is green with
  [Chat M021](../closure/chat/021-status.md).
- **Owner task queue** —
  [Autonomy A014](../implementation/autonomy/014-owner-task-queue.md): a
  read-only items view with status, assignee, budget, verification and
  deliverables. Ready.

The other two — the remote surface and the always-on story — are H001/H005 and
H002, because they cannot be honest without authentication and a supervised
process.

## Later decisions, not planned

Billing and metering in currency; email delivery and self-service password
reset; OIDC/SSO; built-in TLS and ACME; open self-registration and verification;
team or organisation accounts; admin impersonation or cross-account content search; a Telegram, Lark
or Feishu messaging bridge; Windows service units; a Postgres backend. Each is a
new ADR when it is wanted.

## Acceptance and risks

The line is accepted only when a fresh install reaches the login screen with the
default credential, forces a change, refuses a non-loopback bind while the
default stands, refuses a public bind without an HTTPS public URL and proxy
trust, and lets an admin create a second account whose data is invisible to the
first. The measured risks are cross-tenant leaks through shared process
state (caches, notifies, browser profiles, preview grants), SQLite file-descriptor
and lock pressure at 32 open databases, lazy migrations across many accounts, and
proxy trust mistakes. Each plan carries its own gate; no gate is satisfied by a
unit test alone for a boundary that a browser can reach.
