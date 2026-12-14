# H018 — implementation status: the control-plane cutover covers schema 9 and fails closed

Status: **closed** (2026-12-14). Corrective to [H011](011-status.md), drafted from the
2026-12-14 audit of `1255777`. No schema or migration changed. The implementation
is in the working tree on top of `1255777` (uncommitted at the time of this record;
no commit was made).

Related: [H018 plan](../../implementation/hosting/018-h011-corrective-control-cutover-schema-coverage.md),
[H011 closure record](011-status.md), [hosting roadmap](../../subsystems/hosting-roadmap.md).

## What landed

- **`crates/eggui-control/src/postgres/migrate.rs`**
  - Added the three schema 8/9 table specifications to the copy list: `work_items`,
    `account_lease` and `attachment_objects` (eighteen base tables in total).
  - Added `sqlite_base_tables`, `postgres_base_tables` and
    `verify_schema_coverage`, which compare the declared copy list with the source
    and target base tables and return `cutover_schema_mismatch` naming missing and
    extra tables. The check runs in `copy_from_sqlite` before the emptiness check
    or any row copy. The target's bookkeeping table `control_meta` is excluded from
    the comparison.
- **`crates/eggui-server/src/control_migrate.rs`**
  - Added six specifications: `nodes`, `account_placement`, `account_move`,
    `work_items`, `account_lease` and `attachment_objects` (eighteen tables).
  - Added `verify_source_tables_cover_schema` / `verify_source_schema_file`, used by
    `plan_source` and `source_snapshot`, so a schema table absent from the declared
    list fails closed before any write or flip.
  - Receipts and `copied_rows` now cover all eighteen tables. `write_receipt`
    refuses a receipt that does not cover the current schema, and `rollback_check`
    compares all eighteen fingerprints, naming every changed table in
    `rollback_source_changed` and refusing an older incomplete receipt with
    `control_receipt_incomplete`.
- **Tests added** (both backends or server fixture):
  - Control: `cutover_copies_every_schema_9_table`,
    `cutover_refuses_a_target_non_empty_only_in_a_newer_table`,
    `cutover_refuses_a_schema_table_missing_from_the_copy_list`.
  - Server: `a_schema_9_fixture_fingerprints_and_receipts_every_table`,
    `rollback_check_fails_when_a_row_changes_in_nodes_work_items_or_attachment_objects`,
    `rollback_check_refuses_an_old_twelve_table_receipt`,
    `plan_and_snapshot_refuse_a_source_table_missing_from_the_declared_list`.

## Requirements-to-evidence matrix

| Acceptance item | Evidence |
| --- | --- |
| 1. A schema-9 cutover with rows in all eighteen tables reproduces row counts and fingerprints per table, including the six newer tables. | `cutover_copies_every_schema_9_table` seeds every table, copies, and compares counts and fingerprints, including `nodes`, `account_placement`, `account_move`, `work_items`, `account_lease` and `attachment_objects`. On baseline the test failed listing `account_lease`, `attachment_objects` and `work_items` missing from the copy list with zero target rows. |
| 2. A target non-empty in any table, including the six newer tables, is refused with `target_not_empty` before copy. | `cutover_refuses_a_target_non_empty_only_in_a_newer_table` covers each of `work_items`, `account_lease` and `attachment_objects`; baseline accepted a target non-empty only in `work_items`. |
| 3. Receipts, `copied_rows` and `rollback_check` cover all eighteen tables; a change in any table fails naming it; old incomplete receipts fail closed. | `a_schema_9_fixture_fingerprints_and_receipts_every_table`, `rollback_check_fails_when_a_row_changes_in_nodes_work_items_or_attachment_objects` (asserts the changed table is named) and `rollback_check_refuses_an_old_twelve_table_receipt`. Baseline fingerprint/receipt tests missed six tables, the rollback test returned a generic error, and baseline accepted the old twelve-table receipt. |
| 4. A schema table absent from either declared list fails closed with a named error before any write or flip; new tests fail on `1255777`. | `cutover_refuses_a_schema_table_missing_from_the_copy_list` and `plan_and_snapshot_refuse_a_source_table_missing_from_the_declared_list` both assert the named refusal. Negative proof below. |
| 5. No schema, migration, route, permission entry, bundle format or CLI change; H011 record corrected and points at H018; registry and roadmap list H018; §10 gates pass. | The diff adds no migration or route change. H011 record, registry and roadmap are reconciled with this record. Gates below. |

## Exact commands and results

Run from `/Users/davidbowman/projects/eggui` (integrated tree unless noted):

| Command | Result |
| --- | --- |
| `cargo test -p eggui-control --lib` | **60 passed, 0 failed** (SQLite contract checks included) |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | **60 passed, 0 failed** (18.31 s; Postgres copy and contract checks included) |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4 control_migrate` | **8 passed, 0 failed** |
| `cargo clippy -p eggui-control --all-targets -- -D warnings` | clean |
| `rustfmt --check --edition 2024 crates/eggui-control/src/postgres/migrate.rs crates/eggui-server/src/control_migrate.rs` | clean |
| `cargo check -p eggui-server --bin eggui` | production binary compiles (only unrelated warnings from concurrent work at that time) |
| `cargo fmt --all -- --check` (final integrated tree) | clean (exit 0) |
| `cargo clippy --workspace --all-targets -- -D warnings` (final integrated tree) | clean (exit 0) |
| `cargo test -p eggui-server --bin eggui -- --test-threads=4` (final integrated tree) | **1485 passed, 0 failed, 10 ignored** (367.16 s) |

## Negative proof on baseline `1255777`

Captured in an isolated copy of `1255777` with only the new tests added before the
fix.

Control-focused Postgres run: **2 passed; 3 failed**.

- `cutover_copies_every_schema_9_table`: failed listing the copy list missing
  `account_lease`, `attachment_objects` and `work_items`, zero target rows/hashes
  for them, and a copy report missing those tables.
- `cutover_refuses_a_schema_table_missing_from_the_copy_list`: failed with
  `copy accepted a source schema table missing from the copy list: future_schema_table`
  and a 15-table report.
- `cutover_refuses_a_target_non_empty_only_in_a_newer_table`: failed with
  `copy accepted a target that is non-empty only in work_items`.

Server `control_migrate` run on baseline: **4 passed; 4 failed**.

- `a_schema_9_fixture_fingerprints_and_receipts_every_table`: failed listing six
  missing tables from the snapshot/receipt.
- `plan_and_snapshot_refuse_a_source_table_missing_from_the_declared_list`: failed
  with `plan_source must refuse an unlisted schema table` and got a 12-table snapshot.
- `rollback_check_fails_when_a_row_changes_in_nodes_work_items_or_attachment_objects`:
  failed with a generic error that never named the changed table.
- `rollback_check_refuses_an_old_twelve_table_receipt`: failed because baseline
  accepted the receipt (`Ok(())`).

## Migration impact

None. No schema version, migration, column or SQLite file changes. Behaviour on
upgrade: a cutover now preserves the six schema 7/8/9 tables it previously dropped,
and a receipt written by an older binary (twelve tables) is refused as incomplete by
rollback checking; the operator obtains a complete receipt by re-running the cutover
into an empty target. The SQLite file remains the rollback source.

## Known risks

- **Mixed-version binaries.** A cutover run by a pre-H018 binary still drops rows;
  the guard only protects binaries that include this change. Operators should run
  cutover with the upgraded binary.
- **Fail-closed on future tables.** Any future control table must be added to both
  table lists; until then the guard refuses the cutover with
  `cutover_schema_mismatch`, which is intended.
- **Target bookkeeping exclusion.** `control_meta` is excluded from the target base
  table comparison; any other internal target table would be reported as extra and
  must be handled deliberately.

## Recommendation

**closed.** All five acceptance items are proved by the gates above, the negative
proofs show the new tests fail on `1255777`, and no schema or migration change is
introduced.
