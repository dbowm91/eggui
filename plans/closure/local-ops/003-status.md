# Local Ops 003 Closure — Backup and restore safety

> **Reconciliation gate note (2026-12-21):** on the merged tree (schema 78) the full Chromium suite is green — **320 tests, 319 passed, 1 skipped, 0 failed** — superseding the red-suite sentence below. This plan's own diff changes no schema; migrations 0072–0078 arrive with the merged Space memory line.

Status: **closed** (2026-12-20)

Plan: [Local Ops 003 — Backup and restore safety](../../implementation/local-ops/003-backup-and-restore-safety.md)
Roadmap: [Local operations roadmap](../../subsystems/local-ops-roadmap.md)
Baseline: commit `267ff9d`, schema 53. Implementation is in the uncommitted working tree; no commit or push was made. No schema, archive-format, route or UI change was introduced.

## Requirements and evidence

| Requirement | Evidence | Result |
|---|---|---|
| Derive the restore entry limit from the store attachment quota | `crates/eggui-server/src/local_ops.rs` defines `MAX_RESTORE_ENTRIES = ATTACHMENT_MAX_OBJECTS * 2 + 2 + 30` using the store's `ATTACHMENT_MAX_OBJECTS = 512`, giving 1,056 entries. `near_quota_archive_restores_all_attachment_pairs` builds 512 attachment pairs plus database and manifest (1,026 entries), restores and compares bytes; `archive_above_derived_restore_entry_limit_is_refused` rejects an above-limit archive. Existing manifest-checksum, traversal, duplicate-path, non-file-entry and corrupt-database tests still pass. | Passed |
| Keep backup temporaries private and clean up on failure | Snapshot and temporary archive creation use private `0o600`/create-new semantics and a drop guard; `backup_failure_cleans_private_snapshot_and_archive_temporaries` injects a failure after snapshot creation and asserts no snapshot or temporary archive remains. A pre-existing destination is still refused without overwrite. The private hard-link publication path remains atomic. | Passed |
| Make restore durable and propagate errors | `sync_extracted_file`, `sync_staged_tree` and `sync_directory` return errors; restore syncs every staged file and directory before the first rename and syncs the parent after each rename. `restore_orders_sync_and_journal_transitions_and_retains_rollback` observes the ordering and retained rollback; `restore_failure_boundaries_reconcile_to_old_or_complete_new_data` injects each hook point, including the directory-sync step, and checks the resulting directory state. Backup publication's parent sync uses the same error-returning helper. | Passed |
| Recover interrupted restores under the exclusive server lock | A private versioned journal is written and fsynced before the first rename, recording `prepared`, `old-moved` and `installed` with stage/rollback/token paths. `recover_interrupted_restore` runs from `serve` before store initialization and from `restore` before staging, restores the rollback when the data directory is missing, completes or cleans up an installed restore, removes stale journals/staging when safe, and refuses ambiguous states. It runs only after acquiring the exclusive server lock. | Passed |
| Expose rollback/journal state in doctor without deleting it | `doctor` reports any interrupted restore journal and lists tokenized private rollback directories with manual-removal guidance. The isolated package smoke restored a backup, exited with the rollback path reported and kept the rollback directory available for inspection; no automatic deletion occurs. | Passed |
| Add failure-injection tests and operational documentation | Focused tests cover near-quota restore, over-limit refusal, private temporaries and cleanup, sync/journal ordering, crash boundaries and live-server lock refusal. `docs/local-operations.md` documents the quota-derived limit, private temporaries, crash leftovers, journal recovery, rollback retention, manual removal and doctor output. | Passed |

## Verification

```text
cargo fmt --all -- --check
  passed.

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed.

cargo test --workspace --all-targets --locked -- --test-threads=1
  7 test binaries; 1,305 passed, 0 failed, 7 ignored. This includes the
  local_ops backup/restore/journal tests named above.

EGGUI_SMOKE_PORT=46189 scripts/package-smoke.sh target/debug/eggui
  passed (temporary data/config directories only):
  EggUI doctor: all checks passed
  backup outcome=ok
  restore outcome=ok
  Restore completed. Previous data is preserved at .../.eggui-rollback-data-...
  warning preserved restore rollback at ...; verify restored data before manual removal
  EggUI doctor: all checks passed
  Package smoke passed: embedded UI, health, chat persistence, backup, restore, restart.
```

The smoke used a fresh temporary directory and did not touch `target/live-data`, the owner's default data directory or the live server at `http://127.0.0.1:4173`. The web unit/check/build gates pass; the repo-wide Chromium suite is red for unrelated browser tests recorded in the [Chat M010 closure](../chat/010-status.md). This plan changes no browser code.

## Known limits and risks

- A hard kill can still leave private mode-0600 dotfiles or a journal beside the destination; the next `serve`, `restore` or `doctor` reports or reconciles them. Ambiguous states are preserved for manual inspection rather than guessed.
- Restore rollback directories are intentionally not auto-deleted. The owner must verify restored data and remove them manually.
- An older binary cannot recover an interrupted restore written by this version; the new binary's `serve`, `restore` or `doctor` must be used.
- The operational smoke used `target/debug/eggui`, not a signed release archive. Release packaging remains under Local Ops 002/Coding 007.
- No schema or archive-format migration is needed; existing archives remain valid.

**Closed.** The backup/restore safety requirements, focused tests, full Rust gates, operational smoke and documentation are in place.
