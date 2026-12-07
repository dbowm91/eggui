# Hosted daemon and multi-tenant readiness

Status: research note, 2026-12-07. Planning only; no code, schema or route changes.
Baseline `7c58094` plus the uncommitted Integration M019 working tree; every one of those changes is preserved.

Origin: owner direction of 2026-12-07 — the long-term goal is a daemon-run stack
hosted on a remote server, simple enough for one owner to self-host and robust
enough to offer as a public service; one admin account bootstrapped as
`admin`/`admin` with a forced password change, an admin tab for users and roles,
per-account BYO providers, and admin-managed global providers.

This note is the evidence base for [ADR-0042](../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md)
and [ADR-0043](../adrs/ADR-0043-tenant-isolation-control-plane-and-per-account-data.md),
the [hosting roadmap](../subsystems/hosting-roadmap.md), and the five hosting plans.

## 1. The question

What has to change for EggUI to run as a long-lived daemon on a remote server,
serve more than one account, and keep the current single-owner experience
available without a second product? The five close-first items from the
2026-12-07 competitive review are in scope: a remote surface, an always-on
story, a policy UI over capability grants, demonstration capture, and an
owner-facing task queue.

## 2. What exists today: single-tenant by construction

| Assumption | Evidence | Consequence for hosting |
|---|---|---|
| One loopback listener | `crates/eggui-server/src/main.rs:22241-22242` refuses a non-loopback bind; [runtime-and-http](../../architecture/runtime-and-http.md) states the rule; [local operations](../../docs/local-operations.md) line 27 documents it | Remote access is not a configuration change; it is a security boundary change |
| One content database | `main.rs:985` opens `<data_dir>/eggui.sqlite3`; [conversation storage](../../architecture/conversation-storage.md) documents 66 migrations | Every table and query assumes one tenant; 91 `CREATE TABLE` statements across the migrations |
| One provider manager | `main.rs:984` opens `<config_dir>/providers.toml`; keys are 0600 and write-only | No per-account provider store, no admin catalogue, no allowlist |
| One `AppState` | `main.rs:648-703` holds one `store`, `providers`, `attachments`, `plugins`, `mcp`, `coding` | Multi-account is a service-registry change, not a column add |
| One scheduler and one set of workers | `main.rs:1055-1067` spawns memory, scheduled-task, library and coding loops against `state.store`; `memory_worker.rs:46` uses a process-wide `OnceLock` notify | Workers must iterate accounts; a static singleton is a cross-tenant bug |
| Global settings | `app_settings` is a key/value table with one row per key | Settings need an account dimension or a split between server and account settings |
| Global bot and workspace limits | `MAX_NON_RETIRED_BOTS` is global; `DEFAULT_MAIN_AGENT_SLOT_BUDGET` is per root | Limits must become per-account, or one account can exhaust another's capacity |
| No authentication | No auth crate in `Cargo.toml`; no login route among the 226 `.route(` calls in `main.rs` | There is no session, role, audit or password concept to extend |
| Same-origin only | Exact Host and Origin checks, no CORS, `frame-ancestors 'none'`, CSP built at startup | A public deployment needs an explicit origin allowlist and a proxy trust rule |
| One data directory | Attachments, coding workspaces, library and portable export all live under the data dir | Per-account isolation must rebase every path, not only SQLite |
| Tests assume no login | 55 Playwright specs call `page.goto` directly; the e2e harness starts the server with its own config and data dirs | Every spec needs a bootstrap login helper; the mock provider is unaffected |

Scale of the retrofit: 226 routes, 91 tables, 66 migrations, 38.6k store lines,
49.6k server lines and 133 Svelte components. That count is why the isolation
decision matters more than any single feature.

## 3. What the five close-first items need

**Remote surface.** A session-authenticated HTTPS deployment is the smallest
honest version: login, secure cookies, an origin allowlist, device/session
listing and revocation, and a mobile-usable web app. The workspace already has
responsive layout work (Chat M019 and the 2026-12-02 mobile viewport audit), so
the missing piece is authentication and exposure, not a second client. A
messaging bridge is a later, separate decision.

**Always-on daemon.** A supervised process with a data-dir lock, restart-safe
runs (already durable), health/readiness, backups, upgrade and restore
procedures, log redaction, and documented TLS termination at the reverse proxy,
cloud load balancer or WAF. One process per data directory; the scheduler must
not run twice. TLS termination is an ADR-0042 decision, taken on 2026-12-07: the
app ships no TLS listener.

**Policy UI.** The grant and approval executor already exists for MCP
invocation. What is missing is a readable policy surface — allow / ask / block
per capability class — and a permission catalogue the admin console can reuse.
The Rule of Two is not negotiable: `allow` must not become standing approval for
a tainted third-leg action.

**Demonstration capture.** Grok Bot's walkthrough-to-routine feature has no
equivalent. The safe version records an owner-chosen run, extracts bounded
steps and tool evidence, and writes a playbook **draft** that still passes the
existing deterministic admission check. No auto-execution and no new capability.

**Task queue.** Items, groups, verification and artifacts already exist. The gap
is a single owner-facing view with status, assignee, budget, verification and
deliverables. This is a read model and a route, not new storage.

## 4. Isolation options

**A. Shared database with `account_id` on every table.** Every one of the 91
tables, every unique index (bot names, folder names), every FTS table, every
join and every query gains a tenant predicate. The blast radius is the whole
store and the whole route table, and one missed predicate is a cross-tenant
read. Rejected for the first hosted version.

**B. Control plane plus one content database per account (recommended).** A
small `control.sqlite3` holds accounts, sessions, roles, global-provider
metadata, grants, quotas and audit. Each account keeps the existing schema
untouched in `<data_dir>/accounts/<uuid>/eggui.sqlite3`, with its own
attachments, coding workspaces, library and providers file. Isolation is a
directory boundary, not a predicate. Costs: an account runtime registry, lazy
open with an LRU bound, per-account workers and migrations, and backup that
walks accounts.

**C. External Postgres or a hosted control plane.** The right answer at a scale
this repository has not measured. It adds an operational dependency and a
second storage engine. Recorded as a future backend behind the same account
boundary, not planned now.

**D. One process per account.** Strong isolation, heavy memory and scheduler
cost, and awkward admin operations. Deferred; the account boundary in B does not
preclude it.

SQLite's WAL mode and 5-second busy timeout already support multiple connections
to one database; the open question is the number of simultaneously open account
databases and the file-descriptor budget. Plan H002 bounds it (32 open, LRU) and
measures it rather than assuming.

## 5. Threat model for the hosted version

- Internet exposure of a previously loopback-only app: brute force, session
  theft, CSRF, clickjacking, XSS, request smuggling at the proxy boundary.
- The default `admin`/`admin` bootstrap: an attacker who reaches an unchanged
  instance owns it. Mitigation: non-loopback bind is refused until the password
  is changed; login is rate-limited; the forced-change screen is the only route
  available to that session.
- Provider keys: per-account and global secrets must never enter a response,
  export, log, screenshot or another account's file. Global providers are
  referenced by id, with the secret only in a 0600 file.
- Cross-tenant leakage through shared process state: caches, notification
  streams, worker registries, browser profiles, preview grants and the event
  bus. These are the hard bugs; plan H002 names each one.
- Admin privacy: admin routes operate on the control plane only. No route reads
  another account's conversations, memory, files or provider secrets.
- Abuse and cost: per-account run concurrency, token budget and storage quota;
  otherwise one public account can starve the host.

Prompt-injection and SSRF are existing concerns with existing controls (tool
labels, public-host-only fetch, loopback Eggsearch); hosting does not relax
them. It does make credential capture more consequential, which is why browser
credential entry stays out of scope.

## 6. Staged path

| Stage | Work | Depends on | What the owner gets |
|---|---|---|---|
| 0 | ADR-0042, ADR-0043, hosting roadmap, five plans, research note | none | Accepted design (2026-12-07), no behaviour change |
| 1 | H001 accounts, sessions, bootstrap admin, login | ADR-0042 accepted (2026-12-07) | Safe single-account login over today's database |
| 2 | H002 tenant isolation and account provisioning | H001 closed (ADR-0043 accepted 2026-12-07) | Several accounts on one host, each with its own data root |
| 3 | H003 roles, custom permissions, admin console | H002 closed | Admin tab, user creation, role assignment, audit |
| 4 | H004 provider access and quotas | H002 closed | Per-account BYO, admin global providers, a global-model token cap plus storage and VM limits |
| 5 | H005 hosted daemon and remote access | H001 and H002 closed | Documented, supervised deployment behind proxy TLS |

The existing single-owner install is not abandoned: stage 1 protects it with a
login, and stage 2 adopts its database into the bootstrap account without
changing its content.

## 7. Effort and risk

| Plan | Size | Main risk |
|---|---|---|
| H001 | Medium | Touching every route and every e2e spec with a session requirement |
| H002 | Large | `AppState`, workers, caches and paths all become account-scoped; file-descriptor and migration cost |
| H003 | Medium | Permission drift between route table, UI and tool surfaces |
| H004 | Medium | Secret handling and grant enforcement at dispatch |
| H005 | Medium | Proxy trust, origin allowlist and cookie security |
| Bots M029 | Small | Accidentally weakening ADR-0020 |
| Autonomy A014 | Small | Read-model scope across the tree |
| Bots M030 | Medium | Sensitive data captured into a playbook draft |

## 8. Resolved owner decisions (2026-12-07)

The owner reviewed both ADRs and accepted them with four answers, recorded in the
ADRs' "Owner decision" sections:

1. **TLS termination:** upstream. A proper reverse proxy, a cloud deployment or a
   WAF terminates TLS and the app trusts that peer; no built-in TLS or ACME.
2. **Registration:** admin-created accounts only for now; signup is later.
3. **Quotas:** only admin-provided global models granted to other accounts carry
   an app-imposed token limit. BYO providers have none. Storage bytes and the
   number of per-user VMs (coding workspaces) are admin-settable. No concurrency
   quota.
4. **Email:** none. An admin may reset a password, and the reset forces a change
   at next login.

Nothing in this list remains open. A later change to any of them is a new ADR,
not an edit to the accepted text.

## 9. Non-goals for this line

Billing and payments, email delivery, SSO/OIDC/SAML, built-in TLS or ACME,
open self-registration,
admin impersonation, cross-account content search, team or organisation
accounts, a messaging bridge, Windows service units, and a Postgres backend.
Each is named in the roadmap as a later decision, not silently assumed.
