# Runtime and HTTP boundary

```mermaid
flowchart LR
  Browser[Browser on loopback] -->|HTTP/1.1| Eggserve[eggserve-server 0.5 H1 runtime]
  Eggserve -->|TowerToEggserve| Bridge[Axum request-body bridge]
  Bridge --> Router[Axum router]
  Router --> Health[Versioned health API]
  Router --> Connections[Provider connection API]
  Router --> Runs[Conversation and run API]
  Router --> Embed[Compile-time embedded Svelte assets]
  Connections --> Integrations[eggui-integrations / Eggfetch]
  Runs --> Store[eggui-store / SQLite]
  Runs --> Integrations
```

`eggui-server` owns process startup, loopback bind validation, routing, response security headers, static asset lookup, and shutdown. Eggserve owns the H1 wire parser, connection admission, request/body ceilings, response framing, and connection lifecycle. Axum owns application routes and the HTML/API response types. `AxumService` adapts Eggserve's streaming request body to Axum's body type without buffering.

The runtime exposes versioned health, provider connection, conversation, generation, cancellation and replay routes under `/api/v1`, plus scoped-memory management and the scheduled-task and notification routes. Incognito is a conversation flag, not a separate namespace: `PATCH /api/v1/conversations/{id}` sets `memory_enabled`, and a run with memory off is an ordinary durable run that skips memory retrieval, the `memory_search` tool and extraction/summary scheduling. A chat request creates its user message and queued run in SQLite before the provider receives the request. Provider events are journaled before event replay emits them to a browser. Browser disconnect leaves the generation running; explicit cancel writes a single terminal event and drops the upstream receiver. Provider endpoints and protocol codecs live in `eggui-integrations`; domain persistence lives in `eggui-store`. API misses return a versioned JSON error; non-API GET routes return a known asset or the SPA entry point for extensionless client routes. Unknown asset paths return 404. Embedded Vite files under `/assets/` use one-year immutable caching; the shell and extensionless SPA fallback use `no-cache` with a weak ETag and support `If-None-Match`. Text assets of at least 1 KiB can be served as gzip when negotiated, with `Vary: Accept-Encoding`; binary images are not compressed. The shared local client surface, route classifications, schema, Host/Origin profile and SSE semantics are documented in [client-api.md](client-api.md).

The private SQLite database is `eggui.sqlite3` under `$EGGUI_DATA_DIR`, `$XDG_DATA_HOME/eggui`, `$HOME/.local/share/eggui`, or `.eggui-data` (in that order). Its parent directory is created with Unix mode `0700`, and the database is mode `0600`. Provider settings are stored separately under the configuration directory so keys and connection metadata do not enter conversation history.

The listener accepts only loopback socket addresses. Every request must carry the exact Host authority of that listener. State-changing methods additionally require the matching same-origin HTTP Origin; requests with bodies require `application/json`. CORS is not enabled. CSP permits only same-origin scripts/styles/connections, disallows objects, and keeps `frame-ancestors 'none'`; when plugins are configured it allows exactly one loopback frame origin (see below). Provider key values stay in the server environment and are never returned to the browser.

## Hosted deployment boundary

At startup the server takes an exclusive lock for its data directory before opening the control database; a second process using the same directory exits with `data_dir_in_use`. The [systemd](../deploy/systemd/eggui.service) and [launchd](../deploy/launchd/io.eggui.server.plist) examples supervise the listener and pass explicit data/config paths.

Hosted access runs a TLS-terminating reverse proxy in front of EggUI; the proxy owns TLS/certificates and forwards plain HTTP over a private interface. EggUI never terminates TLS. A non-loopback bind is refused unless `--public-url` names the HTTPS origin, `--trust-proxy` is set and the bootstrap password has been changed. Forwarded headers are honored only from the configured trusted peer (loopback by default), Host and Origin are checked against the public URL and bind allowlists, and HTTPS requests receive Secure session cookies and one-year HSTS. See [hosted deployment](../docs/hosting-deployment.md) for the proxy, cutover, rollback and backup steps.

`GET /api/v1/readyz` reports the control backend, its round-trip time, the control schema version, the aggregate account count, migration state, content-schema counts, node identity/placement/heartbeat, queue depth and oldest-due age, leased count and worker heartbeat, and stale-backup accounts without account details. It answers 503 when the control plane cannot be read, schema is not current, or durable work stalls; `GET /api/v1/healthz` is the store probe described under Lifecycle and observability.

The control plane is either one SQLite file per host, the default, or one Postgres database shared by every node. The choice is configuration, read before the store is opened, and a configuration that names Postgres without a readable connection string refuses to start rather than falling back.

## Lifecycle and observability

The process initializes tracing before CLI parsing and writes logs to stderr; the private extraction-worker mode is handled before logging, configuration, CLI parsing or any store access. With no non-empty `RUST_LOG`, the filter is `eggui=info,eggui_server=info,eggui_store=warn,warn`; a non-empty `RUST_LOG` replaces it. Logs identify startup, shutdown phases, worker failures, backup/restore transitions and API failures. They never include prompts, messages, memory content, provider secrets, authorization headers, attachment bytes or full request bodies.

On a signal, the process broadcasts shutdown to tracked background loops and runs a bounded coordinator with a 15-second total grace budget and a 5-second per-phase timeout. Phases run in order: `coding_delegate`, `http_close`, `http_wait` and `background_loops`. Each phase is capped by its timeout and the remaining budget. A timed-out phase is logged, later phases are still attempted, and the process exits non-zero after the coordinator finishes. Background loops use a shutdown-aware sleep, so a long polling interval cannot hold the process open. A normal shutdown waits for coding-helper cleanup and HTTP drain inside the same budget.

`GET /api/v1/healthz` performs a read-only `Store::ping` (`SELECT 1` on a read-only connection, without write pragmas) under a 500 ms timeout. Healthy storage returns `200` with `{"version": API_VERSION, "status": "ok"}`. A missing, corrupt, failed or timed-out store probe returns `503` with `{"version": API_VERSION, "status": "unavailable"}`. Health probing never sets WAL or modifies the database.

Shared mutex and rwlock guards used by request handlers and workers recover from poisoning and log only the lock identifier; the guarded value may be partially updated. Coding worker admission is an RAII gate (at most 20 global and 5 per-run slots) that releases and wakes waiters on drop. Coding progress is coalesced and bounded, with a reserved slot for the final/terminal label so a terminal update is not dropped.

## Generation stream delivery

`GET /api/v1/runs/{id}/events` fetches generation events in batches of at most 500 with `events_after(run, cursor, 500)`. A connection holds at most one batch in memory, emits each event with its sequence as the SSE `id`, and advances the cursor to that sequence. When a batch is exhausted it waits up to 150 ms for the run-event notification; a new event wakes it immediately, and the timeout is a keepalive/backstop. A terminal event closes the stream only after the terminal event itself is emitted; if an empty read races a terminal transition, the stream re-reads once before closing. The initial run lookup maps a missing run to `404 run_not_found` and a store failure to `503 store_unavailable`; a later store failure ends the stream with an error instead of claiming the run does not exist. Replay from `after=<sequence>` returns only later events, in order.

## Coding runtime boundary

Coding does not run in this process. The router exposes four metadata routes —
`GET /api/v1/coding/runtime`, `POST /api/v1/coding/runtime/setup`,
`POST /api/v1/coding/runtime/rollback` and `GET /api/v1/coding/runtime/versions` —
and `crates/eggui-server/src/coding/runtime_manager.rs` is the only component
that installs or spawns the `eggui-vm` Swift helper. The helper boots one Linux
VM per workspace through Virtualization.framework and speaks over pipes; nothing
in this boundary invokes Apple's `container`, a launchd service or an XPC name.
Every response is metadata only: no filesystem path, no helper stderr and no
secret. See [coding-workspaces](coding-workspaces.md).

Coding M002 adds eleven workspace routes under `/api/v1/coding/workspaces`:
list with `?include_deleted=`, create, detail, `start`, `stop`, `DELETE`,
`files` (GET and DELETE), `measure`, `probe`, and `storage`. They are served by
`coding/workspace_routes.rs`; `coding/supervisor.rs` owns the helper per
workspace and `coding/workspace.rs` owns allocation and the path guard. The
start and probe routes require a ready M001 runtime (`409 runtime_not_ready`);
create, list, files and delete work without it. Error bodies are the ordinary
versioned `ApiError` with stable codes (`coding_workspace_not_found`,
`workspace_busy`, `workspace_exists`, `workspace_limit`, `runtime_not_ready`,
`invalid_workspace_path`, `invalid_workspace_title`,
`invalid_workspace_conversation`, `coding_runtime_error`). No response carries
`root_path` or `home_path`.

`coding::spawn_maintenance` starts one in-process loop after `AppState::new`,
next to the Library and scheduled-task loops. It reconciles workspace rows once
at startup, then runs an idle-stop and dead-helper pass every five minutes and
the TTL prune plus tombstone purge every six hours. `coding_workspaces.shutdown`
runs after `shutdown_signal` and before the HTTP server closes, so no helper VM
survives the server.

The seven M002 workspace settings (`coding_workspace_ttl_days`,
`coding_max_workspaces`, `coding_max_running_workspaces`,
`coding_idle_stop_minutes`, `coding_workspace_cpus`,
`coding_workspace_memory_mb`, `coding_workspace_home_mb`) are flat keys in the
existing `GET/PATCH /api/v1/settings` payload. They appear at the top level and
inside the `coding` object; `PATCH` rejects an out-of-range value with
`invalid_settings` and a message naming the field and range.

## Local trust boundaries

Untrusted document extraction runs through a private worker mode of the same binary (`--__eggui-extraction-worker`, not listed in CLI help). The parent clears the child environment, sends input over stdin, discards stderr and caps stdout at 4 MiB. At most two extraction children run at once. Each has a 30-second supervisor deadline, a 28-second self-timeout, process-group kill/reap on timeout or cancellation, a 24-second CPU rlimit on Unix and a 512 MiB address-space rlimit on Linux. macOS rejects finite `RLIMIT_AS`, `RLIMIT_DATA` and `RLIMIT_RSS` with `EINVAL`, so macOS workers have the deadline, output cap, process-group and CPU controls but no finite memory rlimit. Extraction failures keep stable codes such as `too_large`, `cancelled`, `worker_timeout`, `worker_failed` and `worker_output_invalid`.

Before any probe or run, `runtime_manager` re-verifies the installed `eggui-vm` helper: it must be a regular, non-symlink file whose SHA-256 matches the installed record and, when the record says it is signed, whose signature verifies. A missing or tampered helper fails closed before execution. Kernel downloads use a client with a 5-second connect timeout, a 45-second total timeout, no redirects and a 512 MiB size cap; the archive and extracted kernel are checked against the pinned size and SHA-256 before publication into the runtime directory. A failed or cancelled download removes its temporary archive.

Workspace file tools operate fd-first: a relative path is validated (no absolute path, `..`, NUL or symlink component), then each component is opened relative to a verified directory descriptor with `O_NOFOLLOW` and `O_DIRECTORY`. Reads and writes open the leaf with `openat`; rename and unlink use `renameat` and `unlinkat` against the parent descriptor. Symlinks are reported and never followed by read, write, edit, capture or delete-target operations, so a guest cannot win a check-then-open swap out of the workspace root.

The OpenAI-compatible provider client does not read ambient proxy environment variables; provider egress is direct by default, with redirects, automatic decompression and retry-on-cancel disabled. An explicit provider proxy is not silently inherited from `HTTP_PROXY`, `HTTPS_PROXY` or `ALL_PROXY`; supporting one requires an owner-configured setting and a separate plan.

## Scheduled tasks and notification streaming

`scheduled_tasks::spawn` starts one in-process loop after `AppState::new`. It ticks every 15 seconds and, in order, reconciles `running` task runs against their ordinary run's stored terminal event, applies the ten-minute watchdog, runs bounded maintenance about every six hours, and starts due tasks while fewer than two task runs are active and the global eight-run limit has room. Startup recovery first reconciles orphaned claims and then restores a missing next occurrence for an active task with no run in flight. Claims are transactional in SQLite, so a restart can lose an occurrence but never duplicate one. There is no external daemon, system call, queue or scheduler service; tasks do not run while the server is stopped.

`AppState.workspace_notify` is an `Arc<Notify>` woken after a task or notification commit (task creation, run-now, pause/resume, delete, notification create/mark/delete, scheduler finalization and maintenance). `GET /api/v1/notifications/events` is a lightweight SSE stream: an initial `retry: 5000` comment, then `event: changed` with `{"scope":"tasks"}` or `{"scope":"notifications"}` on a wake-up, or a 15-second keepalive. It holds no database connection, never replays rows and closes with the client; the durable list API is the source of truth, so a reconnect refetches. The existing per-run `GET /api/v1/runs/{id}/events` stream is unchanged.

Scheduled task settings are four flat `app_settings` keys (`scheduled_tasks_enabled`, `scheduled_task_model_creation`, `task_notifications_enabled`, `timezone`) round-tripped by the existing `GET/PATCH /api/v1/settings`. The timezone is validated against `chrono_tz::TZ_VARIANTS`; fixed offsets are rejected. All new mutations are JSON; no raw-body route is introduced and the CSP is unchanged.

## In-chat UI listeners and CSP

The application listener is the only origin that serves conversations, providers, attachments, settings, and the plugin API. A second loopback listener hosts the MCP Apps sandbox proxy. It defaults to the application port + 1 and can be set with `--widget-port` or `EGGUI_WIDGET_PORT`; the address must resolve to loopback. It serves exactly `GET /sandbox.html?session=<token>`, `GET /sandbox.js`, and `GET /healthz`. It does not mount the app router, SPA, attachment store, provider routes, or plugin API, and it uses its own header builder so it can set `frame-ancestors <app origin>` and a per-session CSP. A foreign Host is rejected.

A sandbox session is created by `POST /api/v1/plugins/{id}/ui-session`, stored in memory for five minutes, and consumed by one iframe. The proxy page reads its host origin, CSP, and permissions from an HTML-escaped server-rendered descriptor, not from query text or `document.referrer` (the app sends `Referrer-Policy: no-referrer`). A second load of the same token is rejected with 409; an expired token returns 410.

A session is `Awaiting` until the proxy claims its token on the first iframe load, then `Active`; `DELETE /api/v1/plugins/{id}/ui-session/{token}` releases it on teardown and expiry releases it after five minutes. Creation purges expired entries first. At the 64-session cap it evicts the oldest `Awaiting` session only when that session is older than 30 seconds; an `Active` session and a recent in-flight load are never evicted. When nothing is eligible, the same route returns 429 with `code: "sandbox_busy"` and `retry_after_ms: 2000`. No route was added for this milestone: the busy response and the resource cache use existing routes, and the mounted-widget cap is a client-side policy with no server surface.

Server tracing for this subsystem carries fields, never payloads. `sandbox session` events use `action` (`created`, `evicted_awaiting`, `busy`, `claimed`, `released`, `expired`, or `rejected`) with `plugin_id` and, where useful, `age_ms` and `sessions`; `rejected` adds `reason`, and a release caused by plugin removal adds `reason = "plugin_removed"`. `ui resource` events use `action` (`hit`, `miss`, `expired`, or `invalidated`) with `plugin_id`; an expiry adds `age_ms`, an invalidation adds `count` and `reason` (`patch`, `test`, `reconnect`, or `delete`), and a URI change adds `reason = "uri_changed"` to a miss. Sessions and cached widget HTML remain in memory only and are never persisted or exported.

The application-shell CSP is unchanged except for one directive when plugins are configured: `frame-src <widget origin>` naming the exact loopback origin, never a wildcard. No `'unsafe-inline'`, `'unsafe-eval'`, nonce, hash, or remote asset is added to the app origin. The proxy origin's per-session CSP does include `'unsafe-inline'` for plugin HTML/JS; that policy is scoped to the sandbox origin and is not inherited by the app.

The bounded tabular worker is a same-origin asset served from the application origin, but its script response carries its own tighter policy: `default-src 'none'; script-src 'self'; connect-src 'none'`. The app document policy is unchanged. Startup policy is to require the sandbox listener when at least one plugin is enabled; if no plugin is enabled, a busy widget port only logs a warning and ordinary chat remains available. Enabling a plugin later retries the bind.

`GET /api/v1/favicons` and `GET /api/v1/images` keep remote transcript assets behind the loopback boundary. The server follows at most three HTTP(S) redirects, rejects credentials and private, loopback, link-local, documentation, multicast, and special-use addresses (including when returned by DNS), disables system proxies, enforces content-type and size caps, and caches bounded raster/icon responses in memory. Favicon failures return a generated local SVG monogram. SVG and HTML are not accepted from remote sites, so the browser continues to load only self-origin images under `img-src 'self' data:`.

The adapter is qualified against the public `eggserve-server` 0.5 Tower feature. Upgrade and HTTP/2/3 transports are not enabled. The frontend is embedded from `web/dist` at compile time; Node is not used by the server process. The compiled UI includes self-hosted font files served from the same origin. Vite is configured not to inline font assets as data URLs, so the strict `style-src 'self'` and `default-src 'self'` policy remains in force. The redesigned shell and its accessible primitives use classes, data attributes, and CSSOM property updates; overflow dialogs rely on their own CSS rather than inline style attributes.
