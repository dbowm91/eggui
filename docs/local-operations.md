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

### Search budgets, worker settings, and derived bundles

Regular chat search applies these settings at dispatch. Values are validated by `PATCH /api/v1/settings`; invalid values are rejected and the stored value is unchanged.

| Setting | Default | Bounds and meaning |
|---|---|---|
| `web_search_max_tier` | `thorough` | `standard` or `thorough`. `standard` prevents automatic escalation. |
| `web_search_standard_deadline_seconds` | `180` | 60–600. Wall-clock deadline for one Standard regular-search run. |
| `web_search_thorough_deadline_seconds` | `600` | 300–1200. Wall-clock deadline for one Thorough regular-search run. |
| `web_search_subagent_enabled` | `true` | Advertises the `research` worker tool for ordinary chat. Deep research never receives it. |
| `web_search_subagent_model` | empty | Empty uses the chat's model. A value may be a model ID or `connection:model`; an unavailable connection falls back with a visible warning. |
| `web_search_subagent_max_global` | `10` | 1–20. Process-wide concurrent worker limit. |
| `web_search_subagent_max_per_run` | `3` | 1–5. Concurrent workers per run; additional aspects return capacity gaps. |
| `web_search_resolver_domains` | empty | Up to 32 comma-separated hostnames, each at most 253 characters. Extends the curated resolver host allowlist; it does not authorize arbitrary URL fetching. |

Standard uses 16 provider requests, 14 tool calls, 6 searches, and 8 fetches. Thorough uses 60, 50, 20, and 30. Each tier reserves two provider requests for finalization. There is no composer tier picker; escalation is automatic, visible, and capped by `web_search_max_tier`.

Schema version 15 adds four additive `folders` columns (`pinned`, `icon`, `color`, `instructions`) and `runs.project_instructions_snapshot`. Existing projects receive `pinned = 0`, `icon = 'folder'`, `color = 'slate'`, and null instructions; existing runs receive a null project snapshot. The migration never rebuilds `folders` or `runs`, and a schema 15 database refuses to open under an older binary, so pair a restore with a schema-aware binary. Conversation export format 6 carries project identity and run project-instruction snapshots; formats 1–5 still import, and a below-6 bundle that carries project metadata is rejected rather than dropped. Deleting a project keeps its conversations as unfiled chats while its project memories, project summary, and instructions are deleted.

Schema version 11 adds the `research_bundles` table (`id`, `run_id`, `conversation_id`, `question`, `aspect`, `tier`, `bundle_json`, `created_at_ms`) with conversation/run indexes. It is derived local data: the database snapshot in a backup or restore includes it, but export format 3 does not export the table. The assistant message carries a bounded, portable `research_bundle` part (summary, claims, sources, coverage, gaps, tier, elapsed, source count), so an exported conversation still renders the bundle card after import. Because the table is derived, an import does not recreate bundle rows; citation resolution after import has the same local-evidence limits as other imported search citations. Conversations and their bundles are deleted together.

## MCP Apps plugins (In-chat UI)

Plugins are explicit, loopback-only MCP servers that can offer tools and sandboxed widgets. The first release supports HTTP on loopback only, with no credentials, no remote HTTPS, no stdio/child-process plugins, and no OAuth or marketplace. Ordinary chat works when no plugin is configured.

Plugin configuration is a separate private file in the config directory:

```text
$XDG_CONFIG_HOME/eggui/plugins.toml
# or $HOME/.config/eggui/plugins.toml
```

On Unix the file is mode `0600`. It is separate from `providers.toml`, is excluded from backups and conversation exports, and removing it never deletes conversations.

```toml
[[plugin]]
id = "local-weather"
name = "Local weather"
url = "http://127.0.0.1:8765/mcp"
enabled = true
```

`id` is lowercase ASCII `[a-z0-9_-]`, 1–64 characters, and unique. `name` is 1–80 characters. `url` must be `http`, resolve to loopback (`127.0.0.1`, `::1`, or `localhost`), and have an explicit port; userinfo, query strings, fragments, redirects, and non-loopback hosts are rejected. At most eight plugins can be configured.

Add and test a plugin in **Settings → Plugins**. The add dialog shows the URL, tool count, declared network domains, and a sandbox warning. **Test** reconnects, lists tools/resources, and shows the sanitized summary or a typed error class. Enable/disable and remove are explicit; removal leaves existing messages readable and turns their widgets into a text/table fallback.

The sandbox proxy uses a second loopback listener. It defaults to the application port + 1 and can be set with `--widget-port PORT` or `EGGUI_WIDGET_PORT=PORT`; it must remain loopback. It serves only `/sandbox.html`, `/sandbox.js`, and `/healthz`. Sessions are in memory, last five minutes, and are bound to one iframe. If a plugin is enabled but the sandbox cannot bind, startup fails with a clear error; if no plugin is enabled, the listener may be absent and ordinary chat still works.

Per conversation, **Let the model use plugins** is off by default. Turning it on advertises model-visible tools from enabled, connected plugins for the next run; it does not connect a disabled plugin. The first widget-initiated tool call per conversation asks for consent. Tool annotations take precedence over the name/description heuristic: `destructiveHint` always asks, `readOnlyHint` is treated as non-destructive, and the dialog labels the call read-only or consequential. A destructive call can only be allowed once; "Allow in this chat" is cleared when you switch chats. A widget "Send to chat" message requires the existing confirmation dialog; links are `http`/`https` only and are limited to five opens per minute per widget. The first successful open per plugin in a chat names the origin.

### Widgets require localhost

Plugin widgets are served from a second loopback listener, so the page that embeds them must itself be opened on a loopback host name. `http://localhost:4173` and `http://127.0.0.1:4173` work; a LAN address, a machine name, or a reverse-proxy host name does not. On any other host name, the widget card says **Plugin widgets require opening EggUI at localhost.** and makes no session request. The stored answer, `content_text`, and the structured fallback table remain readable. Charts and native widgets are not affected.

To use EggUI from another device, forward the port instead of exposing the listener: run `ssh -L 4173:127.0.0.1:4173 user@host` from that device, then browse `http://localhost:4173`. LAN and remote access remain unsupported.

Troubleshooting:

- A widget that says **Plugin widgets require opening EggUI at localhost.** is being viewed through a non-loopback host name. Open it on localhost or use the SSH port forward above; see "Widgets require localhost".
- A widget that says **Widget unavailable** means the plugin is missing/disabled, the resource failed its MIME or size check, or the bridge failed. The stored answer and `content_text` fallback remain readable. Re-enable the plugin and reload.
- A plugin that shows **Not connected** is configured but unreachable. Use **Test** and check the loopback URL and port; the app never follows redirects and never contacts a non-loopback host.
- If the widget port is busy, start with `--widget-port` set to a free loopback port, or disable the plugin if it is not needed.
- The application-shell CSP is unchanged except `frame-src` for the exact widget origin. The sandbox origin has its own per-session CSP with `'unsafe-inline'` for plugin HTML/JS. The bounded data worker's script response has `default-src 'none'; script-src 'self'; connect-src 'none'`. CSP console errors on the app origin are defects; CSP errors inside the sandbox mean the plugin's declared domains are incomplete.
- Plugin tool calls are capped at two per run and widgets at four per message. A call after the cap returns a tool error; the run can still complete.

Browser qualification for this line is Chromium only; Firefox and Safari are not claimed. Live chart, query-chart, native-widget, and plugin-tool/widget smokes passed on the restarted server on 2026-11-08. Windows remains unsupported and unclaimed.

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
