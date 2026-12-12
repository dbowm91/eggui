# H011 — Shared control plane and distributed limits

Status: **blocked on H009 closure** (2026-12-12). ADR-0046 was accepted by owner
decision, so the storage decision is made, but this plan's second hard dependency, H009
closed unconditionally, is not met
([closure record](../../closure/hosting/009-status.md)). Planning only; no code, schema
or deployment change is implemented. Baseline `a8d7a8d`.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: a new ADR is required because this plan makes the control database an
external hard dependency and moves authentication state into it. ADR-0042 and
ADR-0043 are unchanged: TLS still terminates upstream, accounts are still
administrator-created, and provider secrets still never enter the control plane.
Research: [2026-12-11 multi-tenant capacity](../../research/2026-12-11-multi-tenant-capacity-and-scaling.md).

Primary class: control-plane storage and distributed state.

## 1. Objective

Give every node one authoritative control plane. Move accounts, roles, permissions,
sessions, grants, audit, quotas and usage from a per-host SQLite file to Postgres, add
a short-lived session cache with a revocation epoch, and replace the process-local
rate limiter and SSE permit counter with shared token buckets and leases. After this
plan, a second node can authenticate the same account, honor the same revocation and
enforce the same limits.

## 2. Readiness and dependencies

- **Hard:** an accepted ADR for control storage (ADR-0046); H009 closed (control schema
  5 shape).
- **Soft:** H006 metrics; H010 headers.
- **Blocks:** H012 (placement), H013 (worker fleet), H014 (object storage), H015
  (content HA).
- **Operational:** a Postgres instance with a backup policy; a maintenance window for
  the cutover; a rollback window.

## 3. Inspected current-state evidence

- `ControlStore` holds only a path (`eggui-control/src/lib.rs:120-141`); every call
  opens a connection (`:603`). It is one SQLite file per host.
- Control schema is version 4 with migrations `0001_control.sql` to `0004_control.sql`
  and `CONTROL_SCHEMA_VERSION = 4` (`eggui-control/src/lib.rs:20`).
- Sessions are opaque rows, touched at most once a minute
  (`auth.rs:55-57`); login is limited in memory per username and address
  (`auth.rs:43-46`).
- API and SSE limits are in-process maps that reset on restart, as their module doc
  states (`rate_limit.rs:1-9`): 600 requests/minute, burst 600, 8 SSE streams per
  account, 4,096 tracked keys.
- Quota claims and daily token budgets are control-plane rows (H004), but the
  enforcement path assumes one process can see them.
- `readyz` reports control schema and account count only (`main.rs:6910-6938`).
- The hosting roadmap's own risk list names cross-tenant leaks through shared process
  state and SQLite pressure at 32 open databases; neither is solvable per-host.

## 4. Invariants and non-goals

- **Default-deny unchanged.** A route without a declared permission is still a startup
  error, and a request without a live session is still refused.
- **One authority.** After cutover, Postgres is the only writable control store. A
  node never writes control state to a local file.
- **Revocation is bounded.** A revoked session is refused everywhere within 30 seconds;
  an administrator sees that bound stated in the UI and the docs.
- **Secrets stay out.** Provider keys, global-provider secrets and the session cookie
  signing material never enter Postgres; they stay in the files and environment the
  hosting doc already defines.
- **Audit is preserved.** Every control write that is audited today is audited after
  the move, with the same actor and outcome.
- **Fail closed for identity, fail open for telemetry.** If the control plane is
  unreachable, new logins fail closed, existing sessions continue from the cache until
  it expires, and metrics lose labels rather than inventing them.
- **Non-goals:** content data in Postgres (H015), a Redis cluster, billing, OIDC,
  self-registration, and multi-region.

## 5. Expected changes

**Backend.** `ControlStore` becomes an enum over a SQLite backend (unchanged) and a
Postgres backend. Query statements move behind the backend interface; the contract
(accounts, roles, permissions, sessions, grants, audit, quotas, usage) is one test
suite run against both. Candidate client: `sqlx` or `tokio-postgres` with a pool. The plan fixes no
version, feature list or MSRV until the ADR verifies the published crate surface
against the workspace toolchain (planning process §6).

**Control schema 6.** Port migrations 0001–0005, then add:
`text
session_epoch(id INTEGER PRIMARY KEY CHECK (id = 1), epoch INTEGER NOT NULL)
stream_leases(account_id TEXT PRIMARY KEY, node_id TEXT NOT NULL,
  count INTEGER NOT NULL, expires_at_ms INTEGER NOT NULL)
rate_buckets(key TEXT PRIMARY KEY, window_start_ms INTEGER NOT NULL,
  tokens INTEGER NOT NULL, updated_at_ms INTEGER NOT NULL)
`

**Sessions.** Resolve a token through a local LRU (30-second TTL, bounded 4,096
entries). Every node reads `session_epoch` at most every five seconds; a bump on
revocation invalidates the cache. This is what makes the 30-second bound true rather
than aspirational.

**Limits.** API rate limits become a conditional Postgres upsert per key per window;
SSE permits become a lease with a 15-second heartbeat and a 30-second expiry. The
existing settings (requests/minute, burst, streams per account) keep their names,
defaults and bounds.

**Quotas.** The daily token budget becomes one atomic `UPDATE ... RETURNING` per
provider request; the storage quota stays measured by the node that owns the account
and is reported to the control plane, not enforced from a replica.

**Cutover.** `eggui control migrate --to postgres --dsn ...` runs with the server
stopped: create schema, copy every table in one transaction, verify row counts and a
content hash per table, record the source SQLite file's size and hash, then flip the
configured backend. The SQLite file is retained read-only as the rollback target for
one release.

**Readiness.** `readyz` adds the backend, its round-trip time and the migration
state. A node with no control connection returns 503 with a named code.

**Docs.** `docs/hosting-deployment.md` gains the Postgres requirement, DSN handling,
backup and restore with the database tools, and the rollback window;
`architecture/runtime-and-http.md` records the backend switch.

## 6. Work packages

1. **ADR and configuration.** Accepted ADR; `control_backend`, `control_dsn` and a
   secret-free DSN file with private permissions.
2. **Backend abstraction and parity suite.** One contract suite, two backends; every
   control test runs twice when `EGGUI_TEST_POSTGRES` is set.
3. **Schema 6.** Migrations, epoch, leases, buckets, version constant, upgrade refusal.
4. **Session cache and epoch.** Cache, invalidation, 30-second test.
5. **Distributed limits.** Token buckets, SSE leases, heartbeat and reaping; a
   two-process test that a limit is shared.
6. **Quota atomics.** Daily token claim and storage reporting.
7. **Cutover and rollback.** The migration command, verification, rollback drill and
   docs.
8. **Readiness and doctor.** Backend state, round-trip time, DSN permission check.

## 7. Crash, cancel and concurrency semantics

A node that loses Postgres keeps serving authenticated requests from its session cache
until TTL and refuses new logins; in-flight runs continue because content is local. A
lease is held with a heartbeat; a crashed node's streams expire after 30 seconds and
its accounts are re-placeable only after H012. A cutover is a stopped-server operation:
no request is in flight, so there is no split-brain window. Rollback is the same
operation in reverse, and any writes after cutover are lost by design; the record states
the rollback window and the test proves it.

## 8. Migration and compatibility

The control schema moves from SQLite version 5 to Postgres version 6. A binary without
this plan refuses a Postgres configuration. Content schema, portable export format and
every per-account file are unchanged. The SQLite backend stays available for a
single-host installation, so a small deployment is not forced onto Postgres; the
default remains SQLite until an operator opts in.

## 9. Tests and verification

Focused: contract suite on both backends; cache revocation within 30 seconds; a shared
rate limit observed by two processes; SSE lease expiry; quota atomicity under
concurrency; cutover and rollback on a fixture with 10 accounts. Broad: the whole
authentication, admin and quota suites. Integration: a real Postgres when
`EGGUI_TEST_POSTGRES` is set; otherwise the suite skips and the closure records that
it skipped.

`@sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-control -- --test-threads=4
cargo test -p eggui-server --bin eggui -- --test-threads=4 auth
cargo test -p eggui-server --bin eggui -- --test-threads=4 rate_limit
EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control -- --test-threads=1
`@

## 10. Acceptance

1. Both backends pass the same control contract suite; with the variable set, the
   Postgres run is green and recorded.
2. A session revoked on one process is refused by a second process within 30 seconds.
3. A rate limit set to a low value is shared by two processes; neither exceeds it.
4. An SSE lease held by a killed process expires and is reusable within 30 seconds.
5. Cutover on a 10-account fixture preserves every account, role, session, grant,
   audit row and quota; rollback restores the SQLite state.
6. Provider secrets are absent from every Postgres table and every dump.
7. `readyz` reports the backend and round-trip time; an unreachable backend returns
   503 with a named code.
8. The SQLite single-host path still works unchanged.

## 11. Stop conditions

Stop and re-scope if: the contract suite cannot pass on both backends without changing
session semantics; any provider secret reaches Postgres; the revocation bound cannot be
met without a per-request read; cutover cannot be verified by count and hash; or the
operator cannot roll back within the stated window.

## 12. Closure evidence and handoff

The closure record names the ADR, the backend, schema 6, the contract-suite output on
both backends, the revocation and shared-limit tests, the cutover and rollback evidence,
the DSN handling and the full gate output. It states whether a real Postgres ran.
H012 depends on sessions and placement in this backend; H013 depends on the work queue;
H014 depends on per-account storage metadata.
