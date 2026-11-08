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

The app opens on the chat workspace. Provider setup is the Connections page.

The data directory contains `eggui.sqlite3` and `attachments/`. Provider settings are in the separate config directory at `providers.toml`. On Unix, data/config directories are private (`0700`), the database, provider settings, attachment files, and lock files are private (`0600`). The Connections page can save a key in `providers.toml` or refer to an environment variable. Saved keys are unencrypted at rest and excluded from backups and conversation exports. Enter keys only from localhost or an HTTPS page; protect the config directory as you would any file containing credentials.

## OpenCode Go smoke

This check is manual. It is not part of CI, and it needs an owner-supplied key that must not be committed, logged, or pasted into a closure record.

1. Start EggUI on loopback: `eggui serve --bind 127.0.0.1:4173`.
2. Open Connections and save:
   - API base URL `https://opencode.ai/inference/go/openai/v1`
   - Model discovery URL `https://opencode.ai/inference/go/v1/models`
   - An API key entered on localhost, or an environment variable set before startup
   - **Send an OpenCode session id with chat requests** checked
3. Test and discover models. Pick a chat-completions native id. Prefer `glm-5.3-flash` when the catalog still lists it. Do not use this smoke for Responses-native or Messages-native Go models.
4. Return to Chat, start a conversation, and send a short prompt. The run may be marked completed only when the stream includes `[DONE]`. If the stream ends after `finish_reason` without `[DONE]`, the run stays interrupted. Do not treat that as success.
5. Send a second prompt and press Stop. The run becomes cancelled and keeps any partial text.
6. Repeat discovery or a chat with a wrong key. The failure is `provider_unauthorized`, and no successful assistant message is stored for that attempt.

Record the model id, whether `[DONE]` arrived, the terminal run state, and that the key was not copied into the note. If `stream_options.include_usage` is rejected with HTTP 400, stop and file a follow-up. Do not drop that field for every provider.

## Optional web search

EggUI auto-detects Eggsearch at `http://127.0.0.1:11320/mcp`. Start Eggsearch first:

```sh
eggsearch mcp serve --bind 127.0.0.1:11320 --path /mcp
```

For a persistent user service, use the Eggsearch installer's `eggsearch startup install` instructions. The default endpoint is loopback-only. To point EggUI at another loopback endpoint, set `EGGUI_EGGSEARCH_URL=http://127.0.0.1:PORT/mcp` before starting EggUI. Set `EGGUI_EGGSEARCH_URL=off` to disable web search explicitly. EggUI does not bundle, install, or auto-start Eggsearch; chat remains available when it is stopped, and the Sources panel's **Check again** action detects it after startup. Model web search is on by default for chats when Eggsearch is ready. Use the composer toggle to opt out per conversation, or **Settings → Tools → Web search in chats** to disable model web search globally. A failed capability probe omits tools for that run rather than failing chat.

## Diagnostics

Run:

```sh
eggui doctor
```

`doctor` checks data/config directory type and permissions, embedded web assets, SQLite integrity, referenced attachment objects and checksums, scoped-memory item/job counts and memory-index synchronization (rebuild from Settings → Memory if it reports drift), provider TOML/mode, missing provider-key environment variables, and the resolved Eggsearch endpoint. It validates the endpoint shape but does not make network calls or change data. A first-run installation with no database or provider settings is healthy. The live web-search capability check runs in the app and is exposed at `GET /api/v1/integrations/eggsearch`.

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
