# Hosting H007 — Store connection lifecycle and pragma profile: closure record

Status: **conditionally closed** (reconciled 2026-12-14 with H022 evidence). The pool,
the single pragma profile, the exclusive path and the descriptor report are
implemented and covered by passing tests. H022 measured current opens per
operation, p95 latency and `stream-50` busy counts (0 busy events); the original
before/after comparisons remain unavailable because H006 recorded no baseline, so
no historical improvement is claimed. See [the H022 baseline note](../../research/2026-12-14-capacity-baseline.md).

Plan: [007](../../implementation/hosting/007-store-connection-lifecycle-and-pragma-profile.md).
Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md).
Decisions: none. No schema, no SQL text and no durability change.

## Implementation commits on this branch

| Commit | Subject |
|---|---|
| `a9b5ee4` | feat(store): a bounded connection pool with one pragma profile (H007) |
| this commit | docs(store): record the pool, the pragma profile and the descriptor footprint |

## What changed

| Area | Change |
|---|---|
| Pool | `crates/eggui-store/src/pool.rs`: `ConnectionPool` over a `Vec<Mutex<Option<Connection>>>`, acquired round-robin inside the existing `spawn_blocking`. `DEFAULT_POOL_SIZE = 4`, `MAX_POOL_SIZE = 16`; `EGGUI_STORE_POOL` is parsed and clamped to 1-16, and an unparseable value falls back to the default. |
| Store | `Store` is now `Clone` over `Arc<StoreInner { path, pool, coding_workspace_quota, metrics }>`. `Store::call` keeps its signature and its 347 call sites, so no query changed. `Debug` is implemented by hand because the pool is not `Debug`. |
| Pragma profile | One constructor in `open_connection`: `busy_timeout` 5 s, `foreign_keys` ON, `secure_delete` ON, the `strip_widget_fences` scalar function, `synchronous=FULL`, `cache_size=-8192` and `temp_store=MEMORY`. WAL is set once at `initialize` and lives in the file header, so a pooled connection cannot downgrade it. |
| Exclusivity | `with_exclusive()` / `call_exclusive` close the other handles, run the operation and reopen them afterwards. Used by `integrity_check` and the `journal_mode` change in `agents.rs`. |
| Doctor | `DESCRIPTORS_PER_RUNTIME_BASE = 16` plus `store_pool_size()`, and the report names the pool size it assumed. |
| Metrics | Opens, operation duration, commit duration, pool wait and inflight reuse the H006 families; the pool also keeps a private `opens()` counter so reuse can be asserted without racing the process-wide metric. |

## Requirements-to-evidence matrix

| Plan section | Status and evidence |
|---|---|
| 10.1 opens stay flat and opens per operation fall by 95% | **partly met** — `operations_reuse_connections_instead_of_opening_one_each` proves the mechanism: after warmup the pool's own open counter does not grow with operation count. H022 measured current opens per operation: 0 on warm crud-200/1000, 0.025 on crud-10000, 0.069–0.244 on stream/replay rows and 1.12–1.33 on probe rows (the last includes opens outside op wrappers). The 95% fall cannot be proved retroactively because H006 recorded no pre-H007 baseline; the current values are the new baseline. |
| 10.2 p95 improves on `crud` and `stream`, no regression on `replay` | **measured as current baseline; improvement unproved** — H022 measured completion p95: crud 49.5/34.2/47.3 ms (200/1,000/10,000 stored); stream-10 117.2/87.9/89.6 ms and stream-50 1293.9/1126.1/1171.7 ms; replay-10 75.9/107.2/79.1 ms and replay-50 816.4/1113.0/1558.2 ms. No pre-H007 run exists for a before/after comparison. |
| 10.3 no `SQLITE_BUSY` failure in `stream-50`, retries counted and bounded | **partly met, measured** — H022 recorded `eggui_store_busy_total` delta **0** on every stream-50 row (and all rows), with 0 HTTP failures, so no SQLITE_BUSY failure was observed. The five-second `busy_timeout` is unchanged; H022 added the busy-failure counter (it increments when an operation fails with `DatabaseBusy`/`DatabaseLocked`), but there is still no explicit busy-retry loop/counter, so "retries counted and bounded" is not fully satisfied. |
| 10.4 every existing store and server test passes unchanged | **met with a known load-sensitive guard** — `cargo test -p eggui-store -- --test-threads=4` passed 426 tests when H007 closed; on the later integrated branch the full server suite passed 1,525 tests, 0 failed, 10 ignored. The later integrated store run passed 428 tests and failed the pre-existing load-sensitive `retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories` guard (selective p95 29.3 ms vs 15 ms under shared-host load; the same guard failed on the pre-hosting baseline `aa21f0f`). No pool/cache test failed. |
| 10.5 `doctor` reports the new footprint and stays within the host limit | **met** — the report prints the limit, the footprint and the per-runtime breakdown; `local_ops.rs:3151` asserts `32 * (16 + store_pool_size())`. On this host the soft limit is 1,048,575 against a footprint of 640 at the 32-runtime bound with the default pool of 4. |
| 10.6 a reopened connection reports WAL and FULL | **met** — `a_pooled_connection_reports_wal_full_and_the_bounded_cache`. |

## Exact commands and results

`sh
cargo test -p eggui-store --lib pool:: -- --test-threads=1        # 7 passed
cargo test -p eggui-store -- --test-threads=4                     # 426 passed, 0 failed
cargo test -p eggui-server --bin eggui -- --test-threads=4 static # 5 passed
cargo fmt --all -- --check                                        # clean
cargo clippy -p eggui-store --all-targets -- -D warnings          # clean
ulimit -n                                                         # 1048575
`

The seven pool tests are `the_pool_opens_its_configured_size_and_bounds_it`,
`a_configured_size_is_clamped_and_a_bad_value_falls_back`,
`operations_reuse_connections_instead_of_opening_one_each`,
`a_pooled_connection_reports_wal_full_and_the_bounded_cache`,
`an_exclusive_operation_can_change_the_journal_mode`,
`a_healthy_database_passes_the_schema_probe` and
`a_file_that_is_not_a_database_is_refused_when_a_connection_opens`.

The decisive experiment for exclusivity: with `EGGUI_STORE_POOL=1` and one test thread,
`export_import_round_trips_graph` and `delegation_budget_migration_replays` pass; at the
default size of 4 they failed before `with_exclusive()` existed, because a journal-mode
change and a whole-database check need the other handles **closed**, which draining a mutex
does not achieve.

## Divergences from the plan

- **Corruption handling is weaker than section 5 describes.** The plan says a connection that
  returns `SQLITE_CORRUPT` or `SQLITE_NOTADB` is dropped and replaced, with a counter. What
  ships is a `schema_readable` probe plus the refusal that `open_connection` already makes at
  pragma time. A database file replaced underneath a live handle is **not** cheaply detectable:
  SQLite answers from its page cache, so the process can keep serving a stale inode. This is
  documented as best effort in `architecture/conversation-storage.md` rather than claimed.
- **No busy-retry counter**, so acceptance item 3's second half has no producer.
- **WAL is asserted, not re-applied**, per connection: the plan's profile lists `journal_mode=WAL`;
  the implementation relies on the header and asserts the reported mode in a test, because a
  per-connection `journal_mode` write would take an exclusive lock on every acquire.
- A test in the original plan asserted that a corrupted file is detected on a live pool. It
  asserted a false claim and was rewritten to assert the refusal that actually happens.

## H022 reconciliation (2026-12-14)

H022 measured the store-path gaps in [the capacity baseline](../../research/2026-12-14-capacity-baseline.md):
busy count 0 across all rows, opens per operation quoted above, and current p95
latency for crud/stream/replay. Historical before/after numbers remain
unreconstructible and are not invented; `stream-100` is unmeasured because the
frozen baseline's HTTP connection cap is 64.

Integrated-branch validation (2026-12-15): `cargo fmt --all -- --check` and
`cargo clippy --workspace --all-targets -- -D warnings` passed; the full server
suite passed 1,525 tests (0 failed, 10 ignored); the full store suite passed 428
and failed only the known load-sensitive retrieval p95 guard recorded above.

## Known risks and what this record does not claim

- **No latency or opens number in this record is a measurement.** The measured numbers
  live in the H022 research note; this record keeps test counts, descriptor arithmetic
  and the host limit.
- A pool of four connections to one SQLite file can **increase** lock contention rather than
  reduce it under write-heavy load; the review named this and it remains unmeasured here.
- `cache_size=-8192` multiplies by the pool size: 4 connections is 32 MiB of page cache per
  open account, so 32 open accounts is 1 GiB of cache. That is bounded, but it is a real cost
  the plan did not price.

## Handoff

H008 builds on the unchanged write path. H012 uses the pool size in per-node capacity
accounting. H015 needs the measured per-tenant write ceiling this milestone did not produce,
so the `stream-50` and `crud` runs remain the first task of whichever milestone next touches
the store.
