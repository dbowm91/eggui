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

To build EggUI from source, install Rust 1.89.0, Node.js 20.19.1, and npm. From the repository root:

```sh
npm ci --prefix web
npm --prefix web run build
cargo build --locked --release -p eggui-server
./target/release/eggui serve
```

The server listens on `127.0.0.1:4173` by default. Non-loopback `--bind` addresses are accepted only with an HTTPS `--public-url`, explicit `--trust-proxy`, and a changed bootstrap password. See [Hosted deployment and remote access](hosting-deployment.md) for the required proxy and security configuration.

```sh
eggui serve
eggui serve --bind 127.0.0.1:4173 --config ./config.toml
eggui doctor
eggui backup ./eggui-backup.tar.gz
eggui restore ./eggui-backup.tar.gz
eggui migrate --accounts all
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

EggUI can use Eggsearch 0.4.4 or 0.4.5 when it is running locally. EggUI does not install, bundle, or start Eggsearch.

```sh
eggsearch mcp serve --bind 127.0.0.1:11320 --path /mcp
```

EggUI detects `http://127.0.0.1:11320/mcp` automatically. Set `EGGUI_EGGSEARCH_URL` before starting EggUI to use another endpoint, or set it to `off` to disable Eggsearch. Model web search is enabled by default when Eggsearch is available. You can opt out for one conversation in the composer or disable it in **Settings > Tools**.

EggUI asks the running server what it can do rather than checking its version number, so both releases work. The 0.4.5 release renames its read tools to a single canonical `fetch` and adds the `knowledge_brief` tool; EggUI prefers the canonical names and falls back to the 0.4.4 names automatically.

### Make the knowledge brief useful

The `knowledge_brief` tool lets the model find what changed since its knowledge cutoff. It needs two things from the local Eggsearch setup, and reports plainly when either is missing.

1. A published cutoff for the model the run uses. Add one to the Eggsearch configuration:

   ```toml
   [knowledge_delta.cutoffs.deepseek-v4-pro]
   date = "2025-06-01"
   precision = "day"
   source = "operator"
   reason = "the release this build was cut from"
   ```

   `source` must not claim to be provider-official. Without a cutoff the tool answers that no cutoff is configured and points the model at `web_search` instead of claiming nothing changed.

2. At least one provider that advertises `result_timestamps`, such as `brave_api`, `exa`, `kagi`, `openalex`, `arxiv`, `pubmed`, `hn_algolia`, `wikipedia`, or a GitHub, GitLab or Gitea issue, release or repository provider. The default provider set advertises none, so dates stay unverified until you enable one.

Enable it in the provider set:

   ``toml
   [search.providers]
   hn_algolia = true
   wikipedia = true
   `@

Check what the running server reports with the `provider_status` tool in **Settings > Tools**, or from the Eggsearch status endpoint. A dated brief needs both a cutoff and a timestamp-capable provider; with either missing the tool answers with the reason instead of with developments.

The repository keeps an opt-in live gate for this tool. Point it at a running Eggsearch and it drives a real brief end to end, with a cutoff and without one:

`@sh
cd web
EGGUI_EGGSEARCH_URL=http://127.0.0.1:11320/mcp npx playwright test live-eggsearch.spec.ts
EGGUI_EGGSEARCH_URL=http://127.0.0.1:11320/mcp EGGUI_LIVE_GATE_EXPECT=nocutoff npx playwright test live-eggsearch.spec.ts
`@

## Scheduled tasks and bots

Scheduled tasks, bots, and their notifications are local to the EggUI server. They run only while the server is running. There is no email or mobile push delivery. Browser notifications are optional and appear only while the EggUI page is open.

Bots have a daily token budget. A fresh installation starts with an unconfigured Eggbot. Bot checks run in an offline workspace and do not make model calls; a matching check can queue a bot wake.

## Back up and restore

Create a local backup while EggUI is running or stopped:

```sh
eggui backup ./eggui-$(date +%Y%m%d).tar.gz
```

A backup contains a consistent SQLite snapshot and the attachment files referenced by that snapshot. It excludes environment variables, logs, and unrelated files. It does include the global provider secret file (`global-providers.toml`) and its recovery journal, because a full-server restore needs them: treat a backup as sensitive as the provider keys it carries. Backups are not encrypted, and an existing destination is not overwritten. Store them somewhere private and encrypt them before copying them to removable or remote storage.

A portable conversation export is not a full backup. It does not include provider keys, attachment bytes, scheduled tasks, or notifications.

One account can be backed up on its own, without stopping the server:

```sh
eggui backup --account acct-b --out ./acct-b-$(date +%Y%m%d).tar.gz
```

The per-account bundle carries that account's directory and a manifest of every
file with its SHA-256, and it records when the backup happened so the admin
backup report can say which accounts have a recent one. In a clustered
installation this is the bundle the move procedure uses: the same file is
exported from the source node, transferred and imported on the target, where
every hash is verified before anything is written.

To restore, stop EggUI first:

```sh
eggui restore ./eggui-backup.tar.gz
eggui doctor
eggui serve
```

Restore validates the archive before replacing data. Existing data is moved to a rollback directory, whose path is printed after a successful restore. The separate configuration directory is not changed. Restore both the database and its attachment files from the same backup.

## Upgrade safely

1. Create and verify a backup.
2. Stop EggUI and replace the binary with the release for your platform.
3. Start EggUI. Database migrations run automatically.
4. If startup fails during migration, keep the old data and diagnostic output. Do not delete the database or rollback directory. Restore the backup into a stopped instance if needed.

Do not open a database with an older EggUI binary after a newer version has migrated it.

## Diagnostics

Run:

```sh
eggui doctor
```

The doctor checks directory permissions, embedded web assets, SQLite integrity, attachment files, provider configuration, required environment variables, memory index consistency, and the Eggsearch endpoint configuration. It does not make network requests or modify data. A new installation with no database or provider connection is healthy. It also names any account whose content schema lags this binary, with the remedy `eggui migrate --accounts all`, which opens every account, runs its migrations and updates the control plane's inventory.

Each open account holds a bounded connection pool, so the descriptor estimate the doctor prints is 16 files plus `EGGUI_STORE_POOL` connections per open runtime, multiplied by the 32-runtime bound. The pool defaults to 4 and is clamped to 1-16; lowering it reduces the worst-case descriptor footprint at the cost of more waiting under concurrent load. The pragma profile is fixed: WAL, `synchronous=FULL`, an 8 MiB page cache per connection and a memory temp store.


## Supervised hosting and remote-access status

EggUI acquires an exclusive lock for each data directory before opening its stores; a second server using that directory exits with `data_dir_in_use` instead of sharing schedulers or databases. The server also supports non-loopback binds when an HTTPS `--public-url` and `--trust-proxy` are explicitly configured. CLI options override `EGGUI_PUBLIC_URL` / `EGGUI_TRUST_PROXY`, which override `public_url` / `trust_proxy` in the config file. The app does not terminate TLS; keep it behind the TLS-terminating proxy and change the bootstrap password before remote exposure.

Forwarded headers are honored only from the configured trusted peer (loopback by default). Host/Origin validation, HTTPS Secure cookies and HSTS are enabled for hosted requests. The Server tab controls the account and source-address request budgets and the per-account SSE cap; request counters are in memory and reset on restart. Embedded Vite assets under `/assets/` are cached as immutable for one year; the HTML shell and extensionless SPA routes revalidate with `no-cache` and a weak ETag. Eligible text assets may be gzip encoded, so a reverse proxy in front of EggUI must preserve `Vary: Accept-Encoding` and must not remove the conditional-request headers.

GET /api/v1/healthz is the minimal liveness endpoint. Public GET /api/v1/readyz reports control schema, account count, migration state, and content-schema counts (current, lagging, unknown) without account data. `eggui doctor` reports exposure settings, password state, control schema/account count, data-directory permissions, lock availability, disk headroom, and the open-runtime/descriptor bound, with remedies. The committed systemd unit booted in a Linux guest and was still active after a real reboot, and the public-URL browser gate passed over real HTTPS through an ephemeral tunnel in front of a local proxy. The committed launchd unit was never booted, because this host cannot create the account the plist requires; treat the launchd example as unverified.
