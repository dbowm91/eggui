# Local Ops Milestone 001 — Local installation, safe backup/restore and release

Status: closed

Repository baseline: `fc5e5a9627e8ee591f0709adc93d44ec7c62b302` (Foundation, Provider, Persistence M001/M002, Chat M001/M002, Attachments M001 and Integration M001 are closed; Local Ops M001 is the active plan).

Source roadmap: `plans/subsystems/local-ops-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, governance `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`.

Primary class: capability

## 1. Objective

Make EggUI a reliable personal self-hosted application: one binary with embedded frontend, discoverable private data directories, guarded startup/config, safe upgrades, consistent backups/restores and tested release packages.

## 2. Readiness and dependencies

HARD: Foundation M001, Persistence M001 and Chat M001 are closed. SOFT: Provider M001 config shape is finalized. OPERATIONAL: platform-specific end-to-end smoke must precede each platform support claim.

## 3. Current implementation evidence

The loopback Rust binary serves embedded compiled assets and rejects non-loopback binds. Config/data paths have XDG and environment overrides, SQLite migrations are versioned, private permissions are applied, and attachments plus optional Eggsearch evidence now persist locally. There are no CLI diagnostics, consistent archive backups, restore pipeline, release workflow, or support matrix. A raw copy of the live WAL database and object directory is not a verified backup strategy.

## 4. Invariants that must not regress

Runtime Node/Python-free; no world-readable provider keys; backup covers consistent DB and referenced attachments; incomplete archive not published; restore validates against manifest/version and is never applied onto running DB; non-loopback bind rejected; no unsupported platform claims.

## 5. Scope

IN: serve/doctor/config-path/backup/restore CLI, user data path layout, checksums and backup manifests, stable UI asset embedding, graceful shutdown, platform install docs and CI release artifacts, upgrade/migration tests. OUT: container orchestration, auto-ACME, public internet service, cloud backup, automatic provider installation, desktop OS GUI bundles.

## 6. Required production changes

Use OS-specific config/data/cache dirs, well-defined override env/CLI flags and restricted keyfile permissions; CLI `eggui serve`, `eggui doctor`, `eggui backup`, `eggui restore` (names may adapt with docs). Bundle compiled Svelte assets at release build without dev server. Backup uses SQLite online backup API or equivalent transaction-consistent mechanism plus an attachment consistency barrier/versioned manifest (pin objects during copy), checksum validation, temp artifact+atomic publication, and restore-only-while-stopped with fallback/rollback. Never archive plaintext provider secrets by default. CI builds reproducible locked Rust and pinned Node frontend and checks docs/local archive restore on each qualified target.

## 7. Ordered work packages

### Work package A — CLI and directories

Required changes: Create local first-run setup and doctor, config migration and strict secret permissions, static bundle installation checks, startup from arbitrary working directory.

Acceptance evidence: Clean machine runs binary with no Node; secure defaults and functional health/connection diagnostics.

### Work package B — backup/restore pipeline

Required changes: Implement SQLite-consistent snapshot, attachment reconciliation/checksum manifest, stopped-instance guarded restore, destination version validation and explicit rollback.

Acceptance evidence: Concurrent chat writes during backup yield either a consistent recoverable archive or a failed no-publish result; restore matches source conversation graph.

### Work package C — release qualification

Required changes: CI artifact matrix for actually supported macOS arm64 and Linux x86_64/aarch64, installer/checksum, upgrade tests, reduced environment smoke and footprint measurement.

Acceptance evidence: Downloaded artifact starts, serves UI, sees prior chats after update and passes backup roundtrip; unsupported targets clearly marked.

## 8. Failure, cancellation, restart and contention semantics

If migrations fail, preserve original DB and refuse startup with recovery guidance. If backup is interrupted, no valid final archive is advertised. Restore refuses running instance/unsupported schema/integrity mismatch. Provider/Eggsearch outages cannot break launch. Bind refusal must happen before socket exposure.

## 9. Compatibility and migration

Upgrade test uses fixtures from every shipped schema; preserve existing messages/branch tips and attachment references. Backup manifest includes app/schema version and checksums, excluding credentials unless separately explicit and protected.

## 10. Required tests

CLI argument/config/path tests, filesystem permissions and symlink cases, hot backup with concurrent writes, failed archive cleanup, restore to clean dir, corrupt manifest, schema-upgrade rollback, release artifact smoke without Node/Python, target hardware measurements where claimed.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run. Run the focused suites as the workspace introduces them, then the broad gate; document environment exceptions.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
# package each advertised target, run binary and backup/restore smoke
```

## 12. Documentation updates

README install/upgrade, security posture, data paths, CLI reference, backup/restore runbook, support matrix, CI workflow and registry.

## 13. Acceptance criteria

User downloads binary, starts local browser chat without build tools, creates chats, exports consistent backup, restores on a fresh host and upgrades without data loss or secret leakage.

## 14. Stop conditions

No backup release if database and attachment point-in-time consistency is unproven. No support badge without executed target test. No automatic remote exposure or privileged install.

## 15. Closure evidence required

Artifact hashes, platform/run results, fresh install and upgrade browser smoke, backup/restore comparison, privacy review and footprint measurements, commands and remaining blockers.

## 16. Handoff notes

Release hardening should not broaden the scope into product-wide feature parity or multi-user administration.

When code lands, update the source roadmap, this plan's status, `plans/registry.md`, and create `plans/closure/local-ops/001-status.md` only after evidence has been gathered. Reassess the repository baseline and guard unrelated owner changes.

Closure evidence: `plans/closure/local-ops/001-status.md`. Linux x86_64, Linux aarch64 and macOS arm64 passed native package qualification in workflow run 41692343329. Windows remains unsupported and unclaimed.
