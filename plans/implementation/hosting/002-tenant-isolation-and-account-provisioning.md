# H002 — Tenant isolation and account provisioning

Status: **blocked on H001 closure** (2026-12-07). ADR-0043 was accepted by owner
decision, so the ADR gate is cleared; the hard dependency on H001 remains. Planning only; no schema, route or web change is implemented. Baseline
`7c58094` plus the uncommitted Integration M019 tree; preserve it.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: [ADR-0043](../../adrs/ADR-0043-tenant-isolation-control-plane-and-per-account-data.md)
(accepted 2026-12-07), [ADR-0042](../../adrs/ADR-0042-remote-exposure-accounts-and-sessions.md)
(accepted 2026-12-07).
Research: [2026-12-07 hosted readiness](../../research/2026-12-07-hosted-daemon-and-multi-tenant-readiness.md).

Primary class: storage and process isolation.

## 1. Objective

Make the server hold more than one account without rewriting 91 tables. The
control plane gains account rows with a data root; each account gets the
existing content schema, provider file and content directories under
`accounts/<uuid>/`; the single `AppState` content services become an
`AccountRuntime` registry; workers iterate accounts; and an existing
single-owner install is adopted by copy with verification and a rollback. A
minimal `#/admin` users surface creates, disables and lists accounts with the
builtin `admin`/`user` role.

## 2. Readiness and dependencies

- **Hard:** H001 closed (session and `AccountContext`). ADR-0043 is accepted
  (2026-12-07), so H001 is the only remaining blocker.
- **Interface:** `Store::open`, `ProviderManager::open`, `AttachmentStore`
  construction; the four worker spawn sites; the `AppState` field list.
- **Operational:** a measured file-descriptor and open-database bound before a
  public deployment; the browser gate for the minimal admin surface.

## 3. Inspected current-state evidence

- `AppState` (`crates/eggui-server/src/main.rs:648-703`) holds one `store`,
  `providers`, `attachments`, `plugins`, `mcp` and `coding` supervisor. Every
  handler reaches those fields directly.
- Startup opens one provider manager and one store
  (`main.rs:984-985`). `Store::open` runs 66 migrations and WAL settings.
- Four loops spawn against the single store (`main.rs:1055-1067`):
  `memory_worker::spawn`, `memory_worker::spawn_maintenance`,
  `scheduled_tasks::spawn`, `library::spawn`, `coding::spawn_maintenance`.
- `crates/eggui-server/src/memory_worker.rs:46` holds a process-wide
  `OnceLock<Arc<Notify>>`, so a second account would share one notification
  channel.
- The bot cap is global (`MAX_NON_RETIRED_BOTS`), while
  `DEFAULT_MAIN_AGENT_SLOT_BUDGET = 20` is per root. A public host needs the cap
  per account.
- Attachments, coding workspaces, library assets and exports are resolved under
  the single data directory; there is no per-account root.
- The router has 226 `.route(` calls, none of which carries an account id. The
  client never sends one.
- 55 Playwright specs assume one data directory and no account switching.

## 4. Invariants and non-goals

- No route, query parameter or body carries an account id for content access.
  The account comes from the session, always.
- An account's data root is the only place its content can be read; one
  `AccountPaths` type builds every path. No handler joins `data_dir` directly.
- Admin routes use the control plane. They never open another account's content
  database to read it.
- A closed runtime reopens from disk; an in-flight run is never silently
  closed under the LRU bound.
- Adoption copies; it never moves or deletes the legacy data.
- One process owns one data directory, enforced by a lock file.
- **Non-goals:** custom roles, audit, global providers, quotas, TLS, remote
  bind, mobile work, a messaging bridge. Those are H003–H005.

## 5. Expected changes

**Control schema 2:** add `accounts.data_root TEXT NOT NULL UNIQUE` and
`accounts.disabled_at_ms INTEGER`; record the adopted root in
`server_settings`. Builtin roles stay a text column until H003.

**Data layout:**

```text
<data_dir>/
  control.sqlite3                 0600
  server.lock                     one process per data dir
  accounts/<uuid>/
    eggui.sqlite3                 the existing schema, unchanged
    providers.toml                per-account BYO, 0600
    attachments/  coding/  library/  space/  exports/
```

**`AccountPaths`:** one type resolves every path from an account root and
refuses to escape it. The legacy root is a valid value only for the adopted
account until the copy completes.

**`AccountRuntime`:** `{ store, providers, attachments, plugins, mcp, coding,
paths }` per account, built lazily and held in a registry bounded at 32 open
runtimes with an LRU. A runtime with an active run is pinned; eviction waits for
the run to settle. A failed open returns `account_unavailable` and leaves the
rest of the host serving.

**`AppState` split:** process services (listener, control plane, CSP, Eggsearch
client and readiness, global notifies, preview registry, browser manager) stay
shared; content services move to the account runtime. The middleware inserts
`AccountContext { account_id, role, runtime }` into request extensions.

**Workers:** a shared `accounts_to_service()` enumerator feeds the memory,
scheduled-task, library and coding loops. Each tick visits accounts round-robin,
bounds per-account work, and skips a disabled account's new work without
starving the others. The static `OnceLock` in `memory_worker` is replaced by an
account-scoped handle.

**Caches and leases:** worker registry, event notify, question map, coding
result and document part maps, browser profile, preview grants and plugin/MCP
state are either keyed by `(account_id, id)` or carry an account tag checked at
use. The plan requires one leak test per shared component, not only per route.

**Provisioning:** `GET/POST /api/v1/admin/accounts`, `PATCH /api/v1/admin/accounts/{id}`
(state, role `admin`|`user`, password reset), each requiring the `admin` role.
Creating an account creates its data root and opens the content database once to
run migrations, then closes it. Disabling revokes sessions and cancels the
account's in-flight runs; the transcript is preserved.

**Minimal `#/admin`:** a Users tab listing username, role, state and last
login, with create, disable/enable and role change. No custom roles, audit or
provider UI yet.

**Backup, restore and doctor:** `eggui backup` archives `control.sqlite3` and
every account root; restore requires a stopped server; `doctor` reports the
control schema, account count, per-account schema versions, open-runtime bound
and any account that failed to open. Portable export stays per account, format
11.

## 6. Work packages

1. **Control schema 2 and account rows.** Migration, data-root allocation, the
   adopted-root marker, and a unit test that a control database newer than the
   binary is refused.
2. **`AccountPaths` and the directory layout.** Path resolution, escape guard,
   0700/0600 creation, and tests for traversal, symlinks and a missing root.
3. **`AccountRuntime` and the registry.** Lazy open, 32-runtime LRU, pinning an
   active runtime, reopen after close, and a measurement of open time and file
   descriptors on this host.
4. **`AppState` split and handler resolution.** Every handler takes its content
   services from `AccountContext`; a test enumerates routes and fails if one
   reaches a process-level store.
5. **Workers and scheduler.** Multi-account iteration, fairness, the
   `OnceLock` replacement, per-account bot and workspace caps, and a two-account
   scheduling test.
6. **Shared-state scoping.** One leak test per shared component named in §5;
   browser profiles and preview grants get account tags or per-account stores.
7. **Adoption.** A one-time copy of `eggui.sqlite3`, `providers.toml`, attachments,
   coding, library and space into the bootstrap account root; row and file counts
   compared; the original left untouched; a failed check stops startup and
   names the mismatch; a rollback script is documented.
8. **Provisioning API and minimal admin UI.** The three admin route patterns, role
   `admin`/`user`, disable semantics, the Users tab, and the client contract
   additions.
9. **Backup, restore, doctor and docs.** Multi-account archive, stopped-server
   restore, doctor output, and the architecture/local-operations updates.

## 7. Crash, cancel and concurrency semantics

Account creation is a transaction: the directory is created first, the control
row second, and an orphan directory is cleaned on the next startup. A crash
between them leaves either no account or a directory `doctor` can reclaim.
Disabling an account commits the state change, revokes sessions, then cancels
in-flight runs through the existing terminal cancel path; a run that has already
settled is left as evidence. The LRU never evicts a runtime whose run is active;
under load the bound is soft and `doctor` reports the overage. Two processes
pointed at one data directory are refused by `server.lock`. A failed per-account
migration marks that account `account_unavailable` and never blocks another.

## 8. Migration and compatibility

The content schema does not change. The control schema adds columns with
defaults. An existing install is adopted by copy on first start after H002;
until the copy verifies, the legacy root serves the bootstrap account. The
original files remain as a rollback and are excluded from the normal backup
once adoption is verified. A binary without H002 cannot read a control database
v2; `doctor` refuses rather than opening content without identity.

## 9. Tests and verification

Focused: control migration; path guard; runtime registry; two-account isolation;
worker fairness; cache leak matrix; adoption verification and rollback; disable
semantics; backup/restore. Browser: the minimal `#/admin` users flow and a
second account seeing an empty workspace. Security: a cross-tenant probe for
conversations, messages, memory, attachments, coding files, library assets,
bots, agents, settings, providers and SSE streams.

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store -- --test-threads=4 account
cargo test -p eggui-server --bin eggui -- --test-threads=4 account
cargo test -p eggui-server --bin eggui -- --test-threads=4 adoption
export PATH=/opt/homebrew/opt/node@22/bin:\$PATH
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npm --prefix web run test:e2e
```

## 10. Acceptance

1. Two accounts exist on one host, each with its own `eggui.sqlite3` and
   directories, and neither can read the other's conversations, messages,
   memory, attachments, coding files, library, bots or agents through any route.
2. The admin API lists accounts and control-plane fields only; it cannot read a
   content row.
3. The adoption copy reproduces the legacy row and file counts, the original
   remains, and rollback restores the single-root behavior.
4. Memory, scheduled-task, library and coding workers serve both accounts
   without one starving the other; the static notify is gone.
5. A disabled account's sessions fail and its in-flight runs settle cancelled;
   its transcript survives.
6. The registry opens and closes runtimes under the 32 bound; `doctor` reports
   the measured descriptors and any overage.
7. A restart reopens both accounts; a failed account migration leaves the other
   serving.
8. Backup includes the control database and both roots; restore on a stopped
   server returns both accounts.
9. All gates pass, including the 55-spec browser suite through the login helper.

## 11. Stop conditions

Stop and re-scope if: any route or shared component can read across accounts;
any handler still reaches a process-level content store; the path guard can be
escaped; adoption verification cannot prove counts; the 32-runtime bound cannot
be measured within the host's descriptor limit; or the browser suite needs a
tenant bypass instead of a second login.

## 12. Closure evidence and handoff

The closure record must name the control schema version, the account count, the
leak matrix, the adoption counts, the measured open bound, the worker fairness
result and the full gate output. It must state that custom roles, audit, global
providers and remote bind are not delivered. H003 needs `role_id`; H004 needs
per-account provider paths and quota hooks; H005 needs the data-dir lock and the
control-plane startup checks.
