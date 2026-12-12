# H011 — implementation status: the Postgres backend lands, the milestone stays open

Status: **in progress**, 2026-12-12. This is not a closure record. Two of the
plan's eight work packages are implemented and verified, and six are not, so
[H011](../../implementation/hosting/011-shared-control-plane-and-distributed-limits.md)
stays **ready** in [the registry](../registry.md) rather than becoming closed.
No acceptance item is claimed here that was not measured.

## What landed

**1. The control plane is located from configuration** (`46f04fc`). The control
database cannot hold the setting that names itself, so `ControlConfig` reads
`EGGUI_CONTROL_BACKEND` (sqlite by default, postgres on opt-in), the connection
string from `EGGUI_CONTROL_DSN` or from a DSN file that must be mode 0600, and
the password from `EGGUI_CONTROL_PASSWORD`. A DSN that carries its own password
is refused in both spellings, a DSN file readable by another user is refused, and
a Postgres configuration with no readable DSN is a named error rather than a
fallback to SQLite. `Debug` redacts the password.

**2. Schema 6** (`46f04fc`): the shared session epoch, the SSE stream leases and
the rate-limit buckets. SQLite migrates 5→6 in `0006_control.sql`; Postgres
creates the same shape from `postgres/0006_control.sql`.

**3. The backend seam.** `ControlStore` is now an enum over `SqliteControl` (the
shipped backend, bodies unchanged apart from the name) and `PostgresControl` (new).
Sixty-three contract methods delegate; `open`, `open_sync`, `path`,
`local_root`, `backend` and `schema_version` are the remaining surface. Every
caller is written against the enum and does not know which backend it reached.
`eggui serve` and `eggui migrate --accounts all` open the configured backend.

**4. The Postgres implementation of all sixty-three methods**, in
`postgres/accounts.rs`, `postgres/sessions.rs`, `postgres/schedule.rs`,
`postgres/roles_audit.rs` and `postgres/providers.rs`, each reproducing the
SQLite predicates, ordering, caps, named errors and audit rows. The due-work
claim uses `FOR UPDATE SKIP LOCKED`, so two workers cannot claim one row.

## Evidence

| Check | Result |
|---|---|
| `cargo test -p eggui-control` (SQLite) | **62 passed, 0 failed** |
| `cargo test -p eggui-control` integration | **4 passed** |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib 'postgres::'` | **21 passed, 0 failed** |
| `cargo test -p eggui-server --bin eggui` | **1322 passed, 0 failed, 10 ignored** |
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |

The Postgres half ran against a real server, not a mock: Postgres 17.12 is
installed on this host, and the suite creates one schema per test so the tests
run in parallel and cannot see each other's rows.

## What this does and does not make true

Because every control read and write now goes to the shared database, a session
issued by one node is already accepted by another: the session row is shared, and
a revocation is visible to the next request rather than after a delay. The plan's
30-second revocation bound is therefore not yet *applicable* — it becomes the
honest claim once a node caches sessions, which is the work package below. The
bound is a limit on a cache that does not exist yet; stating "within 30 seconds"
today would understate what the code does.

What is **not** yet true is the other half of the milestone: the installation's
rate limit and SSE cap are still per-process, so two nodes still allow twice the
configured budget. `rate_buckets` and `stream_leases` exist and nothing reads
them. This is the difference between a shared *store* and shared *limits*.

## Not implemented yet

- **Work package 4 — session cache and epoch.** No node caches a session, so
  `session_epoch` has no reader. Until it does, the revocation bound is not
  claimed.
- **Work package 5 — distributed limits.** `rate_limit.rs` is still process
  memory; the SSE permit is still a counter, not a lease with a heartbeat.
- **Work package 6 — quota atomics.** The daily token budget is not yet one
  atomic `UPDATE ... RETURNING`.
- **Work package 7 — cutover and rollback.** `eggui control migrate --to
  postgres` does not exist, so no installation can move from SQLite to Postgres
  with a verified copy and a rollback window.
- **Work package 8 — readiness and doctor.** `readyz` still reports the control
  schema and the account count; it does not report the backend, its round-trip
  time or the DSN permission state.
- **Docs.** `docs/hosting-deployment.md` has no Postgres section yet, because
  documenting a shared database before the cutover command would describe a
  migration an operator cannot run.

## Divergences from the plan

1. **A Postgres baseline, not a port of migrations 0001–0005.** A Postgres
   control plane is only ever created at the version this binary supports: there
   is no earlier Postgres installation to upgrade, and the cutover will copy rows
   into a database that already has the final shape. Porting the history would
   ship five statements that only ever run in a test.
2. **`sqlx` 0.8.6, not 0.9.1.** 0.9.1 declares `rust-version = "1.94.0"` and this
   workspace pins 1.89.0; 0.8.6 declares no `rust-version` and compiles here.
   Both facts were read from the cached crate manifests, and the choice was made
   on them — this is the plan's `5 toolchain check, not a preference.
3. **`accounts_to_service_among` uses `id = ANY($1)`** rather than the SQLite
   dynamic `?N` placeholder list.
4. **The provider journal and lock helpers now take the data directory.** They
   took the control *file* path and derived its parent, which has no meaning on
   a backend with no file; `ControlStore::local_root` is the data directory on
   both backends.
5. **The backend is configuration, not a control setting.** The plan lists
   `control_backend` and `control_dsn` among the settings; they cannot live in
   the database whose location they determine.
6. **Schema 6 carries only the epoch, the leases and the buckets.** ADR-0046
   decision 5 also mentions the node registry, but [H012](../../implementation/hosting/012-account-placement-routing-and-node-lifecycle.md)
   `5 assigns `nodes`, `account_placement` and `account_move` to schema 7. The
   later, more specific statement wins; the ADR's sentence is a summary, not a
   schema assignment.

## A caveat about the contract suite

The SQLite suite runs **through** the enum, so both backends are exercised
through one contract type, but the Postgres half is twenty-one focused tests
(one or more per method group) rather than every SQLite test body re-run on
Postgres. Acceptance item 1 says "both backends pass the same control contract
suite"; that is the work of a dedicated parity fixture, and until it exists this
status file says *partly* met rather than met.

## A wart in the test fixture

The Postgres fixture creates one schema per test and drops it from a `Drop`
guard. A short-lived test process can exit before the spawned cleanup runs, so a
run leaves its own schemas behind; the next run prunes any schema older than five
minutes, which is well above one test and well below the gap between two runs.
The window is deliberate: a shorter one could drop a schema a concurrent run is
still using. It is recorded because a test database that accumulates residue
between runs is a fact an operator should not have to discover.

## Environment

The owner approved installing Postgres 17 and MinIO on 2026-12-12, because three
of these milestones gate on a real backend and a skipped integration half closes
nothing. Postgres 17.12 runs on port 5432 with the database `eggui_test`; MinIO
answers its readiness probe on port 9000 and is not yet used (H014). Neither is a
deployment decision; both are test infrastructure on one workstation.
