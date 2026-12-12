# Content-plane HA spike — measured evidence

Date: 2026-12-12. Repository: /Users/davidbowman/projects/eggui, HEAD 69e13571743d1631a2126afe4187d0aa64789167, with pre-existing dirty work preserved. This is a planning/evidence note; no product code changed.

Related: [H015](../implementation/hosting/015-content-plane-ha-spike.md), [ADR-0048](../adrs/ADR-0048-content-plane-high-availability-criteria.md), [H012](../implementation/hosting/012-account-placement-routing-and-node-lifecycle.md), [H006](../implementation/hosting/006-capacity-instrumentation-and-load-harness.md).

## Decision summary

Keep option C (per-account SQLite and H012 backup/import) as the supported default. The evidence is not sufficient to authorize either production WAL shipping or a Postgres content-store migration. Option A's measurements are a local, deliberately simple Python snapshot/WAL-file copier, not Litestream or a production replication path. Option B's prototype validates a basic tenant/RLS/query shape only. A follow-up with a representative corpus and a second host is required before claiming an HA RPO/RTO.

## Host, corpus and protocol

Host: Apple M4 Pro, 14 CPUs, 25,769,803,776 bytes RAM, macOS 26.6.2 (25G83), 314 GiB free at inspection; SQLite CLI 3.51.2, Python 3.14.2. The benchmark harness and SQL prototype ran in Cargo's debug profile. H006 requires a release build for capacity baselines, so these are spike observations, not H006 capacity results.

The 1-GiB target corpus closed at 1,067,376,640 bytes (588 runs, 256 conversations; 48.496 s to generate). The 10-GiB target closed at 10,733,883,392 bytes (5,922 runs, 256 conversations; 270.348 s to generate). Both use the real eggui-store, with each generated user message containing a 900,000-character repeated-x body. This is intentionally synthetic and exceptionally compressible; it does not represent normal tenant content. A single high-entropy/attachment corpus was not generated.

Commands were run from the repository root. The disposable files were under target/ha-spike and are removed at closure.

~~~sh
CARGO_TARGET_DIR=/Users/davidbowman/projects/eggui/target cargo run --manifest-path target/ha-spike/Cargo.toml -- generate target/ha-spike/corpus/accounts/acct-1g 1073741824 synthetic-1g
CARGO_TARGET_DIR=/Users/davidbowman/projects/eggui/target cargo run --manifest-path target/ha-spike/Cargo.toml -- generate target/ha-spike/corpus/accounts/acct-10g 10737418240 synthetic-10g
CARGO_TARGET_DIR=/Users/davidbowman/projects/eggui/target cargo run --manifest-path target/ha-spike/Cargo.toml -- query target/ha-spike/corpus/accounts/acct-1g/eggui.sqlite3 5
CARGO_TARGET_DIR=/Users/davidbowman/projects/eggui/target cargo run --manifest-path target/ha-spike/Cargo.toml -- query target/ha-spike/corpus/accounts/acct-10g/eggui.sqlite3 5
CARGO_TARGET_DIR=/Users/davidbowman/projects/eggui/target cargo run --manifest-path target/ha-spike/Cargo.toml -- streams target/ha-spike/streams/off 10 off
CARGO_TARGET_DIR=/Users/davidbowman/projects/eggui/target cargo run --manifest-path target/ha-spike/Cargo.toml -- streams target/ha-spike/streams/on 10 on target/ha-spike/shipper.py
CARGO_TARGET_DIR=/Users/davidbowman/projects/eggui/target cargo run --manifest-path target/ha-spike/Cargo.toml -- drill target/ha-spike/drill /Users/davidbowman/projects/eggui/target/ha-spike/shipper.py
EGGUI_CONFIG_DIR=/Users/davidbowman/projects/eggui/target/ha-spike/config target/debug/eggui backup --account acct-1g --out target/ha-spike/backups/acct-1g.tar.gz --data-dir target/ha-spike/corpus
EGGUI_CONFIG_DIR=/Users/davidbowman/projects/eggui/target/ha-spike/restore-config target/debug/eggui account import --bundle target/ha-spike/backups/acct-1g.tar.gz --account acct-1g --data-dir target/ha-spike/restore
CARGO_TARGET_DIR=/Users/davidbowman/projects/eggui/target cargo run --quiet --manifest-path target/ha-spike/Cargo.toml -- setup-control target/ha-spike/corpus acct-10g
EGGUI_CONFIG_DIR=/Users/davidbowman/projects/eggui/target/ha-spike/config /usr/bin/time -p target/debug/eggui backup --account acct-10g --out target/ha-spike/backups/acct-10g.tar.gz --data-dir target/ha-spike/corpus
EGGUI_CONFIG_DIR=/Users/davidbowman/projects/eggui/target/ha-spike/restore-config-10g /usr/bin/time -p target/debug/eggui account import --bundle target/ha-spike/backups/acct-10g.tar.gz --account acct-10g --data-dir target/ha-spike/restore-10g
~~~

A backup command with --config-dir was rejected as an unknown option; the successful backup used the explicit EGGUI_CONFIG_DIR scratch override. No user config or data directory was used.

## Measurements

| Option / workload | Observed result | Interpretation / limits |
|---|---|---|
| C — H012 backup, ~1 GiB | 126.15 s wall; H012 reported 3 files and 1,067,409,408 bytes; output archive 3,490,454 bytes. | Actual per-account EggUI backup command. It overlapped the 10-GiB corpus writer for part of the run; treat as a loaded observation, not an isolated throughput figure. |
| C — H012 backup, ~10 GiB | 1,264.65 s wall; H012 reported 3 files and 10,733,916,160 bytes; output archive 34,587,437 bytes. | Actual per-account H012 backup on the synthetic repeated-x corpus. Its exceptional compressibility makes archive size unrepresentative of normal content. |
| C — H012 import, ~1 GiB | 42.10 s wall; reported 3 files verified and content schema v71; restored DB 1,067,376,640 bytes. | Actual account-import verification and restore on the same host/local disk. It excludes network transfer, failure detection, service restart and second-host variance. |
| C — H012 import, ~10 GiB | 408.44 s wall; reported 3 files verified and content schema v71; restored SQLite DB 10,733,883,392 bytes. | Actual account-import and restore on the same host/local disk using the synthetic repeated-x corpus. It excludes network transfer, failure detection, service restart and second-host variance. |
| C — RPO | Not measured. | The backup schedule/interval was not running. RPO remains the chosen schedule interval, not the 42.10-s import duration. |
| C — conversation list / FTS | At 1 GiB: 256 conversations, 6 pages, list 0.007190 s; 5 FTS calls, 250 returned rows total, 9.817758 s. At 10 GiB: list 0.008149 s; 5 FTS calls, 250 rows total, 89.168765 s. | Debug direct-store harness; one run per size. FTS query time is total for five repetitions, not per-request percentiles. Repeated-x text is an extreme FTS corpus. |
| A — 50 streams, no copier | 13,363 completed runs / 10 s (1,336.3/s); peak WAL 31,497,624 bytes. | Seven per-account SQLite DBs, 50 concurrent actors, eight-active-run cap per DB; direct store, no provider or HTTP. |
| A — 50 streams, copier on | 12,466 / 10 s (1,246.6/s); peak WAL 36,544,624 bytes; reported 6,229,133,144 copied bytes, 582,562,039 B/s. | 6.7% fewer completions versus the single off run. The copier repeatedly copied complete WAL/SHM files and periodically made SQLite backup snapshots; its byte counter is copy-work, not unique WAL or network egress. No repeated trials or release build. |
| A — kill/restart and stale-snapshot drill | Agent kill/restart recovered the resume marker. Snapshot-to-last-commit gap 0.181 s; local snapshot copy + Store open 0.048369 s. Restored 4/24 message rows and 4/24 events: 20 message rows and 20 event rows were absent (10 lost runs). The final source run had sequence 2 and no restored events; its final message was absent. | The agent was stopped before the ten source writes. This proves the toy snapshot's measured loss, not continuous WAL application or two-host failover. RPO is last completed snapshot to last source commit; RTO is local copy/open only. |
| B — PostgreSQL prototype | A 215-line scratch SQL prototype ran on local PostgreSQL 17.12. Ten tenant-scoped tables, forced RLS policies, ten prepared query shapes, read isolation and cross-tenant write rejection all passed. | Not a content-store port or benchmark. The prototype's app.tenant_id GUC is trusted application context; a shared DB role able to issue arbitrary SQL can set a custom GUC, so this alone is not a security boundary. |

The ten code-inspection query shapes in B were create_conversation, list_conversations, search_messages, begin_run, get_run, append_event, events_after, get_message, register_attachment and attachment_meta. “Hot” means selected from H006's instrumented paths and inspection; there is no measured ranking.

### 10-GiB H012 archive and import

The 10-GiB corpus was generated and queried; its actual H012 backup completed in 1,264.65 s wall. H012 reported 3 files and 10,733,916,160 bytes, and the archive is 34,587,437 bytes. The matching H012 import completed in 408.44 s wall; H012 reported 3 files verified and content schema v71, and the restored SQLite DB was 10,733,883,392 bytes. The 50-GiB account tree and restore were not attempted. If a 50-GiB estimate is needed for scheduling only, linear scaling from this 10-GiB import implies about 34.0 minutes (408.44 s / 9.997 GiB × 50); this is an arithmetic extrapolation, not a forecast or SLO, because the synthetic corpus and same-host setup are unrepresentative.

## Option B effort and isolation review

Current source evidence: eggui-store/src/lib.rs is 41,767 lines and SCHEMA_VERSION is 71; the 2026-12-07 readiness note describes 91 CREATE TABLE statements, while ADR-0048 cites 66 migrations and 41,448 lines. These are different source snapshots/counting bases and were not reconciled. The current store source has no tenant_id occurrence and contains 344 self.call( dispatch sites. Test annotations in eggui-store are 271 in lib.rs plus 156 in auxiliary source modules (427 total; counted, not run). The dedicated account isolation suite has 12 tests in accounts/isolation.rs and 11 in accounts/leak_matrix.rs (23 total; counted, not run).

For a row-level Postgres design, the minimum reproof inventory is all 344 store dispatch/query paths, every table and migration in the 71-version schema, plus all 427 store tests and the 23 existing account-isolation tests. The 215-line prototype covers only ten tables and ten query shapes; it does not reduce that full-port inventory. Schema-per-tenant changes the predicate count but still requires reproof of pooled connections, migrations, cross-account worker paths, attachments, backups and search.

Preliminary full-port estimate: 26–41 engineer-weeks, approximately ±50%, with one senior Rust/Postgres engineer and test/review support. This is a code-inspection estimate, not a bid or measurement:

| Work | Estimate |
|---|---:|
| Schema/types and migration chain | 4–6 engineer-weeks |
| Query/transaction port (344 dispatch sites; ten representative shapes first) | 8–12 |
| FTS5, triggers, JSON behavior and search parity | 4–7 |
| Tenant context, RLS/pool safety and isolation review | 4–6 |
| Port/re-run existing tests, migration/rollback and deployment gates | 6–10 |
| Total | 26–41 engineer-weeks |

The prototype does not establish Postgres write throughput, RPO/RTO, FTS equivalence or migration compatibility. No content-store code was changed.

## Recommendation and omissions

Retain C as the default while making the backup interval an explicit operational RPO. Do not deploy the scratch A copier. Reconsider A only with a production-grade WAL shipper, remote object/standby target, crash/restart replay, fencing/single-writer proof and a representative corpus. Reconsider B only after an accepted migration plan funds the full estimate and the full test/isolation parity gate.

Not measured: 50-GiB corpus/restore, representative high-entropy content or attachments, second host/network, production-grade shipping, scheduled-backup RPO, release-profile 50-stream effect, steady-state WAL growth, Postgres performance, restore-under-live-load, and repeated-run variance. A data-plane RPO/RTO claim must not be inferred from the local toy values above.

Final repository status is reported by the closure handoff. The workspace was already dirty before this spike; those existing changes are preserved.
