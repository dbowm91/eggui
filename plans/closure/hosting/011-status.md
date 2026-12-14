# H011 — implementation status: the shared control plane is closed

Status: **closed**, 2026-12-12 (reconciled 2026-12-14 by [H018](018-status.md) and
[H021](021-status.md)). All eight acceptance items are now proved
as written, four of them by proofs that did not exist when this record was
first written: one shared contract suite run against both backends, a
cross-process revocation bound, a killed process lease that expires, and a
provider secret checked against a real dump.

**Corrective follow-up (2026-12-14).** The H011–H017 audit found that the real
cutover measured below covered only the twelve schema-6 tables and that session
caching and rate accounting diverged from the plan: a control outage broke
cached sessions within five seconds, and a proxied request charged the account
budget twice. [H018](018-status.md) makes the cutover, receipt and rollback check
cover all eighteen tables at schema 9 and fail closed when the declared list and
the schema disagree, correcting item 5 and the real-cutover evidence.
[H021](021-status.md) restores the fail-open-for-existing-sessions invariant and
the single account charge through the router, correcting the implementation
behind items 2 and 3 without changing the revocation bound or the shared-suite
results. H011 remains **closed** with both corrective records as discharged
conditions.

The shared suite found a defect on its way: a fresh Postgres control plane
carried no roles at all, so every account lookup — which joins the role
table — found nothing and no account could ever authenticate. That is
recorded below under "The shared suite found a real defect".

## What landed

**1. The control plane is located from configuration** (`4e1ebcf`). The control
database cannot hold the setting that names itself, so `ControlConfig` reads
`EGGUI_CONTROL_BACKEND` (sqlite by default, postgres on opt-in), the connection
string from `EGGUI_CONTROL_DSN`, a DSN file that must be mode 0600, or
`control.env`, and the password from `EGGUI_CONTROL_PASSWORD`. A DSN that
carries its own password is refused in both spellings, a file another user can
read is refused, and a Postgres configuration with no readable DSN is a named
error rather than a fallback to SQLite. `Debug` redacts the password.

**2. Schema 6**: the shared session epoch, the SSE stream leases and the
rate-limit buckets. SQLite migrates 5→6 in `0006_control.sql`; Postgres creates
the same shape from `postgres/0006_control.sql`.

**3. The backend seam.** `ControlStore` is an enum over `SqliteControl` and
`PostgresControl`; sixty-nine contract methods delegate, and every caller is
written against the enum. `eggui serve`, `eggui migrate --accounts all`, the
cutover and the doctor open the configured backend.

**4. The Postgres implementation of the contract**, in `postgres/accounts.rs`,
`postgres/sessions.rs`, `postgres/schedule.rs`, `postgres/roles_audit.rs`,
`postgres/providers.rs` and `postgres/limits.rs`, each reproducing the SQLite
predicates, ordering, caps, named errors and audit rows. The due-work claim uses
`FOR UPDATE SKIP LOCKED`.

**5. A session cache with a shared epoch** (`4e1ebcf`): a 30-second TTL over
4,096 entries, a five-second epoch poll, negative results cached too, and
invalidation on logout and password change. The epoch is bumped inside each
revocation transaction, and only when a row changed.

**6. Distributed limits** (`4e1ebcf`): `rate_buckets` is a token bucket keyed by
account or address, refilled from the configured rate and capped at the burst;
an SSE permit is a `stream_leases` row with a 15-second heartbeat and a
30-second expiry, released on drop and reaped by the heartbeat. A control-plane
error falls back to the process limiter, so a limit weakens across nodes instead
of disappearing.

**7. One quota claim**: `claim_global_provider_usage` does the pending and
reported-total checks and the INSERT in one `IMMEDIATE` transaction in the
account's own database, so the pending claim and the day's total cannot
disagree.

**8. Cutover, readiness and doctor**: `eggui control migrate --to postgres
[--dsn DSN] [--flip]` copies every table in one transaction (as corrected by
[H018](018-status.md): the original implementation copied only the twelve schema-6
tables; the cutover, receipt and rollback check now cover all eighteen tables at
schema 9), verifies a row count
and content fingerprint per table, writes a receipt, and only then writes
`control.env`; `eggui control rollback-check` verifies a retained source against
its receipt. `readyz` reports the backend and the round trip; `doctor` opens the
backend it is configured for. Docs: [hosting deployment](../../../docs/hosting-deployment.md)
gained the Postgres, cutover, rollback and backup sections, and
[runtime and HTTP](../../../architecture/runtime-and-http.md) records the
backend switch.

**9. One contract suite, two backends** (`crates/eggui-control/src/contract.rs`).
Twenty-five named checks, written against `ControlStore` only, run by a SQLite
runner and a Postgres runner. Each check opens a fresh plane — a temporary
SQLite database or its own Postgres schema — and closes it again before the next
check, so a check cannot see another check's rows and a run holds only one or
two schemas open at a time.

**10. Two real processes on one plane** (`crates/eggui-server/src/cross_process.rs`).
Each proof spawns this test binary again as a second operating system process,
with its own connection pool and its own memory, against one Postgres control
plane. The session proof drives the production `require_session` middleware in
the child; the lease proof SIGKILLs the holder; the rate proof has two nodes
spend one installation-wide budget.

**11. A secret checked against a dump** (`crates/eggui-server/src/secret_absence.rs`).
A provider is written through the production catalog with a runtime-generated
key, the matching metadata row is written to the shared plane, and every table
cell and the whole `pg_dump` are searched for the key.

## The shared suite found a real defect

SQLite seeds the builtin roles `admin` and `user` in migration `0003_control.sql`.
The Postgres baseline created the `roles` table but never inserted those rows.
Every account row carries a `role_id`, and every account read joins the role
table, so on a fresh Postgres plane an account was inserted with a null role and
was then invisible to `account_by_id`, `account_by_username` and
`permissions_for_account`: the insertion looked successful and the account could
not authenticate.

The cutover hid the defect. A cut-over plane receives its roles from the SQLite
source, so a cut-over installation worked while a plane created from scratch did
not.

The fix seeds the canonical roles idempotently when a Postgres plane opens, which
also repairs a plane created before the seed existed. The cutover followed: its
"the target must be empty" check now recognises a target holding exactly the
canonical bootstrap roles as empty, and replaces only those two rows with the
source's roles inside the copy transaction.

This is the argument for acceptance item 1 in one sentence: a focused Postgres
suite can pass while the backends differ, and a shared suite cannot.

## Evidence

| Check | Result |
|---|---|
| `cargo test -p eggui-control --lib` | **56 passed, 0 failed** |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-control --lib -- --test-threads=1` | **56 passed, 0 failed** |
| `EGGUI_TEST_POSTGRES=postgres://localhost/eggui_test cargo test -p eggui-server --bin eggui -- --test-threads=4` | **1338 passed, 0 failed, 10 ignored** (340.6 s, and 407.8 s on a second run against the committed tree) |
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |

The two control runs execute the same 56 tests. The difference is what they
cover: without the variable the twenty-five contract checks run on SQLite and
the Postgres runner skips; with it the same twenty-five checks also run on
Postgres, in a schema of their own each.

The Postgres half ran against a real server: Postgres 17.12 is installed on this
host, and the suite takes one schema per check so the checks run in parallel and
cannot see each other's rows. Each check releases its plane before the next one
opens: the number of leftover schemas in the database did not grow across a full
Postgres run, so the suite leaves behind no rows for the next one to read.

### The cross-process proofs

| Proof | Evidence |
|---|---|
| Revocation (item 2) | parent process 10107, child process 10694; the child accepted the live session through the production `require_session` gate, the parent revoked it, and the child refused it with "This session has been signed out." **5,113 ms** after the revocation, against a 30,000 ms bound |
| Shared limit (item 3) | two nodes, processes 10129 and 10130, one installation budget with a burst of 3: the first node took 2 requests, the second took 1, **3 in total from 10 attempts**; neither node exceeded the budget |
| Killed lease (item 4) | holder process 10158 acquired the lease; a competing node was refused while the holder lived; the holder was SIGKILLed and the slot became reusable **29,995 ms** later, against a 30,000 ms bound |

### The secret-absence proof

A provider was created through the production catalog with a key generated at
run time. The key was found in the node-local catalog in memory and in the
node-local catalog file, so the secret genuinely existed in the installation.
The control plane held the metadata and nothing else. Every base table in the
plane was scanned: **13 tables, 21 cells, 0 matches**. The `pg_dump` of the
schema was **19,876 bytes** and carried the `global_providers` definition and the
provider's non-secret name; it did not carry the key.

### A real cutover, not only a fixture

A server was started on a fresh data directory, stopped, and moved with `eggui
control migrate --to postgres --dsn postgres://localhost/eggui_h011_probe --flip`.
That measurement was schema 6, before H012–H014 added six tables; H018 corrects
the coverage gap it exposed. The copy reported twelve tables; the target held `roles` 2, `accounts` 1,
`account_schedule` 6, `server_settings` 1, `session_epoch` 1 and `rate_buckets`
1, matching the SQLite source, and the receipt and `control.env` were both mode
0600. A second run exited 1 with `target_not_empty`. Restarting the server on the
flipped configuration reported `"control_backend":"postgres"` at GET
/api/v1/readyz, and a later API request moved the Postgres bucket (599000 →
596240 thousandths) while the SQLite bucket and the SQLite file's modification
time were unchanged. `rollback-check` passed on the unchanged source, and its
unit test fails on an edited row.

## What is now true

- A session is cached per node for 30 seconds, and a revocation on another
  process is refused by this one in about five seconds: the epoch poll, not the
  cache TTL, is the binding bound.
- Two nodes share one rate budget, and neither can exceed it alone.
- A killed node's stream leases expire in 30 seconds and its slot is reusable.
- The provider claim cannot report a total that disagrees with the pending row.
- A cutover copies, verifies per table, receipts, and only then flips; a rerun
  refuses a non-empty target.
- The two backends are held to one suite, and a divergence between them fails a
  test rather than a review.

## Acceptance items

| # | Item | State |
|---|---|---|
| 1 | Both backends pass the same control contract suite | **proved**: one list of 25 checks, one runner per backend, 56/56 in both runs |
| 2 | A session revoked on one process is refused by a second within 30 s | **proved**: 5,113 ms, two operating system processes, the production gate |
| 3 | A rate limit set to a low value is shared by two processes; neither exceeds it | **proved**: two processes, 3 requests total from a budget of 3 |
| 4 | A killed process's SSE lease expires and is reusable within 30 s | **proved**: SIGKILLed holder, slot reusable 29,995 ms later |
| 5 | Cutover on a 10-account fixture preserves every row; rollback restores | **proved** for the fixture's per-table fingerprint, and measured again on a real cutover (the 2026-12-12 measurement was a 12-table schema-6 cutover; [H018](018-status.md) re-proves the copy, receipt and rollback at schema 9 with all eighteen tables and fails closed on an incomplete list or receipt) |
| 6 | Provider secrets are absent from every Postgres table and every dump | **proved**: 13 tables and 21 cells scanned, 19,876-byte dump inspected, no match |
| 7 | `readyz` reports the backend and round trip; unreachable returns 503 | **proved**, by the cutover and by the doctor's failing run |
| 8 | The SQLite single-host path still works | **proved**: the SQLite contract runner and the 1338-test server suite, and the default backend is still SQLite |

## H021 corrective reconciliation

**Session-cache outage.** `SessionCache::lookup` refreshed the shared epoch every five
seconds and propagated a failed `session_epoch` read with `?` before consulting the
cached row. A control-plane outage therefore failed every cached session within five
seconds instead of serving it until the 30-second TTL; the
"fail-open-for-existing-sessions" invariant in §4 was not met. H021
([closure record](021-status.md)) adds an epoch retry deadline, backs the epoch poll
off during an outage and serves an unexpired cached positive entry through epoch or
session read failures; a cached negative stays unauthenticated, and uncached or
expired tokens fail closed. Revocation remains bounded by the 30-second TTL.

**Through-router rate charge.** The router and the node's session gate both called
`check_account_request`, so one proxied request consumed two tokens and an account
with burst N was refused after about N/2 requests. H021 removes the router's account
check; the address budget remains enforced once at the router and the account budget
once at the node's session gate, for direct and proxied requests alike. The
shared-limit proof (two processes sharing one budget) and the cross-process
revocation proof stand unchanged.

## Divergences from the plan

1. **A lease is keyed by account and node**, not one row per account: one row
   per account would let a live node block a reconnect on another and would
   count a dead node's streams until expiry.
2. **The bucket keeps a refill rate and a burst as separate columns**
   (`refilled_at_ms`, `tokens_milli`): `requests_per_minute` is a refill rate,
   not a window size, and a fixed window would silently ignore it.
3. **The provider claim is a conditional INSERT ... RETURNING in the account's
   own database**, not an UPDATE on a control counter: the day's total derives
   from durable usage rows, and a counter would break the crash-visible pending
   claim.
4. **`--flip` writes a mode-0600 `control.env`** rather than setting the
   operator's environment, and refuses to replace a file that names another
   database.
5. **The copy engine lives in `eggui-control`**, because the Postgres pool is
   private there and `eggui-server` has no `sqlx` in its normal dependencies.
   `sqlx` is now a dev-dependency of `eggui-server`, for the proofs only.
6. **`accounts_to_service_among` uses `id = ANY($1)`**, and the provider journal
   and lock helpers take the data directory.
7. **A Postgres baseline, not a port of migrations 0001–0005**, and `sqlx` 0.8.6
   rather than 0.9.1: 0.9.1 declares MSRV 1.94.0 and this workspace pins 1.89.0.
8. **Doctor skips the SQLite control read under Postgres**: the retained file is
   the rollback target, not the live plane. Its per-account and descriptor checks
   still run from the on-disk roots, and the orphan comparison is skipped when
   the inventory could not be read.
9. **The builtin roles are seeded when a Postgres plane opens**, not only by the
   baseline: a baseline is applied once, and a plane created before the seed
   existed would otherwise stay broken.
10. **The contract suite is one runner per backend, not one test per check.**
    The test count falls (56 instead of 78) while the coverage rises, because
    twenty-five checks now run twice instead of once.

## Environment

Postgres 17.12 on port 5432 (`eggui_test`, local trust); MinIO on 9000, unused
until H014. Gates re-run on 2026-12-12 at `ae2e9d2` plus this commit.
