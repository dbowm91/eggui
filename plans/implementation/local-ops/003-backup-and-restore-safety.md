# Local Ops 003 — Backup and restore safety

Status: **closed** (implemented 2026-12-20). See [closure record](../../closure/local-ops/003-status.md).
Corrective pass prompted by the
[2026-12-19 production-readiness and interface review](../../research/2026-12-19-production-readiness-and-interface-review.md).
Local Ops M001 remains closed; this plan fixes defects found in its delivered backup/restore
pipeline. No schema change: `SCHEMA_VERSION` stays 53.

Repository baseline: commit `267ff9d` on branch `feat/auto-20261217-5706c8ba`, schema 53.
Source roadmap: [local-ops-roadmap](../../subsystems/local-ops-roadmap.md).
Applicable ADRs: [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md),
[ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md),
[ADR-0016](../../adrs/ADR-0016-local-asset-library.md).
Process: [planning process](../../003-planning-process.md) §2 and §5.

Primary class: data-safety corrective; no new backup format, no schema migration, no route or
UI change.

## 1. Objective

Make backup and restore safe at every supported data size: derive the restore entry limit from
the store's attachment quota so every valid backup can be restored, keep temporary snapshots and
archives private and cleaned up, make restore writes durable and fail loudly on sync errors,
introduce a restore journal with startup reconciliation so a crash between directory renames
cannot lose the existing data directory, and make rollback directories visible to the owner and
doctor.

## 2. Readiness and dependencies

HARD: none open.

INTERFACE: `crates/eggui-store/src/lib.rs` exports `ATTACHMENT_MAX_OBJECTS` (currently 512)
and the attachment storage layout (one `.blob` and one `.json` per referenced attachment);
`crates/eggui-server/src/local_ops.rs` owns backup, restore, doctor and the server lock.
[Persistence 003](../persistence/003-sqlite-connection-and-upgrade-safety.md) adds a shared
schema preflight that this plan's backup/restore/doctor call sites should use; both plans edit
`local_ops.rs`, so land Local Ops 003 first and let Persistence 003 add its preflight calls, or
coordinate the edit order explicitly.

SOFT: [Local Ops 002](002-dependency-and-release-hardening.md) updates the lockfiles only.

OPERATIONAL: tests run against temporary directories only. Do not point the schema-53 binary at
the owner's default data directory (`~/.local/share/eggui`, schema 66); the live server uses
`target/live-data` and must not be stopped or restored during development.

## 3. Inspected evidence and why existing tests missed it

- **The restore cap is below the valid archive size.** `restore` refuses an archive when
  `count > 600` (`crates/eggui-server/src/local_ops.rs:498-502`). A backup payload contains
  `eggui.sqlite3`, `manifest.json` and two files for every referenced attachment
  (`local_ops.rs:183-196`). The store quota allows 512 attachment objects
  (`crates/eggui-store/src/lib.rs:81`), so a legitimate near-quota archive has
  `512 × 2 + 2 = 1,026` entries. The byte cap (`MAX_ARCHIVE_BYTES = 16 GiB`,
  `local_ops.rs:17`) is above the 1 GiB attachment quota and is not the blocker. The constant
  600 was never derived from the store quota or covered by a quota-boundary round-trip test.
- **The backup snapshot temp file is not private by construction and cleanup is crash-prone.**
  The temp archive is already created with `set_private(&output)` and tar headers use mode
  0600 (`local_ops.rs:212-217,235`), so the published archive is owner-private. The snapshot,
  however, is created with `Connection::open(&snapshot)` in the backup destination's parent
  directory (`local_ops.rs:94,105-106`), which uses the process umask rather than a forced
  private mode. Snapshot cleanup runs only after the backup closure returns
  (`:258`), so a crash leaves a full copy of the database next to the chosen backup destination.
- **Restore has no fsync barrier and ignores sync failures.** `sync_directory` ignores open
  and sync errors (`local_ops.rs:789-793`). Staged files and the staging directory are not
  synced before the renames, and `restore` performs `rename(data_dir, rollback)` followed by
  `rename(stage, data_dir)` (`:284-303`). A crash in that window leaves `data_dir` absent;
  if the second rename fails, the compensating rename is best-effort only.
- **Rollback directories are untracked.** The successful restore returns the rollback path to
  the caller (`:304-308`); nothing later reconciles, reports or prunes it.
- **Why the M001 gates missed it.** The recorded M001 evidence covered ordinary round-trips,
  corrupt archives, lock refusal and schema guards on small fixtures. It did not build an
  archive at the attachment quota, did not inject a failure between the two renames, and
  accepted `sync_directory` as best-effort because the success path appeared to work.

## 4. Invariants and non-goals

- Keep backup consistency: SQLite online backup under the attachment barrier, SHA-256 manifest
  closure, tar path allowlist, duplicate/traversal rejection, schema validation, exclusion of
  provider config/secrets and refusal to publish an invalid archive.
- Keep restore's stopped-instance requirement: exclusive server lock must be held before any
  rename, journal write or recovery. Never restore onto a running database.
- Keep `FORMAT_VERSION = 1` and the existing archive layout so archives created before this
  change remain restorable. The journal is a sidecar in the data directory's parent, not inside
  the archive or the restored data directory.
- Never automatically delete a valid rollback directory. Cleanup of a successful restore's
  rollback is an owner decision after verification.
- Schema version and store behavior stay unchanged; no new archive byte limit below the
  attachment quota; no cloud/remote backup; no new restore mode that writes while a server runs.
- Do not claim protection against arbitrary filesystem corruption or hardware lies: the goal is
  correct fsync ordering and recoverable application-level crash windows.

## 5. Expected changes

- **Quota-derived entry limit:** define `MAX_RESTORE_ENTRIES = ATTACHMENT_MAX_OBJECTS * 2 + 2 +
  margin` (for example 1,056 with a small margin for format evolution), import the store
  constant instead of using 600, and document the derivation. Keep the manifest size cap and
  total uncompressed byte cap. Do not count directories or unexpected entries; the allowlist
  remains strict.
- **Private temp artifacts and cleanup:** keep the existing private temp-archive creation
  (`set_private`) and owner-private final archive permissions, and apply the same forced
  `0o600`/create-new mode to the snapshot on Unix (plus private permissions on any database
  sidecar files SQLite creates beside it). Use a drop guard and explicit cleanup so error/cancel
  paths remove the snapshot and temp archive; document that a hard crash can still leave
  mode-0600 dotfiles beside the destination, which the owner can remove after checking the
  backup destination.
- **Durable restore ordering:** fsync every extracted regular file, fsync the staging directory,
  fsync the parent after each directory rename, and propagate every open/sync/rename error as a
  failure. Replace best-effort `sync_directory` with an error-returning helper and use it for
  backup publication's parent sync too.
- **Restore journal and reconciliation:** write a private journal file beside the data directory
  recording a versioned state (prepared, old-moved, installed), staging path, rollback path and
  token; fsync the journal and parent before the first rename. Add
  `recover_interrupted_restore(data_dir)` that runs while the caller holds the exclusive server
  lock: it restores the rollback directory to `data_dir` when `data_dir` is missing, finishes
  or rolls forward a completed install when the staging directory is gone and `data_dir`
  exists, cleans the journal/staging, and refuses ambiguous states with an actionable error. Call
  it from `serve` before opening the store, from `restore` before staging, and expose an
  inspect-only report from `doctor` (doctor does not reconcile while the server holds the lock).
- **Rollback visibility:** `doctor` lists rollback directories and any restore journal in the
  data directory's parent, with guidance not to delete a rollback until the restored data has
  been verified. Keep rollback names tokenized and private. Document manual removal after
  verification.
- **Test hooks:** add internal restore/backup variants accepting failure-injection hooks used
  only by tests, covering failure before the first rename, between the renames, after the second
  rename, and during directory sync. Production commands call the no-hook variant.

## 6. Ordered work packages

### WP1 — Quota-derived restore entry limit and boundary tests

Changes: replace the literal 600 with a constant derived from
`eggui_store::ATTACHMENT_MAX_OBJECTS` (plus manifest/database and a small documented margin);
keep the byte and manifest caps. Add tests that build an archive with the maximum attachment
count (512 pairs of tiny files plus database and manifest, 1,026 entries) and restore it, and
that an archive above the derived limit is still rejected.

Acceptance evidence: the near-quota archive extracts, validates and restores its attachment
files byte-for-byte; the over-limit archive is refused with the existing error; path traversal,
duplicate path, non-file entry and bad manifest tests still fail closed. A source check or test
asserts the limit is derived from the store quota so a future quota change cannot silently
diverge.

### WP2 — Private backup temporaries and reliable cleanup

Changes: retain the existing private temporary-archive/final-archive behavior, create the
snapshot with `0o600`/create-new semantics, ensure SQLite sidecars are private, and wrap
temporary paths in a drop guard with explicit cleanup on both success and failure. Keep normal
cleanup from masking the original backup error.

Acceptance evidence: on Unix, snapshot and temp archive have mode 0600 while backup runs and the
published archive is owner-private; injected failure after snapshot creation leaves no snapshot
or temp archive behind; a pre-existing destination still causes refusal without overwriting it;
the archive remains a valid gzip tar verified by the manifest and integrity check.

### WP3 — Durable restore with fsync and error propagation

Changes: sync each validated staged file and the stage directory before any rename; make
`sync_directory` return `Result` and propagate errors; sync parent after each rename; apply
the same error-returning helper to backup publication's parent sync (`local_ops.rs:255`);
ensure a failed sync leaves the staging directory cleaned up (or journaled) and the old data
directory intact when possible.

Acceptance evidence: injected sync failure returns an error and does not report success;
staged data is synced before the first rename (verified by ordering hook); on the normal path,
old data is moved to rollback, new data is installed, the parent is synced and the rollback path
is returned; archive validation and manifest removal still occur before renames.

### WP4 — Restore journal, startup reconciliation and rollback visibility

Changes: implement the journal state machine and `recover_interrupted_restore` under the
exclusive server lock; call reconciliation during `serve` startup before store initialization
and at the start of `restore`; make `doctor` report journals and rollback directories
without mutating a running data directory; document manual rollback cleanup.

Acceptance evidence: simulated crashes at every transition recover without data loss —
crash after `data_dir → rollback` restores the old data directory; crash after
`stage → data_dir` keeps the new data directory and leaves the rollback; a crash after a
journal write but before any rename removes the stale journal/stage cleanly. Reconciliation is
idempotent and refuses when the server lock is held by another process. `doctor` output names
the rollback directory after a successful restore.

### WP5 — Failure-injection tests and operational documentation

Changes: add deterministic test hooks and focused tests for WP1–WP4, update the backup/restore
runbook in `docs/local-operations.md` (near-quota guarantees, private temp files, interrupted
backup cleanup, journal recovery, rollback retention, doctor output) and refresh the local-ops
roadmap/registry when work lands.

Acceptance evidence: all new tests pass alongside existing backup/restore/doctor tests; docs
describe both automatic recovery and the owner's manual rollback removal step.

## 7. Crash, cancel, error and concurrency semantics

- **Backup:** the shared attachment barrier and snapshot remain as today. A normal error or
  cancellation cleans temp files via the guard; a hard kill may leave mode-0600 temp dotfiles
  beside the destination, but never a published archive or a world-readable snapshot. A crash
  never publishes a partial archive because publication remains a final atomic rename/link
  after manifest completion.
- **Restore:** the exclusive server lock serializes restores and blocks recovery while a server
  is running. Every state transition is journaled and fsynced before the rename it describes.
  An error during staging or validation deletes staging and leaves the current data directory
  untouched. An error between renames attempts immediate rollback and, if that fails, leaves the
  journal and rollback in place for next-start reconciliation. A hard kill is recovered by the
  next `serve` or `restore` under the exclusive lock.
- **Concurrency:** dirty-restore recovery never runs in parallel with a live server or another
  restore; the server lock is acquired first. Doctor is read-only and may report a journal while
  a server holds the lock. No change to backup's snapshot/attachment-barrier concurrency rules.

## 8. Migration and compatibility

No schema or archive-format change. Existing archives remain valid; the new entry limit accepts
all previously accepted archives plus valid near-quota backups. The journal and recovery helper
are new behavior around the existing pipeline; an older binary that encounters a crash-window
missing `data_dir` still cannot recover automatically, so the release notes/runkit must state
that interrupted restores are recovered by the new binary's `serve`, `restore` or `doctor`
guidance. The Persistence 003 schema preflight will slot into the same `local_ops.rs` call
sites; sequence that integration after this plan lands to avoid conflicting edits.

## 9. Required tests

- Focused: near-quota archive (512 attachment pairs) restore round-trip; above-limit rejection;
  mode-0600 temp snapshot/archive checks; cleanup after injected backup failure; restore
  validation negatives preserved (manifest checksum mismatch, tar traversal, duplicate path,
  non-file entry, newer schema, corrupt DB); fsync error propagation; failure injection at each
  journal transition; recovery from each simulated crash state; idempotent recovery; server-lock
  refusal for restore and recovery; doctor listing of journal/rollback; no auto-deletion of
  rollback.
- Broad: `cargo test -p eggui-server` backup/restore/local-ops tests,
  `cargo test --workspace --all-targets -- --test-threads=1`, clippy and fmt. Browser gates are
  not affected, but the ordinary workspace gate still runs before closure.
- Operational: a scripted backup/restore smoke on a temporary data directory with a small file
  and an interrupted-restore fixture; confirm no secrets are present in the archive manifest
  listing. Never run restore against `target/live-data` or the owner's default data directory.

## 10. Verification commands

These are **planned commands**, not executed by this review.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server local_ops -- --test-threads=1
cargo test --workspace --all-targets -- --test-threads=1
# manual smoke against isolated temporary paths (never target/live-data or ~/.local/share/eggui)
target/debug/eggui backup /tmp/eggui-test-backup.tar.gz --data-dir /tmp/eggui-test-data
target/debug/eggui restore /tmp/eggui-test-backup.tar.gz --data-dir /tmp/eggui-test-restore
target/debug/eggui doctor --data-dir /tmp/eggui-test-restore --config-dir /tmp/eggui-test-config
```

Record the exact test names, temporary paths and command outputs in the closure record.

## 11. Documentation updates

- `docs/local-operations.md` backup/restore section: quota-derived entry support, private temp
  artifacts, cleanup and crash leftovers, journal recovery on next start/restore, rollback
  retention and manual removal, doctor output.
- [Local Ops roadmap](../../subsystems/local-ops-roadmap.md), `plans/registry.md` and closure
  record `plans/closure/local-ops/003-status.md` when work lands.

## 12. Acceptance criteria

- A valid archive at the 512-attachment quota (1,026 entries) restores completely; the entry
  limit is visibly derived from the store quota and an over-limit archive is still refused.
- Backup snapshot and temp archive are private (mode 0600 on Unix) and are removed on normal and
  error paths; a crash cannot expose a world-readable snapshot.
- Restore fsyncs staged data and parent directories, propagates sync failures, and never reports
  success when a durability step fails.
- Simulated crashes at every rename/journal boundary recover to either the complete old data
  directory or the complete new one with the rollback retained; recovery is lock-protected and
  idempotent.
- Doctor reports rollback directories and journals; no rollback is silently deleted.
- Existing backup/restore/doctor tests and full workspace gates pass; schema remains 53.

## 13. Stop conditions

Stop and re-plan if reconciliation cannot be made safe under the existing server lock, if the
archive format must change to carry recovery data, if any supported target lacks directory fsync
semantics relied upon, or if the near-quota test cannot be built without changing attachment
storage layout. Do not weaken manifest/validation checks to make a test pass. Do not touch the
live data directory or owner configuration during testing.

## 14. Closure evidence and handoff notes

Record in `plans/closure/local-ops/003-status.md`: commits, focused and broad test commands and
results, near-quota archive entry count and restored byte comparison, failure-injection matrix,
temp-file permission evidence, journal recovery outcomes, doctor output, docs updates and any
remaining risk. Update the roadmap and registry in the same change.

Handoff: after this lands,
[Persistence 003](../persistence/003-sqlite-connection-and-upgrade-safety.md) adds its
schema-version preflight to the backup/restore/doctor paths; coordinate that integration so the
two plans' edits to `local_ops.rs` do not overlap.
