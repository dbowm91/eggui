# Local operations

This guide covers supported platforms, configuration, optional services, backups, upgrades, and diagnostics.

## Supported platforms

| Platform | EggUI | Coding runtime |
|---|---|---|
| Linux x86_64 with GNU libc | Supported | Not available |
| Linux ARM64 with GNU libc | Supported | Not available |
| macOS Apple silicon | Supported | macOS 26 or later |
| Windows | Not supported | Not available |

Release archives are available on [GitHub Releases](https://github.com/dbowm91/eggui/releases). EggUI has no automatic installer. Coding workspaces use an EggUI-managed Linux VM and require the coding runtime to be set up in **Settings > Coding**.

## Build and run

To build EggUI from source, install Rust 1.89.0, Node.js 22.23.5, and npm. From the repository root:

```sh
npm ci --prefix web
npm --prefix web run build
cargo build --locked --release -p eggui-server
./target/release/eggui serve
```

The server listens on `127.0.0.1:4173` by default. The optional `--bind` value must be a loopback IP address. Non-loopback addresses are rejected.

```sh
eggui serve
eggui serve --bind 127.0.0.1:4173 --config ./config.toml
eggui doctor
eggui backup ./eggui-backup.tar.gz
eggui restore ./eggui-backup.tar.gz
```

Run `eggui --help` for command options. `--data-dir` and `--config-dir` override their corresponding environment variables.

## Data and configuration locations

| Data | Configuration |
|---|---|
| `EGGUI_DATA_DIR` | `EGGUI_CONFIG_DIR` |
| `XDG_DATA_HOME/eggui` | `XDG_CONFIG_HOME/eggui` |
| `HOME/.local/share/eggui` | `HOME/.config/eggui` |
| `.eggui-data` in the current directory | `.eggui` in the current directory |

Paths are resolved from top to bottom. `--data-dir` and `--config-dir` override their respective environment variables. If XDG and home locations are unavailable, EggUI uses the current-directory fallbacks. Application data includes the SQLite database and attachment files. Provider connections are stored separately in `providers.toml`.

Provider keys are stored unencrypted at rest. On Unix, EggUI restricts access to the configuration directory and file. Keys are not included in conversation exports or local backups. Protect the config directory as you would any file containing credentials.

## Connect a provider

Open **Connections** in EggUI and add an OpenAI-compatible endpoint. Choose a model from discovery or enter its model ID. A separate model discovery URL is optional for providers that expose models somewhere other than `<API base>/models`.

A connection can use a local endpoint or a remote HTTPS endpoint. Requests to a remote provider may include your prompts, selected attachments, and tool results. Use a provider you trust. Enter keys only on localhost or an HTTPS page.

## Optional web search

EggUI can use Eggsearch 0.4.4 or later when it is running locally. EggUI does not install, bundle, or start Eggsearch.

```sh
eggsearch mcp serve --bind 127.0.0.1:11320 --path /mcp
```

EggUI detects `http://127.0.0.1:11320/mcp` automatically. Set `EGGUI_EGGSEARCH_URL` before starting EggUI to use another endpoint, or set it to `off` to disable Eggsearch. Model web search is enabled by default when Eggsearch is available. You can opt out for one conversation in the composer or disable it in **Settings > Tools**.

## Scheduled tasks and bots

Scheduled tasks, bots, and their notifications are local to the EggUI server. They run only while the server is running. There is no email or mobile push delivery. Browser notifications are optional and appear only while the EggUI page is open.

Bots have a daily token budget. A fresh installation starts with an unconfigured Eggbot. Bot checks run in an offline workspace and do not make model calls; a matching check can queue a bot wake.

## Back up and restore

Create a local backup while EggUI is running or stopped:

```sh
eggui backup ./eggui-$(date +%Y%m%d).tar.gz
```

A backup contains a consistent SQLite snapshot and the attachment files referenced by that snapshot. It excludes provider configuration, environment variables, logs, and unrelated files. Backups are not encrypted, and an existing destination is not overwritten. Store them somewhere private and encrypt them before copying them to removable or remote storage. Backup snapshots and temporary archives are staged in private files (mode 0600 on Unix) and removed on success or error. Restore accepts up to 1,056 entries (512 attachment objects × two files, plus the database and manifest, plus 30 entries of headroom), so a valid archive at the attachment quota (1,026 entries) restores and an over-limit archive is still refused.

A portable conversation export is not a full backup. It does not include provider keys, attachment bytes, scheduled tasks, or notifications.

To restore, stop EggUI first:

```sh
eggui restore ./eggui-backup.tar.gz
eggui doctor
eggui serve
```

Restore stages the archive in a private sibling directory, validates it, and syncs staged data and parent directories before replacing data. Existing data is moved to a sibling rollback directory, whose path is printed after a successful restore. The separate configuration directory is not changed. Restore both the database and its attachment files from the same backup.

Restore writes a private journal next to the data directory. If restore is interrupted, the next `eggui serve` or `eggui restore` reconciles the journal under the server lock: recovery keeps either the complete previous data directory or the complete new one, and refuses an ambiguous directory state without deleting any path. Do not edit or delete the journal or a preserved rollback directory during recovery. Rollback directories are retained, not silently deleted; keep the printed path until you have verified the restored data, then remove it manually. `eggui doctor` reports an interrupted journal and preserved rollback directories.

## Upgrade safely

1. Create and verify a backup.
2. Stop EggUI and replace the binary with the release for your platform.
3. Start EggUI. Database migrations run automatically.
4. If startup fails during migration, keep the old data and diagnostic output. Do not delete the database or rollback directory. Restore the backup into a stopped instance if needed.

Do not open a database with an older EggUI binary after a newer version has migrated it. Before opening an existing database, EggUI reads the committed schema version from the database header and WAL and runs a read-only `quick_check`. If the database is newer than the binary, startup, backup, restore and doctor refuse it without changing database bytes, journal mode or sidecar files. This protective refusal is not a downgrade path: start the newer binary, or restore a compatible pre-upgrade backup into a stopped instance. Migrations run in one transaction, so a failed migration leaves the prior schema version and data intact. Every operational SQLite connection explicitly sets `synchronous=FULL`, a 5-second busy timeout, foreign keys and secure delete; a bounded connection cache reuses healthy connections without changing transaction visibility.

## Release verification

The release workflow runs `cargo audit` and `npm audit --audit-level=high` on every pull request and push, and fails closed before packaging on a vulnerability. Workflow actions are pinned to full commit SHAs. The package job builds the release binaries and generated web assets, creates CycloneDX SBOMs for the Rust server and web package, and attests the release archive's build provenance and SBOMs; the publish job only downloads and publishes those exact artifacts.

Verify a downloaded archive with GitHub CLI:

```sh
gh attestation verify ./eggui-<release>-<target>.tar.gz --repo dbowm91/eggui
shasum -a 256 -c ./eggui-<release>-<target>.tar.gz.sha256
```

Attestation verification checks the archive's GitHub-hosted build provenance and SBOM attestations. These attestations exist only after the workflow completes; local audit and build checks do not create them. The SHA-256 file is included for convenience and detects accidental download or storage changes, but it is published beside the archive and is not independent verification. The macOS binary is not Developer ID signed or notarized; macOS may warn when it is first run. Signing and notarization remain separate from build provenance.

## Logs, health and shutdown

EggUI writes logs to stderr. With `RUST_LOG` unset or empty, the filter is `eggui=info,eggui_server=info,eggui_store=warn,warn`. Override it when diagnosing, for example:

```sh
RUST_LOG=eggui=debug ./target/release/eggui serve
```

Logs cover startup, shutdown phases, worker failures and backup/restore transitions. They do not include prompts, messages, memory content, provider secrets, authorization headers, attachment bytes or full request bodies.

`GET /api/v1/healthz` performs a bounded read-only SQLite probe. A `200` with `"status":"ok"` means the store answered; a `503` with `"status":"unavailable"` means the store was missing, corrupt, failed or did not answer within 500 ms. A `503` does not mean the process is down, and health probing never sets WAL or modifies data.

On `SIGINT` or `SIGTERM`, EggUI stops the coding helper/VM, closes and waits for HTTP, then joins background loops. The total grace budget is 15 seconds with a 5-second limit per phase. If a phase logs `shutdown phase timed out`, the later phases are still attempted and the process exits non-zero. Check the phase named in stderr. Do not force-kill while SQLite is writing; a forced kill leaves SQLite to roll back on the next open.

## Local processing and network failures

Document extraction runs in a supervised child of the EggUI binary. Timeout or cancellation kills and reaps the child and returns a stable failure such as `worker_timeout` or `cancelled`; retrying the upload is safe. Linux workers have a 512 MiB memory limit. macOS does not provide a finite per-worker memory rlimit; it relies on the 30-second deadline, a 4 MiB output cap, a CPU limit and the process group, so keep untrusted uploads within the attachment limits.

Coding kernel downloads follow no redirects, use a 5-second connect timeout and a 45-second total timeout, and are capped at 512 MiB. The archive and kernel are checked against pinned size and SHA-256 before use; a failed or cancelled download removes its temporary archive. Before each probe or run, EggUI re-verifies the installed helper's digest and any recorded signature. If it fails, reinstall or select the runtime in **Settings > Coding**; a missing or tampered helper is never executed. This check does not create a Developer ID signing identity.

Workspace file tools refuse symlinks and paths outside the workspace, including when a path is swapped concurrently. Provider requests use direct egress and ignore ambient `HTTP_PROXY`, `HTTPS_PROXY` and `ALL_PROXY` variables. A local proxy is not used implicitly; explicit provider proxy support requires an owner setting and is not part of this release.

## Diagnostics

Run:

```sh
eggui doctor
```

The doctor checks directory and protected-file permissions, embedded web assets, SQLite integrity and schema compatibility, attachment files, provider configuration, required environment variables, memory index consistency, the Eggsearch endpoint configuration, and any interrupted restore journal or preserved rollback directory. It reports problems but does not repair them, make network requests or modify data. A new installation with no database or provider connection is healthy.
