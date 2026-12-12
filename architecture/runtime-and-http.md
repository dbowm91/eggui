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

At startup the server takes an exclusive lock for its data directory before opening the control database; a second process using the same directory exits. The [systemd](../deploy/systemd/eggui.service) and [launchd](../deploy/launchd/io.eggui.server.plist) examples supervise the loopback listener and pass explicit data/config paths.

A future hosted topology places a TLS-terminating reverse proxy in front of EggUI; the proxy owns TLS/certificates and forwards plain HTTP over a private interface. The binary in this tree still binds loopback only and validates Host/Origin against its listener. A remote bind is refused unless `--public-url` names the HTTPS origin and `--trust-proxy` is set, so Host, Origin and forwarded headers are checked against the proxy's claim; EggUI never terminates TLS itself.

GET /api/v1/healthz is the liveness endpoint. GET /api/v1/readyz reports the control backend, its round-trip time, the control schema version, the aggregate account count, migration state and the content-schema counts without account details, and answers 503 when the control plane cannot be read.

The control plane is either one SQLite file per host, the default, or one Postgres database shared by every node. The choice is configuration, read before the store is opened, and a configuration that names Postgres without a readable connection string refuses to start rather than falling back. See [hosting deployment](../docs/hosting-deployment.md) for the cutover, rollback and backup steps.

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
