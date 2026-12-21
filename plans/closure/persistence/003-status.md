# Persistence 003 Closure — SQLite connection and upgrade safety

> **Reconciliation gate note (2026-12-21):** on the merged tree (schema 78) the full Chromium suite is green — **320 tests, 319 passed, 1 skipped, 0 failed** — superseding the red-suite sentence below.

Status: **closed** (2026-12-20)

Plan: [Persistence 003 — SQLite connection and upgrade safety](../../implementation/persistence/003-sqlite-connection-and-upgrade-safety.md)
Roadmap: [Persistence roadmap](../../subsystems/persistence-roadmap.md)
Baseline: commit `267ff9d`, schema 53. Implementation is in the uncommitted working tree; no commit or push was made. No migration file was added; `SCHEMA_VERSION` remains 53.

## Requirements and evidence

| Requirement | Evidence | Result |
|---|---|---|
| Refuse a newer schema before any file-mutating pragma | `eggui_store::preflight_schema` opens without write pragmas and reads `user_version` before `journal_mode`, `synchronous`, migration or scalar setup. `newer_schema_refusal_keeps_rollback_journal_and_wal_files_unchanged` compares main-file bytes, journal mode and the complete sidecar set for both `DELETE` and `WAL` databases; `newer_schema_in_uncheckpointed_wal_is_refused_without_side_effects` covers an active WAL; `corrupt_database_refusal_does_not_modify_file_or_create_sidecars` covers an unreadable file. Local-ops backup/restore/doctor call the preflight before snapshot or validation, and the full local-ops suite plus the package smoke pass. | Passed |
| Configure every operational connection explicitly and uniformly | `operational_connections_have_explicit_pragmas_and_scalar_function` checks the tuple `(synchronous, busy_timeout, foreign_keys, secure_delete) = (2, 5000, 1, 1)` on a checked-out connection, verifies `strip_widget_fences('plain text')`, and asserts initialized databases use WAL. `journal_mode=WAL` is set only by `initialize` after preflight; backup/doctor/read connections do not set it. | Passed |
| Replace per-operation connections with a bounded reusable cache | `store_connection_cache_is_reused_and_bounded_under_concurrency` clears the cache, runs 40 sequential reads and asserts exactly 1 connection open; then runs 16 concurrent reads holding a connection for 20 ms and asserts opening 2–8 connections (bounded by `MAX_CACHED_CONNECTIONS = 8`) with `open <= 8`. `store_discards_error_and_open_transaction_connections` injects an error and an open transaction, asserts rollback/discard and `open <= 1`. `in_memory_store_keeps_its_database_between_calls` covers the in-memory path. | Passed |
| Preserve migration atomicity and upgrade compatibility | `failed_migration_rolls_back_schema_and_data_changes` and `failed_schema_upgrade_rolls_back_every_change_in_the_migration_transaction` verify transactional rollback. The existing older-schema fixture tests (including populated replicas through schema 53) pass in the full suite. `Store::ping` is read-only and reports healthy, missing and corrupt files for Foundation 002 health checks. | Passed |

## Verification

```text
cargo fmt --all -- --check
  passed.

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed.

cargo test --workspace --all-targets --locked -- --test-threads=1
  7 test binaries; 1,305 passed, 0 failed, 7 ignored (956 server tests, 275
  core tests, 22 integration tests, 32 client-API tests, plus store suites).

npm --prefix web run check
  0 errors, 0 warnings.

npm --prefix web run test
  102 files / 1,054 tests passed.

npm --prefix web run build
  passed.

EGGUI_SMOKE_PORT=46189 scripts/package-smoke.sh target/debug/eggui
  passed: doctor, backup, restore, doctor and restart all completed; database
  integrity check passed.
```

No before/after wall-clock benchmark was recorded. Connection reuse is demonstrated deterministically by the instrumented open counts (1 open for 40 sequential calls; 2–8 for 16 concurrent calls; discard on error/open transaction) rather than a host-specific millisecond gate, as the plan directs. The full Chromium suite remains red for unrelated browser tests recorded in the [Chat M010 closure](../chat/010-status.md); this plan changes no web code.

## Compatibility and known risks

- Upgrade is one-way. An older binary now refuses a newer database before mutating it, so the recovery path is a backup taken before upgrade with the newer binary.
- No schema migration or export-format change occurred; schema 53, `MEMORY_RETRIEVAL_VERSION = 4`, v5 default-off and export format 10 are unchanged.
- The store cache is process-local and bounded to 8 connections; independent reads still run through the blocking boundary and are not serialized behind one connection.
- No live owner database was opened during testing; tests used temporary directories or isolated fixtures.

**Closed.** The preflight, uniform pragmas, bounded reuse, migration evidence, store ping and documentation requirements pass.
