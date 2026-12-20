# Persistence 003 — SQLite connection and upgrade safety

Status: **closed** (implemented 2026-12-20). See [closure record](../../closure/persistence/003-status.md).
Corrective pass prompted by the
[2026-12-19 production-readiness and interface review](../../research/2026-12-19-production-readiness-and-interface-review.md).
Persistence M001 and M002 remain closed; this plan corrects the store open/migration order,
connection configuration and per-operation connection churn. No schema change:
`SCHEMA_VERSION` stays 53 and no migration file is added.

Repository baseline: commit `267ff9d` on branch `feat/auto-20261217-5706c8ba`, schema 53,
`MEMORY_RETRIEVAL_VERSION = 4`, v5 default-off.
Source roadmap: [persistence-roadmap](../../subsystems/persistence-roadmap.md).
Applicable ADRs: [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md).
Process: [planning process](../../003-planning-process.md) §2 and §5.

Primary class: persistence safety and efficiency corrective; no schema, export, API or UI change.

## 1. Objective

Guarantee that an older binary refuses a newer database without mutating it, make every store
connection's pragmas explicit and identical, and replace per-operation connection creation with
a bounded reusable connection cache while preserving SQLite durability, WAL concurrency and
transaction semantics. Strengthen upgrade evidence so the refusal path and migration atomicity
are tested against real database bytes rather than error strings alone.

## 2. Readiness and dependencies

HARD: none open.

INTERFACE: `crates/eggui-store/src/lib.rs` owns `initialize`, `open_connection` and
`Store::call`; `crates/eggui-server/src/local_ops.rs` calls the shared preflight from
backup, restore and doctor. [Local Ops 003](../local-ops/003-backup-and-restore-safety.md)
rewrites the backup/restore pipeline in `local_ops.rs`; land Local Ops 003 first or coordinate
the edit order so the preflight call-site changes apply cleanly. [Foundation 002](../foundation/002-runtime-reliability-and-observability.md)
WP3/WP4 consume store reads for health and SSE; they are interface consumers and do not change
the store contract defined here.

SOFT: [Local Ops 002](../local-ops/002-dependency-and-release-hardening.md) upgrades
`rusqlite`/`libsqlite3-sys`; run this plan on the patched base if possible, and re-run the
gate if the dependency update lands afterward.

OPERATIONAL: tests use temporary database copies only. Never open the owner's default data
directory (`~/.local/share/eggui`, schema 66) with this schema-53 binary. The live server uses
`target/live-data` and must remain running untouched during development.

## 3. Inspected evidence and why existing tests missed it

- **The newer-schema guard runs after file-mutating pragmas.** `initialize` opens a
  connection, sets `journal_mode=WAL` and `synchronous=FULL`, and only then reads
  `user_version` and refuses when it is greater than `SCHEMA_VERSION`
  (`crates/eggui-store/src/lib.rs:13632-13640`). WAL mode is persistent in the database file,
  so launching a schema-53 binary against a newer database changes its journal mode before
  returning the refusal error. The newer-schema guards in backup, restore and doctor exist, but
  they are separate checks rather than one shared preflight with an ordering guarantee.
- **Per-connection configuration is implicit in one place and incomplete in another.**
  `open_connection` sets `busy_timeout(5s)`, `foreign_keys=ON`, `secure_delete=ON` and
  registers `strip_widget_fences` (`eggui-store/src/lib.rs:14041-14050`), but does not set
  `synchronous` explicitly; `initialize` sets it only on its own connection. Any behavior
  that depends on SQLite's default synchronous level is therefore incidental.
- **Every operation pays a full connection setup.** `Store::call` spawns a blocking task that
  calls `open_connection(&path)` for each store operation (`eggui-store/src/lib.rs:13481-13494`).
  Hot paths such as the SSE event loop (Foundation 002 WP4) perform repeated reads, so each
  read reopens the file, applies pragmas and registers the scalar function.
- **Why existing tests missed it.** The newer-schema tests assert that opening returns an error,
  not that the refused file was left untouched; none opened a rollback-journal database with
  `user_version = SCHEMA_VERSION + 1`, recorded its bytes/journal mode, and checked them after
  the refusal. Connection tests verified query behavior, not every PRAGMA or connection reuse,
  because there was no pool and no explicit synchronous assertion.

## 4. Invariants and non-goals

- `SCHEMA_VERSION = 53` and the migration list stay unchanged; no migration, export format or
  API change, and no change to M004/v5/memory defaults.
- A database whose `user_version` is greater than `SCHEMA_VERSION` is never written to by
  this binary: no `journal_mode` switch, no schema/data write, no migration and no backup or
  restore mutation. The refusal error remains the existing stable message (typed as today or
  mapped to a typed error without changing HTTP/CLI behavior).
- Keep atomic `IMMEDIATE` migrations, rollback on a failed migration, WAL mode, foreign keys,
  secure delete and busy timeout. Keep the one-writer SQLite model and process lock assumptions.
- Connection reuse must not change transaction visibility, autocommit behavior, statement
  isolation or error classification. A connection that returns from a closure with an open
  transaction, in a failed state, or after a panic is rolled back or discarded, never silently
  reused. Every reused connection still has all required pragmas and the scalar function.
- Non-goals: changing the SQLite crate, switching journal mode or synchronous level, adding a
  connection pool dependency, multi-process writers, an ORM/query-builder, or attachment
  storage changes.

## 5. Expected changes

- **Shared schema preflight:** add a store helper that opens a database without write pragmas
  and reads `user_version` before returning. Modes distinguish create-if-missing (the
  initialize path for a brand-new file) from existing-only (backup, doctor, restore validation).
  The helper checks the newer-schema condition first and returns the refusal before any
  `journal_mode`, `synchronous`, migration or scalar-function setup. Use it in
  `initialize`, backup source checks, restore staged-database checks and doctor. Ensure a
  corrupt/unreadable database also fails before any pragma write.
- **Split open from configure:** separate raw open from connection configuration so `initialize`
  can run preflight first, then configure pragmas only after compatibility is known. The shared
  configure step explicitly sets `synchronous=FULL` (matching the existing initialize intent),
  `busy_timeout`, `foreign_keys=ON`, `secure_delete=ON` and registers
  `strip_widget_fences`. Only `initialize` sets `journal_mode=WAL`, and only after the
  preflight passes.
- **Bounded connection reuse:** give `Store` a small cache of configured connections (bounded
  to a fixed maximum such as 8, acquired inside the existing blocking task). Check out a
  connection or open one, run the operation, roll back any unfinished transaction and return
  it only when healthy; discard and close on error/poison. Keep a path bypass for in-memory or
  test-only stores if any exist. Do not serialize independent reads behind a single connection.
- **Evidence hooks:** add a test-only counter for opened connections and a test-only way to
  observe the pragmas on a checked-out connection. Keep production API unchanged.
- **Documentation:** state in `docs/local-operations.md` that a newer database is refused
  without modification, that upgrading is one-way for older binaries, and that backup before
  upgrade remains the recovery path.

## 6. Ordered work packages

### WP1 — Newer-schema preflight before any mutation

Changes: implement the preflight helper and call it before write pragmas in `initialize` and
before snapshot/validation in backup, restore and doctor; keep existing refusal messages and
mapping; ensure missing and corrupt cases behave correctly.

Acceptance evidence: on a rollback-journal database with `user_version = SCHEMA_VERSION + 1`,
`Store::open`/initialize returns the newer-schema error and the main database file is
byte-identical afterward (or hash-equal), `PRAGMA journal_mode` is still `delete`, and no
`-wal`/`-shm` files are created. A WAL-mode newer database keeps `journal_mode` and
`user_version` unchanged. Current-schema and older-schema databases still initialize/migrate
normally; corrupt files fail before any write; missing backup source still errors without
creating a file.

### WP2 — Explicit, uniform connection configuration

Changes: split raw open and configuration; configure every operational connection with
`synchronous=FULL`, timeout, foreign keys, secure delete and the scalar function; limit
`journal_mode=WAL` to `initialize` after preflight.

Acceptance evidence: a test inspects each pragma on a connection obtained through `Store::call`
and asserts the expected values (including `synchronous=FULL` and `foreign_keys=ON`);
`journal_mode` is WAL on initialized databases and is never set by backup/doctor/read
connections; existing trigger/function behavior using `strip_widget_fences` still passes.

### WP3 — Bounded connection reuse in `Store`

Changes: add the bounded connection cache and checkout/return discipline; discard poisoned or
in-transaction connections; keep the blocking-task boundary and error mapping unchanged.

Acceptance evidence: an instrumented test runs many sequential and concurrent store operations
and shows opened connections are bounded by the cache limit (not one per call); a closure that
returns an error or leaves a transaction open causes rollback or discard with no leaked
connection state; all existing store and server tests pass unchanged; a focused timing note
records the before/after setup cost on a representative read loop. In-memory store behavior is
preserved where used by tests.

### WP4 — Upgrade, migration-atomicity and compatibility evidence

Changes: add tests for refused newer schema, migration failure rollback (using a test-only
failure hook if no existing test covers a mid-migration failure), backup/restore/doctor refusal
of newer databases without mutation, and opening a copy of each relevant older schema fixture
through the current migration path if fixtures are available. Update `docs/local-operations.md`
with the one-way upgrade note.

Acceptance evidence: the refusal/migration tests pass and show byte-level immutability for the
refused file; current and older fixture copies migrate to schema 53 with expected data;
`cargo test -p eggui-store` and `cargo test -p eggui-server` pass; clippy/fmt clean.

## 7. Crash, cancel, error and concurrency semantics

- A crash during migration still rolls back in SQLite's immediate transaction; the preflight
  adds no write before that transaction. A crash or error before preflight returns leaves the
  database untouched.
- Concurrent store calls use separate checked-out connections in WAL mode with the existing busy
  timeout; the cache never hands the same connection to two tasks and never holds a lock across
  await points. A task panic drops its connection rather than returning it; the cache refills
  lazily within its bound.
- Refused newer-schema operations are read-only failures: they leave no WAL sidecars, no
  journal change and no staged restore files. Restore continues to require the exclusive server
  lock via Local Ops 003; backup's attachment barrier remains unchanged.
- If the preflight cannot read `user_version` (corrupt or unreadable file), it returns an
  error and performs no write pragmas; no silent re-initialization is allowed.

## 8. Migration and compatibility

No migration is added and schema 53 is unchanged. The behavior change is protective: older
binaries will refuse a newer database before changing its journal mode instead of mutating it.
Once a database has been upgraded by a newer binary, only that newer binary or a later one
should manage it; the documentation must state this clearly. Backup archives keep their current
manifest/schema checks and format; restore refuses archives whose schema is newer than this
binary. Connection caching is internal and invisible to callers.

## 9. Required tests

- Focused store tests: newer-schema refusal leaves file bytes, journal mode and sidecars
  unchanged; corrupt/unreadable refusal is write-free; pragma inspection shows
  `synchronous=FULL`, timeout, foreign keys and secure delete on used connections; scalar
  function available; cache bound and discard-on-error/panic tests; in-memory bypass unchanged.
- Server/local-ops tests: backup, doctor and restore refuse a newer database/archive before
  mutation; existing Local Ops 003 tests and restore journal recovery still pass; no live data
  directory is used.
- Migration: failed migration leaves prior schema and data intact; older fixture copy migrates
  to schema 53 if fixtures exist; full workspace tests, fmt and strict clippy.
- Performance sanity: representative read loop compares connection-open counts (instrumented)
  and records a before/after timing sample; do not gate on host-specific milliseconds.

## 10. Verification commands

These are **planned commands**, not executed by this review.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store -- --test-threads=1
cargo test -p eggui-server local_ops -- --test-threads=1
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
```

Record the exact focused test names, byte-comparison method and timing sample in the closure
record.

## 11. Documentation updates

- `docs/local-operations.md`: upgrade and troubleshooting note that a newer database is
  refused without mutation, older binaries cannot open a newer schema, and backup before
  upgrade is the recovery path.
- [Persistence roadmap](../../subsystems/persistence-roadmap.md), `plans/registry.md` and
  closure record `plans/closure/persistence/003-status.md` when work lands.

## 12. Acceptance criteria

- Opening a newer-schema database with this binary returns the existing refusal error without
  changing its bytes, journal mode or sidecar set, for rollback-journal and WAL databases,
  across initialize, backup, doctor and restore.
- Every store connection explicitly sets `synchronous=FULL`, busy timeout, foreign keys and
  secure delete and registers `strip_widget_fences`; only initialize sets WAL after preflight.
- `Store::call` reuses a bounded set of healthy connections; error/panic paths never leak a
  poisoned or open-transaction connection; existing behavior and tests pass.
- Migration atomicity and older-to-current fixture tests pass; schema remains 53.
- Docs explain the protective refusal and one-way upgrade behavior.

## 13. Stop conditions

Stop and re-plan if the preflight cannot read `user_version` safely on an existing WAL
database without write pragmas (document the alternative that still proves no journal-mode
change), if connection reuse changes transaction visibility or breaks busy-timeout behavior,
if a migration test requires changing the schema or production migration code beyond test hooks,
or if the Local Ops 003 edit conflict cannot be coordinated. Do not accept a solution that reads
`user_version` after setting `journal_mode`. Do not open the owner's default database.

## 14. Closure evidence and handoff notes

Record in `plans/closure/persistence/003-status.md`: commits, byte/journal-mode comparison
results, pragma inspection, connection-count and timing evidence, migration rollback/fixture
results, full gate outputs, docs updates and remaining risks. Update the roadmap and registry in
the same change.

Handoff: Foundation 002 WP3/WP4 use the store through its unchanged async API; Local Ops 003's
backup/restore pipeline calls the new preflight at its existing schema check sites. Local Ops 002
owns dependency lockfiles; re-run the store gate if `rusqlite`/`libsqlite3-sys` updates land
after this plan.
