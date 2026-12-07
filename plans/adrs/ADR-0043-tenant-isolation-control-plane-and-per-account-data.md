# ADR-0043 — Tenant isolation: a control plane and one content database per account

Status: **accepted** by owner decision, 2026-12-07. Decision 9 was amended at
acceptance to the owner's narrow quota model. Planning only; no code or schema
change — H002 implements this ADR after H001 closes.
Baseline `7c58094` plus the uncommitted Integration M019 working tree; every one of those changes is preserved.

Related: [ADR-0042](ADR-0042-remote-exposure-accounts-and-sessions.md) (the
account boundary), [ADR-0001](ADR-0001-local-first-rust-server-and-compiled-web-ui.md),
[runtime and HTTP](../../architecture/runtime-and-http.md), [conversation storage](../../architecture/conversation-storage.md).

## Owner decision

The owner accepted this ADR and
[ADR-0042](ADR-0042-remote-exposure-accounts-and-sessions.md) on 2026-12-07. The
isolation model — a control plane plus one content database per account — stands
as written. One decision changed: **quotas are narrow** (the quota answer). An
app-imposed limit applies only to admin-provided global models granted to other
accounts; a BYO provider has no app-imposed limit; storage bytes and the number
of coding workspaces are admin-settable; there is no app-level concurrency
quota. Decision 9 is amended accordingly below.

## Context

The content database has 66 migrations and 91 tables. The server has 226 routes
and one `AppState` holding one `store`, one `providers` manager and one
`attachments` store (`crates/eggui-server/src/main.rs:648-703`). Four background
loops spawn against that single store (`main.rs:1055-1067`), and
`memory_worker.rs:46` keeps a process-wide `OnceLock` notification channel.

Adding accounts by putting `account_id` on every table would touch every query,
every unique index (bot names, folder names), every FTS table and every route
handler. One missed predicate is a cross-tenant read, and the existing test
suite would not necessarily catch it. The alternative is to make the existing
schema the tenant boundary itself.

SQLite is already the right shape for that: one database file per account, WAL
mode, `synchronous=FULL`, a five-second busy timeout, and the same migration
inventory run at open. The question is not whether SQLite can hold many small
databases; it is how many may be open at once and how the process routes work.

## Decision

1. **A control plane database holds identity, not content.**
   `<data_dir>/control.sqlite3` contains `accounts`, `sessions`, `roles`,
   `role_permissions`, `global_providers`, `provider_grants`,
   `account_quotas`, `server_settings` and `audit_log`. It never contains
   conversations, messages, memory, attachments or provider secrets.
2. **Each account owns a data root.**
   `<data_dir>/accounts/<account-uuid>/` contains `eggui.sqlite3`,
   `providers.toml`, and the account's attachments, coding workspaces, library,
   space files and exports. The existing content schema is unchanged. Paths are
   resolved through one `AccountPaths` type; no handler builds a path from the
   data dir directly.
3. **An account runtime registry replaces the single `AppState` services.**
   Process-wide services (listener, control plane, CSP, notifies) stay in
   `AppState`; content services (`Store`, `ProviderManager`,
   `AttachmentStore`, plugins, MCP host, coding supervisor) move to
   `AccountRuntime`, resolved by account id from a registry. The registry opens
   lazily, keeps at most 32 content databases open, and closes the least
   recently used after the bound. A closed runtime reopens from disk.
4. **No handler accepts an account id from the client.** The middleware resolves
   the session to an account and inserts an `AccountContext`; every handler
   reads the account from that context. Admin routes use the control plane and
   never take a target account id for content reads. Account ids appear in
   replies only for the acting account.
5. **Workers iterate accounts, not the process.** The memory, scheduled-task,
   library and coding loops enumerate active accounts fairly, hold no static
   store or notify, and bound their per-tick work. The scheduler claims work per
   account; one account's backlog cannot starve another. Ephemeral and
   background wakes still use the existing per-account queues.
6. **Caches and leases are account-scoped or bounded globally.** The worker
   registry, event notify, browser profile, preview grants, question map and
   coding result maps key by account (and, where relevant, by conversation) or
   carry an account tag that is checked at use. A global singleton keyed only by
   id is a defect under this ADR.
7. **Adoption is a copy, not a move.** On first start after H002, an existing
   `eggui.sqlite3` and its sibling directories are copied into the bootstrap
   account's data root, row and file counts are verified, and the original is
   left untouched as a rollback copy. The control plane records which account
   owns the adopted root. A failed verification stops startup and names the
   mismatch.
8. **Portable export stays per account; server backup spans accounts.**
   `eggui backup` archives the control database and every account root. A
   per-account portable export keeps format 11 and its existing exclusions;
   provider secrets never travel. Restore requires a stopped server, as today.
9. **Quotas are per account and deliberately narrow.** *Amended at acceptance
   (owner answer, 2026-12-07).* Three control-plane limits exist: a daily token
   cap that counts only usage of admin-provided global providers, a storage-byte
   limit, and a coding-workspace (per-user VM) count. A BYO provider is never
   counted and never refused by a quota. There is no app-level concurrency
   quota: run concurrency stays the existing technical bound. An absent value
   means no limit, so a single self-hosted account has none until an
   administrator sets one. The bot cap (three non-retired) and the default 20
   agent slots still apply per account, not globally.
10. **Migrations are versioned twice.** The control database has its own
    `user_version`; each content database keeps the existing 66/67… inventory
    and is migrated lazily at open. Startup backs up before a control-plane
    migration and reports the per-account schema distribution in `eggui doctor`.

## Consequences

- The existing content schema, FTS, exports and tests survive almost unchanged;
  the work moves to runtime resolution, paths and workers.
- The server holds a bounded number of SQLite handles instead of one. The
  32-open bound is a starting point and must be measured against file-descriptor
  limits and latency before a public deployment.
- Cross-account features are deliberately absent: no global search, no shared
  library, no admin content browser. Adding one later is a new decision.
- A BYO-only account is unlimited by construction. The only spend the server can
  bound is the administrator's own global keys, so the token cap sits exactly
  there and nowhere else.
- Backup and restore become directory walks; a large deployment needs an
  incremental story that this ADR does not define.
- An account's data can be copied by the server operator outside the API. The
  product invariant is "no admin API reads content", not "the operator cannot".

## Alternatives considered

1. **Shared database with `account_id` columns (rejected).** 91 tables, 226
   routes, unique indexes, FTS and joins; the blast radius and leak risk are far
   larger than the file-per-account cost.
2. **One process per account (deferred).** Strong isolation, but memory, port,
   scheduler and upgrade cost per account; not needed for the first public
   version.
3. **Postgres with a tenant column or schema per tenant (deferred).** A future
   backend behind the same control-plane interface if account count or write
   concurrency outgrows SQLite.
4. **Content database encrypted per account (not chosen).** Key management adds
   a secret the server must hold; file permissions plus OS isolation are the v1
   boundary.

## Compatibility

Behaviour for one account is unchanged after adoption: the same schema, routes,
exports and UI. The data directory gains `control.sqlite3` and
`accounts/<uuid>/`; the legacy paths remain as a rollback copy until the owner
deletes them. A database newer than the binary still prevents startup, per
account.

## Residual risks

- File-descriptor exhaustion or SQLite lock contention under many active
  accounts; the registry bound and per-account busy timeout mitigate, but a
  measurement gate is required.
- A missed account scope in a cache, notify or worker is a cross-tenant leak;
  the plan requires one leak test per shared component, not only a route test.
- Lazy migration means a fleet of databases at different schema versions; a
  failed migration must mark that account unavailable without blocking others.
- Backup size grows with accounts; a public deployment needs retention and
  off-host copy outside this line.
- The control plane is a single SQLite database; losing it loses login, not
  content, but recovery is manual.

## Affected subsystems

Store, server state and workers, providers, attachments, coding, library,
space, bots and agents, settings, local operations, client API, web shell.
