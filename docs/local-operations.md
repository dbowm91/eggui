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

Provider keys are stored unencrypted at rest. On Unix, EggUI restricts access to the configuration directory and file. Keys are not included in conversation exports; a full-server backup includes the global provider secret file and its recovery journal, so treat backups as sensitive (see [Back up and restore](#back-up-and-restore)). Protect the config directory as you would any file containing credentials.

## Connect a provider

Open **Connections** in EggUI and add an OpenAI-compatible endpoint. Choose a model from discovery or enter its model ID. A separate model discovery URL is optional for providers that expose models somewhere other than `<API base>/models`.

A connection can use a local endpoint or a remote HTTPS endpoint. Requests to a remote provider may include your prompts, selected attachments, and tool results. Use a provider you trust. Enter keys only on localhost or an HTTPS page.

## Image generation and read-aloud

Open **Settings > General** to configure both optional media features. Neither
has a built-in model: choose an existing provider connection and enter the model
ID the provider publishes.

- **Image generation:** turn on image generation, choose the connection and
  model, and save. A direct owner chat can then call the `generate_image` tool
  when you ask for an image. The provider must accept
  `POST {base_url}/images/generations` and return base64 image data; the image is
  stored as an attachment, captured to the Library, and attached to the reply.
  Bots, delegated agents, scheduled runs and deep research cannot use it.
- **Read-aloud:** choose the TTS connection, model and voice and save. A manual
  **Read aloud** action then appears on completed assistant messages and Space
  pages; it calls `POST /api/v1/tts/speech` on your configured provider. Text
  over 4,096 characters is refused rather than truncated. Audio is returned
  transiently and is not saved; bot runs never auto-speak. Provider model IDs and
  voice names change over time, so check the provider's current catalog if a
  configured model or voice is refused.

Both features send the configured prompt/text and the provider credential only
to the connection you chose. Generated images count against storage limits, and
all media traffic uses the same provider secret and local-network rules as chat.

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

   ```toml
   [search.providers]
   hn_algolia = true
   wikipedia = true
   ```

Check what the running server reports with the `provider_status` tool in **Settings > Tools**, or from the Eggsearch status endpoint. A dated brief needs both a cutoff and a timestamp-capable provider; with either missing the tool answers with the reason instead of with developments.

The repository keeps an opt-in live gate for this tool. Point it at a running Eggsearch and it drives a real brief end to end, with a cutoff and without one:

```sh
cd web
EGGUI_EGGSEARCH_URL=http://127.0.0.1:11320/mcp npx playwright test live-eggsearch.spec.ts
EGGUI_EGGSEARCH_URL=http://127.0.0.1:11320/mcp EGGUI_LIVE_GATE_EXPECT=nocutoff npx playwright test live-eggsearch.spec.ts
```

## Scheduled tasks and bots

Scheduled tasks, bots, and their notifications are local to the EggUI server. They run only while the server is running. There is no email or mobile push delivery. Browser notifications are optional and appear only while the EggUI page is open.

Bots have a daily token budget. A fresh installation starts with an unconfigured Eggbot. Bot checks run in an offline workspace and do not make model calls; a matching check can queue a bot wake. Daily maintenance keeps the newest 200 finished check runs per check (in-flight runs and other checks' history are preserved), and deleting a check removes its script from the bot's check workspace.

## Back up and restore

Create a local backup while EggUI is running or stopped:

```sh
eggui backup ./eggui-$(date +%Y%m%d).tar.gz
```

A backup contains a consistent SQLite snapshot and the attachment files referenced by that snapshot. It excludes environment variables, logs, unrelated files, and the configuration directory's `providers.toml`. It does include the global provider secret file (`global-providers.toml`) and its recovery journal, because a full-server restore needs them: treat a backup as sensitive as the provider keys it carries. Backups are not encrypted, and an existing destination is not overwritten. Store them somewhere private and encrypt them before copying them to removable or remote storage. Backup snapshots and temporary archives are staged in private files (mode 0600 on Unix) and removed on success or error. Restore reads `manifest.json` first and accepts at most the files the manifest lists plus the manifest itself, under a hard ceiling of 65,536 entries. Every file under the account directories counts (attachments, coding workspaces, library, space, exports and pets), so a valid backup restores regardless of account count or account-root content. An archive carrying an undeclared extra entry is refused, as are traversal, duplicate or unsupported paths, a manifest over 4 MiB, missing or malformed manifests, and archives over 16 GiB.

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

The doctor checks directory and protected-file permissions, embedded web assets, SQLite integrity and schema compatibility, attachment files, provider configuration, required environment variables, memory index consistency, the Eggsearch endpoint configuration, any interrupted restore journal or preserved rollback directory, and any account whose content schema lags this binary (with the remedy `eggui migrate --accounts all`, which opens every account, runs its migrations and updates the control plane's inventory). It reports problems but does not repair them, does not make network requests and does not modify data. A new installation with no database or provider connection is healthy.

Each open account holds a bounded connection pool, so the descriptor estimate the doctor prints is 16 files plus `EGGUI_STORE_POOL` connections per open runtime, multiplied by the 32-runtime bound. The pool defaults to 4 and is clamped to 1-16; lowering it reduces the worst-case descriptor footprint at the cost of more waiting under concurrent load. The pragma profile is fixed: WAL, `synchronous=FULL`, an 8 MiB page cache per connection and a memory temp store.

## Supervised hosting and remote-access status

EggUI acquires an exclusive lock for each data directory before opening its stores; a second server using that directory exits with `data_dir_in_use` instead of sharing schedulers or databases. The server also supports non-loopback binds when an HTTPS `--public-url` and `--trust-proxy` are explicitly configured and the bootstrap password has been changed. CLI options override `EGGUI_PUBLIC_URL` / `EGGUI_TRUST_PROXY`, which override `public_url` / `trust_proxy` in the config file. The app does not terminate TLS; keep it behind the TLS-terminating proxy and change the bootstrap password before remote exposure.

Forwarded headers are honored only from the configured trusted peer (loopback by default). Host/Origin validation, HTTPS Secure cookies and HSTS are enabled for hosted requests. The Server tab controls the account and source-address request budgets and the per-account SSE cap; request counters are in memory and reset on restart. Embedded Vite assets under `/assets/` are cached as immutable for one year; the HTML shell and extensionless SPA routes revalidate with `no-cache` and a weak ETag. Eligible text assets may be gzip encoded, so a reverse proxy in front of EggUI must preserve `Vary: Accept-Encoding` and must not remove the conditional-request headers.

`GET /api/v1/healthz` performs the bounded read-only SQLite probe described under Logs, health and shutdown. Public `GET /api/v1/readyz` reports the control backend and round-trip time, control schema, account count, migration state, content-schema counts (current, lagging, unknown), node identity/placement/heartbeat, queue depth and oldest-due age, leased count and worker heartbeat, and stale-backup accounts without account data; it answers 503 when the control plane cannot be read, the schema is not current or durable work stalls. `eggui doctor` reports exposure settings, password state, control schema/account count, data-directory permissions, protected-file permissions, lock availability, disk headroom, the open-runtime/descriptor bound, and any restore journal or rollback directory, with remedies. The committed systemd unit booted in a Linux guest and was still active after a real reboot, and the public-URL browser gate passed over real HTTPS through an ephemeral tunnel in front of a local proxy. The committed launchd unit was never booted, because this host cannot create the account the plist requires; treat the launchd example as unverified.
