# Local Ops M001 closure — local installation, backup/restore, and release

Status: closed (support claim limited to the target qualified below)

Plan: [Local Ops M001](../../implementation/local-ops/001-local-install-and-backups.md)  
Roadmap: [local operations roadmap](../../subsystems/local-ops-roadmap.md)  
Repository baseline: `fc5e5a9627e8ee591f0709adc93d44ec7c62b302` (working tree implementation; no commits were created during this execution)
Implementation commits: none; changes remain in the shared working tree.

## Delivered

- CLI commands `serve`, `doctor`, `backup`, and `restore`, with CLI, environment, XDG, home, and working-directory path resolution documented. CLI data/config paths override environment settings.
- Startup enforces loopback binds, private data/config/attachment directories, a per-data-directory server lock, and serialized attachment reconciliation.
- `doctor` checks directory types and permissions, embedded UI assets, SQLite integrity, referenced attachment bytes and sidecar checksums, provider settings format/mode and missing key environment variables, plus optional Eggsearch endpoint configuration.
- `backup` uses SQLite's online backup API and a cross-process shared attachment barrier. Upload, delete, and startup reconciliation acquire the corresponding exclusive lock. Archives contain the database snapshot, referenced attachment objects/sidecars, schema/app versions, and SHA-256 manifest; provider configuration and secrets are excluded.
- Backup writes to a private temporary sibling, flushes it, then publishes with a no-overwrite hard link. Failures remove temporary output and never advertise an incomplete archive.
- `restore` refuses a live server lock. It extracts only regular, allow-listed paths into a private staging directory and validates archive size/count, manifest, hashes, schema, SQLite integrity, attachment references, metadata, and object checksums before installation. Existing data is preserved in a sibling rollback directory.
- All outstanding SQLite migrations now run in one transaction. A failed migration leaves the prior schema version and database integrity intact.
- Rust 1.89.0 and Node 20.19.1 are pinned. A release workflow runs native Linux x86_64/aarch64 and macOS arm64 packaging, tests, package smoke, checksums, and publishes assets on version tags.
- Install, upgrade, security, backup/restore, CLI, and actual support status are documented in [local operations](../../../docs/local-operations.md). The extracted release package includes the binary, license, README, example config, and operations runbook.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| Private first-run paths and useful diagnostics | Manual `doctor` on a clean path and on restored data; directory and file permissions reported private. Configuration references are diagnosed without exposing values. |
| Static bundle with no runtime Node/Python | Release binary and extracted tarball served the embedded HTML and health endpoint. Package smoke used only the binary, shell, and curl. |
| Loopback-only startup and process exclusion | Existing loopback rejection unit tests pass. Restore-lock test refuses an active server; manual restore against a running release server returned the same refusal. |
| Concurrent, consistent backup | `online_snapshot_remains_valid_during_concurrent_chat_writes` writes 40 conversations during online backup, restores it, and verifies SQLite integrity and coherent conversation count. Manual backup also succeeded while the release server was running. |
| Attachment/DB point-in-time consistency | Store-backed archive round trip restores a referenced attachment and verifies data. Missing referenced objects fail without a published archive. Cross-process attachment locks bracket upload/delete and backup. |
| Manifest, archive and rollback safety | Tests reject checksum mismatch, malformed gzip archive, missing objects, and symlink data paths. Existing destination sentinel remains intact after rejected restore. Successful restore preserves the prior directory at its printed rollback path. |
| Migration rollback and upgrades | Legacy schema v1 upgrades to current schema while retaining messages; an intentionally conflicting v2 migration rolls back all schema changes and leaves `user_version=1` with `integrity_check=ok`. |
| Browser/packaged experience | Existing full Playwright suite: 8 tests passed, including desktop/mobile layout and embedded shell. Extracted release archive passed `scripts/package-smoke.sh`. |
| Target qualification | Local environment: Linux x86_64. Native release binary: 13.4 MiB. Compressed package: 6.4 MiB, SHA-256 `1882172acd0adb6fca1d038f21cb557b8d8e09da3221c4ffcc7b3507e27462fd`. Idle RSS measured at 11,604 KiB about 12 seconds after startup on this host. |

## Verification

- `rtk cargo fmt --all` — passed.
- `rtk cargo test --workspace --all-targets --locked -- --test-threads=1` — 50 tests passed across 4 suites.
- `rtk cargo clippy --workspace --all-targets --locked -- -D warnings` — passed.
- `rtk npm --prefix web ci` — passed; npm reported 3 low-severity dependency advisories.
- `rtk npm --prefix web run check` — 0 errors, 0 warnings.
- `rtk npm --prefix web run test` — 3 tests passed.
- `rtk npm --prefix web run build` — passed; Vite reports the 799.64 kB JS chunk above its advisory 500 kB threshold.
- `rtk npm --prefix web run test:e2e` — 8 tests passed.
- `rtk cargo build --locked --release -p eggui-server` — passed with pinned Rust 1.89.0.
- `rtk scripts/package-smoke.sh target/release/eggui` — passed.
- Native archive creation, extraction, checksum, and smoke — passed; see package hash above.
- Live release-server smoke — served health/UI, backed up while running, refused restore until stopped, restored, passed `doctor`, and served the saved conversation after restart.

## Compatibility, scope, and risks

- Migration failures roll back schema changes transactionally. Current schema is v5; earlier databases migrate at startup.
- Backups include Eggsearch evidence because it resides in SQLite. They include only attachment objects referenced by the database snapshot.
- Provider settings and provider secrets are not included. Keep a separately protected copy of config if needed; environment-based keys must be provisioned independently on restore.
- Archives are checksummed but not encrypted. Protect them with encrypted storage or encrypt before off-device transfer.
- Linux x86_64 is the only target qualified in this environment. Linux aarch64 and macOS arm64 are native CI packaging targets and are not claimed supported until their workflow runs pass. Windows is not claimed.
- Idle RSS is a single local host measurement, not a small-device benchmark. No performance claim is made for other hardware.
- CI workflow artifact publication itself was not triggered here; tag releases will publish the native packages after all matrix package-smoke gates pass.

## Recommendation

Closed. The implementation and the locally available qualification gates are complete. The support matrix makes the limits of local target evidence explicit, and no unsupported platform is represented as qualified.
