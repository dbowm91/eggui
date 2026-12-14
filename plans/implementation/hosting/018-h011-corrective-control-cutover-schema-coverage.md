# Hosting H018 — H011 corrective: the control-plane cutover copies every table at schema 9

Status: **closed** (2026-12-14, with a [closure record](../../closure/hosting/018-status.md)). Corrective to [H011](011-shared-control-plane-and-distributed-limits.md),
drafted from the 2026-12-14 audit of `1255777` against H011–H017. H011's cutover
and receipt tables predate schema 7 (H012), schema 8 (H013) and schema 9 (H014),
so a cutover run today silently loses queued work, account leases and the attachment
object catalogue. No schema, migration, route, permission or bundle format changes.

Repository baseline: `1255777` (branch `feat/reconcile-agent-web-memory-20261122`,
clean tree on 2026-12-14 apart from the owner's untracked closure screenshots).

Source roadmap: [hosting roadmap](../../subsystems/hosting-roadmap.md). Applicable ADRs:
[ADR-0046](../../adrs/ADR-0046-control-plane-storage.md) (the shared control plane and the
one-transaction cutover), [ADR-0045](../../adrs/ADR-0045-account-placement-routing-and-node-lifecycle.md),
[ADR-0047](../../adrs/ADR-0047-attachment-object-storage.md) and
[ADR-0049](../../adrs/ADR-0049-content-plane-ha.md) only through the tables they added.
No new ADR: the cutover procedure and its boundaries are unchanged.

Primary class: control-plane storage and data migration.

## 1. Objective

H011 delivered `eggui control migrate --to postgres` with one-transaction copying,
per-table row counts and content fingerprints, a receipt and a rollback check. The
table list it copies was written at schema 6. Three migrations later the control
schema has eighteen base tables, and neither the copy nor the receipt knows about the
six tables added after schema 6.

The cutover must copy every base table in the current control schema, verify every
one, refuse a target that is non-empty in any table, and write a receipt and rollback
check that cover every table. A later migration that adds a table must fail the
cutover loudly rather than silently leave that table behind.

## 2. Readiness and dependencies

- **HARD:** Hosting H011 closed (cutover and receipt introduced at schema 6); H012
  closed (schema 7: `nodes`, `account_placement`, `account_move`); H013 closed
  (schema 8: `work_items`, `account_lease`); H014 closed (schema 9:
  `attachment_objects`).
- **INTERFACE:** `eggui_control::postgres::migrate::{TABLES, ensure_empty_target,
  copy_from_sqlite}` in `crates/eggui-control/src/postgres/migrate.rs`;
  `TABLES`, `plan_source`, `source_snapshot`, `write_receipt` and `rollback_check` in
  `crates/eggui-server/src/control_migrate.rs`;
  `eggui_control::CONTROL_SCHEMA_VERSION` (= 9).
- **OPERATIONAL:** a reachable Postgres for the copy tests (`EGGUI_TEST_POSTGRES`);
  the SQLite snapshot and receipt tests need no Postgres.

## 3. Inspected current-state evidence

Every item below is read from `1255777`.

**F1 — The Postgres copy omits schema 8 and 9.**
`crates/eggui-control/src/postgres/migrate.rs:62` defines `TABLES` with fifteen
entries ending at `stream_leases`: `roles`, `accounts`, `nodes`, `account_placement`,
`account_move`, `sessions`, `server_settings`, `audit_log`, `global_providers`,
`provider_grants`, `account_quotas`, `account_schedule`, `session_epoch`, `rate_buckets`
and `stream_leases`. It omits `work_items` and `account_lease` from
`migrations/0008_workers.sql:2,17` and `attachment_objects` from
`migrations/0009_attachments.sql:2`. `ensure_empty_target`
(`postgres/migrate.rs:392`) loops `TABLES`, so a target that already holds rows in any
of the three omitted tables is accepted as empty. `copy_from_sqlite`
(`postgres/migrate.rs:457`) copies and fingerprints only `TABLES`, commits, and reports
the tables it knows about; rows in `work_items`, `account_lease` and
`attachment_objects` are left behind in SQLite and absent from Postgres. The schema
version constant is 9 (`crates/eggui-control/src/lib.rs:33`), so the command accepts a
current plane and this loss happens on a supported schema.

**F2 — The receipt and rollback list omits six tables.**
`crates/eggui-server/src/control_migrate.rs:26` defines a second `TABLES` with twelve
schema-6 entries. It omits schema-7 `nodes`, `account_placement` and `account_move`,
schema-8 `work_items` and `account_lease`, and schema-9 `attachment_objects`.
`plan_source` (`control_migrate.rs:316`) accepts the file when
`schema_version == CONTROL_SCHEMA_VERSION` (9), then `source_snapshot`
(`control_migrate.rs:344`) fingerprints only the twelve listed tables.
`write_receipt` (`control_migrate.rs:448`) writes those twelve fingerprints and
`copied_rows`; `rollback_check` (`control_migrate.rs:268`) compares only those twelve,
so a change to a node row, placement, queued item, account lease or attachment object
after the cutover does not fail the rollback check.

**F3 — The fixture and the live proof stop at schema 6.**
The current schema has eighteen base tables: `roles`, `accounts`, `nodes`,
`account_placement`, `account_move`, `sessions`, `server_settings`, `audit_log`,
`global_providers`, `provider_grants`, `account_quotas`, `account_schedule`,
`session_epoch`, `rate_buckets`, `stream_leases`, `work_items`, `account_lease` and
`attachment_objects`. The H011 closure record's item 5 says "measured again on a real
12-table cutover" (`plans/closure/hosting/011-status.md:183` and the section at
`:137-153`): that measured schema 6. H012, H013 and H014 added the other six tables
and no gate re-ran the cutover.

## 4. Why H011–H014's gates missed these defects

- The Postgres migration tests derive their expected counts from the same `TABLES`
  constant (`postgres/migrate.rs:541` and following: `source_counts` iterates
  `TABLES`), so the test and the code agree on the incomplete list and a copy of
  fifteen tables passes.
- `control_migrate.rs`'s tests likewise exercise its own twelve-entry list; no test
  compares a table list with the base tables the schema actually creates.
- H011's real cutover ran at schema 6 on a fresh data directory with twelve tables.
  H012 added schema 7 without touching the cutover; H013 and H014 added schemas 8 and
  9 without touching either table list. Their gates tested placement, work claiming
  and attachments, not a control-plane cutover.
- No test seeds one row in every current table before cutting over, and no test
  makes a target non-empty only in a schema 7, 8 or 9 table.

## 5. Invariants and non-goals

- **The schema does not move.** `CONTROL_SCHEMA_VERSION` stays 9; no migration is
  added or edited; the SQLite single-host path is unchanged.
- **Every base table is copied exactly once, in one Postgres transaction**, with row
  counts and content fingerprints checked before commit.
- **A non-empty target is refused** when any base table has a row outside the
  recognised bootstrap baseline (`roles` and `session_epoch` as today).
- **The receipt and rollback check cover every table** the copy covers.
- **The SQLite file remains the rollback target**, and a cutover never flips the
  configuration before the copy and receipt succeed.
- **Non-goals:** changing the cutover CLI, the receipt location or its redaction,
  online cutover, copying content databases, migrating Postgres to SQLite, or adding
  a schema version.

## 6. Expected changes

### 6.1 Complete both table lists

Add the missing table specifications with the exact columns, types and ordering from
the current migrations:

- `work_items` (`id`, `kind`, `account_id`, `node_id`, `due_at_ms`, `state`,
  `attempts`, `lease_owner`, `lease_until_ms`, `payload_json`, `last_error`,
  `updated_at_ms`; order by `id`), `account_lease` (`account_id`, `owner`,
  `until_ms`; order by `account_id`) and `attachment_objects` (`account_id`,
  `sha256`, `bytes`, `backend`, `created_at_ms`; order by `account_id, sha256`) in
  `eggui-control/src/postgres/migrate.rs`.
- `nodes`, `account_placement`, `account_move`, `work_items`, `account_lease` and
  `attachment_objects` in `eggui-server/src/control_migrate.rs`, matching the columns
  already listed for the first three in `postgres/migrate.rs` and the schema files for
  the last three.

### 6.2 Fail closed when the list and the schema disagree

Before copying in `copy_from_sqlite` and before fingerprinting in `plan_source` and
`source_snapshot`, compare the declared table names with the base tables in the
source (SQLite `sqlite_master` excluding `sqlite_%` internal tables) and in the target
(Postgres catalogue tables in the control schema, excluding system tables). A missing
or extra table returns a named `cutover_schema_mismatch`-style error naming the
tables, before any row is copied or the config is flipped. This is the guard that
keeps a future migration from repeating the defect.

### 6.3 Receipt and rollback coverage

The receipt's `tables` and `copied_rows` maps carry all eighteen tables in deterministic
order. `rollback_check` compares all eighteen fingerprints and refuses a changed source
with a message naming the changed table. A receipt written by an older binary has
fewer tables; `rollback_check` must fail closed on it with a named error saying the
receipt does not cover the current schema, not silently accept the subset.

## 7. Work packages

1. **Postgres copy coverage.** Owner: `crates/eggui-control/src/postgres/migrate.rs`.
   Add the three schema 8/9 table specifications and the base-table completeness guard.
   Tests: `cutover_copies_every_schema_9_table` seeds one row in all eighteen tables,
   cuts over and compares counts and fingerprints per table;
   `cutover_refuses_a_target_non_empty_only_in_a_newer_table` covers each of
   `work_items`, `account_lease` and `attachment_objects`;
   `cutover_refuses_a_schema_table_missing_from_the_copy_list` adds a temporary base
   table or removes a list entry under test to prove the guard fails closed.
2. **Receipt, snapshot and rollback coverage.** Owner:
   `crates/eggui-server/src/control_migrate.rs` and its tests. Add the six missing
   specifications and the same completeness guard. Tests: a schema-9 fixture with a
   row in every table produces eighteen fingerprints and eighteen `copied_rows`;
   `rollback_check` fails when one row changes in `nodes`, `work_items` or
   `attachment_objects`; an old twelve-table receipt is refused with the named error.
3. **Negative proof.** On `1255777`, run the new focused tests before the fix and
   record that they fail: the copy misses rows in the three tables, the completeness
   guard names the missing tables, and the rollback check ignores a change in a
   schema 7/8/9 table. Record the exact failing assertions in the closure record.
4. **Records and registry.** Update `plans/closure/hosting/011-status.md` item 5 and
   the cutover evidence section to state that the 12-table measurement was schema 6
   and that H018 re-proves the cutover at schema 9; update the H011 record's
   recommendation to `corrective pass required` until H018 closes, then back to
   `closed` with the H018 pointer. Update the registry and roadmap to list H018.

## 8. Crash, cancel and concurrency semantics

- The cutover remains a stopped-server operation under the existing data-directory
  lock; no request is in flight.
- The copy remains one Postgres transaction. A failure before commit rolls the entire
  target back; the configuration is flipped only after the receipt is written.
- A crash after commit but before the receipt leaves the target non-empty, so a rerun
  refuses with `target_not_empty` exactly as today.
- A failed completeness check happens before the transaction writes rows or flips the
  configuration, so the source and target are untouched.
- `rollback_check` is read-only and fails closed on any changed table or an incomplete
  receipt.

## 9. Migration and compatibility

No schema or migration change. A cutover now carries six tables it previously dropped,
which changes behaviour only by preserving rows that were already part of the schema.
A receipt produced by H011 or earlier names twelve tables; the upgraded
`rollback_check` refuses it explicitly, and the operator re-runs the cutover into an
empty target to obtain a schema-9 receipt. The SQLite file remains the rollback
source; no data is rewritten in place.

## 10. Tests and verification commands

Focused tests are WP1 and WP2's. Broad gates, from `/Users/davidbowman/projects/eggui`:

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-control --lib
EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1
cargo test -p eggui-server --bin eggui -- --test-threads=4 control_migrate
cargo test -p eggui-server --bin eggui -- --test-threads=4
```

The Postgres row is required for the copy tests. No MinIO or content-schema suite is
needed; no blob path or bundle format changes.

## 11. Acceptance

1. A cutover from a schema-9 SQLite control plane with rows in all eighteen base
   tables produces the same row counts and fingerprints in Postgres for every table,
   including `nodes`, `account_placement`, `account_move`, `work_items`,
   `account_lease` and `attachment_objects`.
2. A target that is non-empty in any table, including the six newer tables, is
   refused with `target_not_empty` before any copy.
3. `control_migrate`'s receipts, `copied_rows` and `rollback_check` cover all eighteen
   tables; a change in any table after cutover fails the rollback check with the table
   named, and an old incomplete receipt fails closed.
4. A schema table absent from either declared list fails closed with a named error
   before any write or flip; the new tests fail on `1255777` (negative proof
   recorded).
5. No schema, migration, route, permission entry, bundle format or CLI change; the
   H011 closure record corrects its 12-table claim and points at H018; the registry
   and roadmap list H018; the gates in §10 pass.

## 12. Stop conditions

Stop and re-scope if: the current Postgres or SQLite schema contains tables that
cannot be mapped with the existing cell kinds; the completeness guard cannot exclude
an internal or bookkeeping table without a schema change; a cutover requires copying
content files or changing the CLI; or an acceptance item needs a migration or a
receipt format that old binaries cannot read safely.

## 13. Closure evidence and handoff

Closure evidence: `plans/closure/hosting/018-status.md`, with an acceptance
requirements-to-evidence matrix, exact commands and results, the negative proof that
the new tests fail on `1255777`, the migration impact (none; old receipts fail closed),
known risks and a `closed | conditionally closed | blocked | corrective pass required`
recommendation.

Handoff: after H018, the cutover and its receipt cover schema 9 and fail closed when a
future schema adds a table. H019 covers worker lease renewal, H020 attachment object
lifecycle and H021 session-cache, rate-accounting and H012 record truth; none of those
is started here.
