# Local installation, upgrades, diagnostics, and backups

## Build and run

Build the compiled Svelte frontend and Rust binary:

```sh
npm ci --prefix web
npm --prefix web run build
cargo build --locked --release -p eggui-server
```

The release binary embeds `web/dist`; Node is only needed to build the frontend. Run `eggui` from any working directory. The default listener is `127.0.0.1:4173`; non-loopback addresses are rejected before socket binding.

```sh
eggui serve
eggui serve --bind 127.0.0.1:4173 --config ./config.toml
```

Precedence for bind settings is CLI, `EGGUI_BIND`, then the TOML `bind` value. CLI `--data-dir` and `--config-dir` override `EGGUI_DATA_DIR` and `EGGUI_CONFIG_DIR`; those override XDG locations. With no override, EggUI uses `$XDG_DATA_HOME/eggui` and `$XDG_CONFIG_HOME/eggui`, then `$HOME/.local/share/eggui` and `$HOME/.config/eggui`. If those environment roots are unavailable, the fallback paths are `.eggui-data` and `.eggui` in the current directory.

The data directory contains `eggui.sqlite3` and `attachments/`. Provider settings are in the separate config directory at `providers.toml`. On Unix, data/config directories are private (`0700`), the database, provider settings, attachment files, and lock files are private (`0600`). Keep the config directory protected: provider secrets are read from environment variables named in `providers.toml` and are not included in backups.

## Diagnostics

Run:

```sh
eggui doctor
```

`doctor` checks data/config directory type and permissions, embedded web assets, SQLite integrity, referenced attachment objects and checksums, provider TOML/mode, missing provider-key environment variables, and optional Eggsearch endpoint configuration. It does not make network calls or change data. A first-run installation with no database or provider settings is healthy.

## Backup

Create a portable compressed backup while EggUI is running or stopped:

```sh
eggui backup ./eggui-$(date +%Y%m%d).tar.gz
```

The tool uses SQLite's online backup API, so concurrent conversation/run writes produce a transaction-consistent database snapshot. Attachment uploads, deletes, and startup reconciliation take a shared filesystem barrier with backup. The archive contains the database snapshot, only attachment objects referenced by that snapshot, and a manifest with app/schema versions, byte counts, and SHA-256 hashes. Evidence snapshots from Eggsearch are inside SQLite. Provider config, environment variables, logs, and unrelated files are excluded. Backups are written to a temporary sibling, flushed, and published atomically; an existing destination is never overwritten.

Store backups outside the application's data directory and protect them like conversation data. The archive is not encrypted. Use an encrypted filesystem or encrypt the backup before copying it to removable or remote storage.

## Restore

Stop EggUI, then restore into the desired data directory:

```sh
eggui restore ./eggui-20261103.tar.gz
eggui doctor
eggui serve
```

Restore refuses to run while a server holds that data directory's process lock. It extracts into a private staging directory and checks archive paths, format/schema versions, SQLite integrity, manifest sizes/hashes, attachment references, object hashes, and metadata before replacing data. If a destination already exists, EggUI moves it to a sibling `.eggui-rollback-<id>` directory and prints that path after success. The config directory is separate and is not changed by restore. If validation or installation fails, the current data remains in place or is restored from the rollback directory.

Keep a verified backup before upgrades. Migrations run automatically at server startup; on migration failure, do not delete the database or rollback directory. Preserve the diagnostic output and restore the last known-good backup into a stopped instance.

## Release support

| Target | Status |
|---|---|
| Linux x86_64 (GNU libc) | Supported; native release build, browser qualification, extracted-package smoke and backup/restore smoke passed. |
| Linux aarch64 (GNU libc) | Supported; native release build and extracted-package smoke passed on the native runner. |
| macOS arm64 | Supported; native release build and extracted-package smoke passed on the native runner. |
| Windows | Not supported or claimed. |

The [native release qualification run](https://github.com/dbowm91/eggui/actions/runs/41692343329) passed all three matrix targets. It built each native binary, extracted and smoke-tested each package, and uploaded checksummed archives. Version-tag pushes publish release archives. No public-network service or automatic installer is provided.
