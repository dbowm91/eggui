# H007 — Store connection lifecycle and pragma profile

Status: **ready** (2026-12-11). Planning only; no code or schema change is implemented.
Baseline `a8d7a8d`.

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: none. `rusqlite` is already a dependency; no new crate.
Research: [2026-12-11 multi-tenant capacity](../../research/2026-12-11-multi-tenant-capacity-and-scaling.md).

Primary class: storage performance.

## 1. Objective

Stop paying for a SQLite connection per operation. Give each open account a small,
bounded connection pool with an explicit pragma profile, reuse prepared work across
calls, and keep every existing transaction, SQL statement and durability guarantee
unchanged.

## 2. Readiness and dependencies

- **Hard:** none.
- **Soft:** H006 supplies the before/after measurements. H008 decides how many
  events are committed and therefore how much of this plan's gain compounds.
- **Interface:** `Store::call` and its 347 call sites; `Store::open`; the account
  registry; `doctor`'s descriptor check.

## 3. Inspected current-state evidence

- `Store` holds only a path and a quota cell (`lib.rs:2742-2745`); it is `Clone`
  and every clone opens its own connections.
- Every operation runs `open_connection` inside `spawn_blocking`
  (`lib.rs:16974-16986`).
- `open_connection` opens the file, sets `busy_timeout` 5 s, `foreign_keys` ON and
  `secure_delete` ON, and registers the `strip_widget_fences` scalar function
  (`lib.rs:17722-17740`). It does not set `journal_mode` or `synchronous`.
- `initialize` sets WAL and `synchronous=FULL` once, at open
  (`lib.rs:17124-17127`). WAL persists in the file header; `synchronous` is
  per connection, so every later connection takes SQLite's default (FULL),
  verified on SQLite 3.51.2.
- There is no pool: no `r2d2`, `deadpool` or connection vector anywhere in the
  workspace, and no cache-size or mmap setting.
- `doctor` budgets 16 descriptors per open runtime
  (`local_ops.rs:513`) against a 32-runtime bound.

## 4. Invariants and non-goals

- **SQL text unchanged.** This plan changes how a connection is obtained, not what is
  executed. No query, index, trigger or migration changes.
- **Durability unchanged.** WAL and FULL remain the default. The pool never weakens
  `synchronous`.
- **One writer per database.** SQLite allows one write transaction at a time; the
  pool does not pretend otherwise. Writer contention is absorbed by the existing
  five-second `busy_timeout` and measured, not hidden.
- **Crash safety unchanged.** `BEGIN IMMEDIATE` transactions keep their current
  shape; a crash leaves a recoverable WAL.
- **Bounded descriptors.** The pool size is bounded and included in `doctor`'s
  footprint.
- **Non-goals:** read/write call classification, a second SQLite writer process, mmap
  tuning beyond a bounded value, Postgres, and any change to backup, restore or
  portable export.

## 5. Expected changes

**Pool.** `Store` becomes `Clone` over `Arc<StoreInner>`:
`StoreInner { path, pool: ConnectionPool, coding_workspace_quota }`. The pool holds
`N` connections (`N` = 4 by default, `EGGUI_STORE_POOL` bounded 1–16), each in a
`std::sync::Mutex<Connection>`, acquired round-robin inside `spawn_blocking`. A
blocked acquire waits on the mutex, which is a blocking-context wait, not an async
stall. `Store::call` keeps its signature.

**Pragma profile per connection:** `busy_timeout=5000`, `foreign_keys=ON`,
`secure_delete=ON`, `journal_mode=WAL` (assert, never downgrade),
`synchronous=FULL`, `cache_size=-8192` (8 MiB per connection, bounded),
`temp_store=MEMORY`, and the `strip_widget_fences` function. The profile is one
function so a connection cannot be opened half-configured.

**Health.** A connection that returns `SQLITE_CORRUPT` or `SQLITE_NOTADB` is
dropped and replaced, and a counter records it; a poisoned connection is never
returned to the pool. `SQLITE_BUSY` is not a drop: it is retried by the busy
handler and counted.

**Open sequence.** `initialize` still runs migrations and recovery once, with a
dedicated connection; only after it succeeds is the pool built. `recover_incomplete_runs`
and `recover_interrupted_bot_check_runs` keep running on that first connection.

**Doctor.** `DESCRIPTORS_PER_RUNTIME` becomes `16 + EGGUI_STORE_POOL`, and
`doctor` reports the pool size it assumes.

**Docs.** `docs/local-operations.md` documents the pool setting, its bound and the
descriptor footprint; `architecture/conversation-storage.md` records the pool and the
pragma profile.

## 6. Work packages

1. **Pool type.** Acquire/release, round-robin, bounded size, blocking semantics,
   drop-on-corruption, and unit tests that run two operations concurrently.
2. **Pragma profile.** One constructor, assertion that WAL was not downgraded, and a
   test that a reopened connection reports FULL and the expected cache size.
3. **Store migration.** `StoreInner`, `call` through the pool, `open` ordering;
   every existing store test must pass unchanged.
4. **Instrumentation.** Emit the H006 families: opens, op duration, commit duration,
   pool wait and inflight.
5. **Descriptor and doctor update.** Footprint formula, output and test.
6. **Measurement.** Re-run the H006 `stream-10` and `crud` scenarios and record
   opens/op, p95 op latency and busy counts.

## 7. Crash, cancel and concurrency semantics

Two concurrent operations may both reach SQLite; a write waits up to five seconds for
the write lock and then fails with the existing error path, which the caller already
handles. A cancelled run never holds a connection across an await: the borrow lives
entirely inside one `spawn_blocking` closure. A process crash leaves the WAL; the
next open recovers it. Closing a pool never closes a connection mid-transaction
because the mutex guard is dropped before the connection can be evicted.

## 8. Migration and compatibility

No schema change and no file-format change. A pool of connections is compatible with
the existing single-process lock and with `eggui backup`, which uses SQLite's
backup API against the file. An older binary can open the same database.

## 9. Tests and verification

Focused: pool reuse (open count does not grow with operation count after warmup);
concurrent read and write; busy timeout; corrupt-file replacement; pragma assertions;
`Store` clone across threads. Broad: the whole `eggui-store` suite and the
`eggui-server` tests that exercise runs and events.

`@sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-store -- --test-threads=4
cargo test -p eggui-server --bin eggui -- --test-threads=4
cargo test -p eggui-server --bin eggui -- --test-threads=1 long_horizon_standard
`@

## 10. Acceptance

1. After warmup, `eggui_store_conn_opens_total` is flat while operations continue;
   opens per operation fall by at least 95% against the H006 baseline.
2. `eggui_store_op_duration_ms` p95 improves on `crud` and `stream`, and does
   not regress on `replay`.
3. No `SQLITE_BUSY` failure appears in the `stream-50` scenario; busy retries are
   counted and bounded.
4. Every existing store and server test passes unchanged.
5. `doctor` reports the new descriptor footprint and stays within the host limit.
6. A reopened connection reports WAL and FULL in a test.

## 11. Stop conditions

Stop and re-scope if: p95 op latency regresses; a `SQLITE_BUSY` failure reaches a
user-visible path; any test depends on connection isolation and cannot be expressed
against a pool; the descriptor footprint exceeds the host limit at the 32-runtime
bound; or the pool needs read/write classification to avoid lock contention, which
would turn this plan into a larger change.

## 12. Closure evidence and handoff

The closure record names the pool size, the pragma profile, the opens/op and p95
before and after, the busy counts, the descriptor footprint and the full gate output.
H008 builds on the reduced write path; H012 uses the pool size in its per-node
capacity accounting; H015 uses the measured per-tenant write ceiling.
