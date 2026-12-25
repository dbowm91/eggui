# Hosted deployment and remote access

> **Hosted access is implemented, but not operationally verified here.** EggUI
> can bind a non-loopback address only when configured with an HTTPS public URL
> and explicit proxy trust. Do not treat the checked-in service or proxy examples
> as evidence that a systemd/launchd boot or a real public proxy deployment passed.

## Implemented now versus operator steps

`eggui serve` accepts `--public-url https://host[:port]` and `--trust-proxy`, as
well as `EGGUI_PUBLIC_URL` / `EGGUI_TRUST_PROXY` and file-config keys
`public_url` / `trust_proxy`. CLI overrides environment, which overrides the
config file. A non-loopback bind without both settings is refused with a named
startup error; HTTP public URLs are refused, and remote binding is also blocked
while the bootstrap password still needs changing. `--tls-cert` is not a
supported option. The app has no TLS listener or certificate handling.

When proxy trust is enabled, forwarded proto/host/address headers are accepted
only from the configured trusted peer (loopback by default); headers from other
peers are ignored. Host and Origin are checked against the public URL and bind
allowlists before handlers, including event streams. HTTPS requests receive
Secure session cookies and one-year HSTS. The upstream proxy/load balancer/WAF
owns TLS termination and certificate issuance/renewal. Configure its upstream
address to match the app bind and keep the app port inaccessible to untrusted
clients.

`eggui serve --role single|content|router` selects what the process is: the
default single role serves every account it owns, a content role serves only
the accounts placed on that node, and a router role serves none of them and
forwards each request to the node that owns the account. See [Node roles,
placement and routing](#node-roles-placement-and-routing).

## Service units and users

The examples are [systemd](../deploy/systemd/eggui.service) and
[launchd](../deploy/launchd/io.eggui.server.plist). systemd runs as the dedicated
unprivileged eggui user; the LaunchAgent runs as its owning macOS user.
Replace the example binary and macOS home paths with the installed locations.
The systemd unit uses /etc/eggui/eggui.env for environment values and never
embeds a secret. It expects:

- EGGUI_BOOTSTRAP_ADMIN_PASSWORD, if choosing an initial password rather than
  the built-in default. It is read only when creating the first account.
- EGGUI_SECURE_COOKIES optionally; 1, true, yes, or on enables the cookie Secure
  attribute. This does not enable proxy trust.
- EGGUI_EGGSEARCH_URL optionally, to select/disable Eggsearch.
- EGGUI_ROUTER_TOKEN_FILE optionally, on a router and on every content node
  that should enforce the shared router trust token. Point it at an owner-only
  mode 0600 file holding one token; see [Router trust token](#router-trust-token).
- Any provider-key environment variable named by a connection's api_key_env
  in providers.toml.

The unit passes data/config paths explicitly, so EGGUI_DATA_DIR and
EGGUI_CONFIG_DIR are not needed there. The plist sets those two supported
path variables as requested, and also passes the same paths as CLI options. A
LaunchAgent has no systemd-style EnvironmentFile; do not put credentials in the
plist. Supply initial/provider secrets through a separately secured launchd
environment or use the built-in first-login password flow. Create the plist's data, config, and data/logs directories with private ownership before loading it, because launchd opens its stdout/stderr paths before starting EggUI.

On Linux, create the service paths and protect them:

~~~sh
sudo useradd --system --home-dir /var/lib/eggui --shell /usr/sbin/nologin eggui
sudo install -d -o eggui -g eggui -m 0700 /var/lib/eggui /var/lib/eggui/data /var/lib/eggui/config
sudo install -d -o root -g root -m 0700 /etc/eggui
# Create /etc/eggui/eggui.env with a protected editor or secret manager.
sudo chown root:root /etc/eggui/eggui.env
sudo chmod 0600 /etc/eggui/eggui.env
~~~

List /var/lib/eggui itself in that install command: `install -d` applies
its ownership only to the last path component, so the service home has to be
created and owned by the service user explicitly. EggUI keeps the data-directory
lock file next to the data directory (/var/lib/eggui/.data.server.lock), so the
service home must be writable by that user or the server exits at startup with
"Local operation lock file could not be opened."

Keep the data directory at mode 0700, database files at 0600, and secret files
(including the EnvironmentFile) at 0600. EggUI creates private directories and
restricts database/config files on Unix; verify modes after installation and
upgrades. Keep config files under the service user's control where the app
needs to update provider settings.

## Reverse proxy and firewall

See the [nginx](../deploy/nginx/eggui.conf) and
[Caddy](../deploy/caddy/eggui.caddy) examples. The nginx file is standalone and
uses placeholder certificate paths. Caddy's example relies on Caddy's own
automatic HTTPS/ACME. Both are examples only; neither a real proxy host nor its
TLS configuration was exercised for this milestone. EggUI remains plain HTTP
between the app and proxy; that is not built-in TLS or ACME.

Allow inbound HTTPS (TCP 443) only to the TLS proxy; allow HTTP (TCP 80) only
if needed for redirect or certificate validation. Do not expose EggUI's port
4173 to untrusted clients. Restrict SSH/administration to the operator's
management network. Keep the app upstream on loopback or a private interface
accessible only to the proxy. These firewall rules are operator actions, not
app-enforced network policy.

## First login and password rotation

A new install creates the administrator account admin. If
EGGUI_BOOTSTRAP_ADMIN_PASSWORD is unset/blank, the initial password is admin
and the account is marked for a forced password change; the UI blocks normal
use until that change. If a nonblank bootstrap password is provided, it must
be at least 12 characters and is treated as operator-chosen, so no forced
change is set. Changing that environment variable later does not rotate an
existing account password. Do not leave the default credential in place.

To rotate an existing admin password, authenticate as that admin and submit a
same-origin POST /api/v1/auth/password with JSON fields current_password and
new_password (the first-login flow uses this route too). Keep the new password
in a password manager. Account recovery is not email-based; no email service
is included. Password hashing, verification and unknown-user dummy verification
run off async runtime workers behind a process-wide four-permit blocking-work
limit. The existing Argon2 parameters and stored PHC format are unchanged.

## Backup, upgrade, restore

Before every binary upgrade, create a protected backup from the server's data
directory. The backup command includes the control database and account data;
it does not include config, provider credentials, environment variables, or
logs, so back those up separately and securely.

~~~sh
sudo -u eggui /usr/local/bin/eggui backup /secure-backups/eggui-before-upgrade.tar.gz --data-dir /var/lib/eggui/data
~~~

Then stop the service, replace the binary, and start it again. Database
migrations run at startup. If restore is required, stop EggUI first; restore
refuses to run while the server holds its data-directory lock:

~~~sh
sudo systemctl stop eggui
sudo -u eggui /usr/local/bin/eggui restore /secure-backups/eggui-before-upgrade.tar.gz --data-dir /var/lib/eggui/data
sudo systemctl start eggui
sudo -u eggui /usr/local/bin/eggui doctor --data-dir /var/lib/eggui/data --config-dir /var/lib/eggui/config
~~~

Use the same stop/restore/start sequence with launchctl on macOS. Keep archives
encrypted at rest and test restores on a separate stopped instance.

## Shared control plane (Postgres)

A single host keeps its control plane in one SQLite file and needs nothing
else. Several hosts serving the same accounts need one shared control plane:
create a Postgres database for it and point every node at the same one.
Accounts, sessions, roles, rate limits and quota claims then live there, while
each node keeps its own provider journals and account data under its own data
directory.

Each process uses a bounded control connection pool. Set
`EGGUI_CONTROL_POOL_SIZE` to 1–32 (invalid values use the backend default):
SQLite defaults to 4 connections per process and Postgres to 8, with a five-second
pool acquisition timeout for both backends. Size Postgres for the sum across routers, content
nodes, workers and admin/migration processes (for example, eight pools at the
default size can open up to 64 server connections). SQLite pooling reuses file
connections but does not make SQLite writes parallel. If using an external
Postgres pooler or HA endpoint, account for these per-process limits and validate
its session/startup-setting behavior; H024 does not add or operationally verify a
pooler or HA service.

Authenticated authorization snapshots are process-local, capped at 4,096 entries
and expire within the existing 30-second session revocation bound. Local admin
mutations invalidate immediately; shared epoch polling propagates changes to
other processes. The router caches placement plus the associated node row for
at most two seconds, but evaluates node state and heartbeat freshness on each
request. Session touches are queued asynchronously, coalesced per session, and
bounded to 256 pending writes; saturation drops a touch, which can only shorten
idle lifetime and cannot revive a revoked or expired session.

A shared rate-bucket charge is one atomic upsert per request. A refusal leaves
tokens unspent and advances the refill instant as before; `updated_at_ms` carries
a distinct outcome tag, normally one millisecond before the attempt (`i64::MIN`
uses `i64::MIN + 1` to avoid overflow). No current code uses rate-bucket
`updated_at_ms` for cleanup; future consumers must account for this marker rather
than treating refusal timestamps as exact.

The backend is configuration, not a control row, because the connection string
has to be read before the control database is opened. Write it to
`/var/lib/eggui/config/control.env`, owned by the service account and mode
0600, or pass it in the process environment:

~~~sh
sudo install -m 600 -o eggui -g eggui /dev/null /var/lib/eggui/config/control.env
sudo -u eggui tee /var/lib/eggui/config/control.env >/dev/null <<'EOF'
EGGUI_CONTROL_BACKEND=postgres
EGGUI_CONTROL_DSN=postgres://eggui@db.internal/eggui
EOF
~~~

`EGGUI_CONTROL_DSN_FILE` may name a file holding only the connection string,
and the password belongs in `EGGUI_CONTROL_PASSWORD`. A DSN that carries a
password is refused, as is a control file another user can read. Naming
Postgres without a readable connection string refuses to start rather than
falling back to SQLite: a silent fallback would split one installation's
accounts across two planes.

### Cutover from SQLite

Run this with the server stopped. The command takes the same data-directory
lock `serve` does, so a running server means it refuses.

~~~sh
sudo systemctl stop eggui
sudo -u eggui /usr/local/bin/eggui control migrate --to postgres \
  --dsn postgres://eggui@db.internal/eggui --flip \
  --data-dir /var/lib/eggui/data --config-dir /var/lib/eggui/config
sudo systemctl start eggui
~~~

The copy creates the schema only in an empty database, copies every table in
one transaction, and verifies a row count and a content fingerprint per table
against the SQLite source. It then writes a receipt,
`control-migrate-<timestamp>.json` in the data directory, mode 0600, recording
the SQLite file's byte length, modification time, schema version and per-table
fingerprints. Only after that does `--flip` write `control.env`; without it the
command prints the two variables to set instead. A second run refuses a target
that already holds a control schema, so drop and recreate the database to start
over.

### Rollback

The SQLite file is retained unchanged as the rollback target for one release.
To return, stop the server, remove `control.env` or set
`EGGUI_CONTROL_BACKEND=sqlite`, and start it again. Check first that the file
still matches its receipt:

~~~sh
sudo -u eggui /usr/local/bin/eggui control rollback-check \
  --data-dir /var/lib/eggui/data --config-dir /var/lib/eggui/config
~~~

The check names the receipt it used and fails when the source changed. Writes
made after the cutover are lost by rolling back, by design: the rollback is the
recovery path for a failed cutover, not a way to run both planes.

### Backups with a shared plane

`eggui backup` archives the data directory, which still holds the SQLite file;
it cannot dump a Postgres database. Back the shared plane up with the
database's own tools and keep the two in step:

~~~sh
pg_dump --format=custom --file=/secure-backups/eggui-control.dump \
  postgres://eggui@db.internal/eggui
~~~

Restore with `pg_restore` into an empty database, then start the nodes and
check GET /api/v1/readyz, which names the backend it answered from.

## Stopping the server

SIGTERM (systemd `systemctl stop`, launchd `launchctl bootout`) stops the
listener first, so no new request is accepted. In-flight runs then get 10
seconds to finish and commit their answer; the runs that are still running
after that window are cancelled through the same path the owner cancel uses.
Coding helpers get their own 10-second window to stop. The sequence stays
inside the systemd unit's `TimeoutStopSec=30`, so the process ends on its
own; a request that is still draining when the supervisor's timeout expires is
ended by the supervisor's kill.

## Node roles, placement and routing

One binary serves three roles. `eggui serve --role single` is the default and
behaves as it always has: one process owns the data directory and serves every
account it owns. `--role content` runs a content node that owns a subset of the
accounts, and `--role router` runs a stateless router that owns none of them.

~~~sh
# A content node registers itself and then serves only the accounts placed on it.
sudo -u eggui /usr/local/bin/eggui serve --role content \
  --node-id n1 --endpoint http://10.0.0.11:4173 \
  --data-dir /var/lib/eggui/data

# The router holds no account data and no session table.
sudo -u eggui /usr/local/bin/eggui serve --role router \
  --bind 0.0.0.0:4173 --public-url https://chat.example --trust-proxy \
  --data-dir /var/lib/eggui/data
~~~

The router resolves the session through the shared control plane and proxies the
request to the node that owns the account. The node stays the authentication
authority: the router resolves the account by username, and the node re-checks
the session, the Host and Origin, and the ownership before it touches anything.
The request carries the placement generation in `x-eggui-placement-generation`,
the node id in `x-eggui-node-id`, and, when configured, the shared router trust
token in `x-eggui-router-token`; a node that does not own the account, or that
sees a stale generation, answers `409 wrong_node` and does not create the
account. The router serves the embedded app shell, hashed assets and extensionless deep
routes for `GET` and `HEAD` before account/session or placement resolution; these
static responses use the same bytes, ETags, gzip handling and cache headers as a
single/content server and do not open an account database or read the control
plane. The router still never serves account bytes and does not buffer a streamed
response. `GET /api/v1/healthz` and `GET /api/v1/readyz` are public probes; the
login endpoint is forwarded for node authentication, and every other `/api/`
request remains subject to session and permission checks at the owning node.

The router applies the same Host and Origin admission the node applies, so a
request that reached the wrong authority is refused at the front door rather
than after it has been forwarded.

Placement is a property of the control plane, not of the router. Every account
has exactly one owning node and a monotonic placement generation. Placing an
account is a compare-and-swap on that generation, so a retry that carries a
stale generation is refused instead of placing the account twice. Registering a
node increments that node's own generation, so a restarted node's old placements
are stale by construction.

### Router trust token

The router and each content node can share a trust token so the node accepts a
forwarded placement request only from a router that holds the same file. Both
processes read `EGGUI_ROUTER_TOKEN_FILE`, which must name a regular owner-only
file: every group or world permission is refused like the control DSN file, and
the file must contain one visible-ASCII token. Errors name the path and the
remedy, never the token. Create the file once and copy the same 0600 file to
the router and every content node (or mount it as a shared secret):

~~~sh
sudo install -d -m 0700 /var/lib/eggui/config
openssl rand -hex 32 | sudo -u eggui tee /var/lib/eggui/config/router-token >/dev/null
sudo chmod 600 /var/lib/eggui/config/router-token
# Set on the router and content node services:
# EGGUI_ROUTER_TOKEN_FILE=/var/lib/eggui/config/router-token
~~~

When the router has a configured token it sends `x-eggui-router-token` on every
forwarded request, replacing any client-supplied value; an unconfigured router
strips a client-supplied header and sends none. A node with a configured token
requires the matching header on every request that carries
`x-eggui-placement-generation`, including forwarded login requests, and checks
it before path policy, session lookup or opening any account database. A
missing or wrong token is refused with `403 router_token_refused`; a token file
that is missing, unreadable, malformed, non-private or not a regular file is
refused with `503 router_token_unavailable` by both roles. The token never
appears in a log line or a response.

Backward compatibility: a node with no `EGGUI_ROUTER_TOKEN_FILE` keeps the
existing admission rule (Host/Origin, session, placement ownership and forwarded
generation), so routers and nodes can adopt the token one at a time. A
configured node does require its router to send the token, and a router whose
token file is configured but unusable refuses to forward until it is fixed. A
direct request without `x-eggui-placement-generation` is admitted by its session
as before; keep the node ports reachable only from the router so the header
cannot be bypassed.

### Forwarded identity and address charging

The router trusts forwarding headers only when its TCP peer is the configured
proxy. For this implementation `--trust-proxy` / `EGGUI_TRUST_PROXY=true` trusts
`127.0.0.1` (any source port) only; it does not configure an arbitrary IP or
CIDR. The content node has the same loopback-only setting. Thus the documented
nginx → router → node identity chain requires each immediate hop to originate
from loopback (for example, all three processes on one host). A router or node
on another host does not trust a remote peer under this setting; do not treat
this sample as a multi-host proxy trust configuration.

At a trusted hop, EggUI takes the rightmost non-empty forwarded value. The
rightmost `X-Forwarded-For` address becomes the effective client; a malformed
rightmost address falls back to the TCP peer, never an earlier client-supplied
prefix. The router replaces incoming `X-Forwarded-For`, `X-Forwarded-Proto` and
`X-Forwarded-Host` with one canonical value each before forwarding. The nginx
example overwrites `X-Forwarded-For` with `$remote_addr`; do not append or trust
headers from clients or an unconfigured proxy/CDN.

Both router and content node resolve the transport peer from the existing
`ConnectionInfoExt` supplied by `eggserve-server` (with `ConnectInfo` retained for
direct listeners). The router charges the effective client address
unconditionally, and a content node skips only the duplicate address charge when it
verifies the configured shared router token; a direct node request still charges
once. When no transport peer can be resolved, forwarded headers are untrusted and
the router charges one fixed bounded sentinel bucket (`0.0.0.0:0`), never an
attacker-supplied header value. The effective client address and effective HTTPS
scheme also drive login rate keys, secure cookies, HSTS and the node admin audit
source address.

Router and node static fallbacks use the same CSP builder and security headers,
including configured plugin/widget/preview origins and the no-network CSP for
`data-worker-*.js`. The router static path opens no account storage. HSTS is
emitted only when the effective scheme is HTTPS.

For a request that traverses the router, the router charges the source-address
bucket before account/session resolution. A content node skips its address
charge only when it verifies the configured shared router token on the
placement-marked request; direct node requests still charge once. Configure the
same `EGGUI_ROUTER_TOKEN_FILE` on the router and every node to guarantee one
address charge per API request. Without the token on both sides, each hop keeps
charging rather than trusting a caller-supplied skip marker. The account budget
is charged once at the node. Router-served static responses do not use the
control-plane address bucket; configure edge connection/flood limits separately.

### The placement admin surface

| Route | Permission | What it does |
|---|---|---|
| `GET /api/v1/admin/nodes` | ServerRead | Every node, its state, its capacity and its heartbeat age |
| `GET /api/v1/admin/placements` | ServerRead | One bounded page of each account's node, generation and state |
| `GET /api/v1/admin/backups` | ServerRead | One bounded page of backup times and each account's interval |
| `GET /api/v1/admin/accounts/{id}/backup-interval` | ServerRead | The interval this account is backed up on |
| `PUT /api/v1/admin/accounts/{id}/backup-interval` | ServerManage | Sets that interval, in milliseconds |
| `POST /api/v1/admin/nodes/{id}/state` | ServerManage | Sets a node to `ready`, `draining` or `unreachable` |
| `POST /api/v1/admin/nodes/{id}/drain` | ServerManage | Drains a node and names the accounts an operator must move |
| `POST /api/v1/admin/accounts/{id}/placement` | ServerManage | Places an unplaced account or re-places it on its current node (409 `account_move_required` for a cross-node move; use the CLI move procedure) |

An account that cannot be placed is reported with a reason: `no_placement`,
`account_moving`, `node_draining` or `node_unreachable`. Transient runtime and
stream pressure remains visible in node usage; it does not make an existing
placement unplaceable.

### Node capacity, admission and memory

Content-node limits are process-local and validated when the server starts:

| Setting | Default | Valid range and fallback |
|---|---:|---|
| `EGGUI_MAX_OPEN_ACCOUNTS` | 32 | 1..=256; malformed or out-of-range values warn and use 32 |
| `EGGUI_NODE_MAX_STREAMS` | 256 | 1..=4096; malformed or out-of-range values warn and use 256 |
| `EGGUI_STORE_CACHE_KIB` | 8192 KiB | 512..=65536; malformed or out-of-range values warn and use 8192 |
| `EGGUI_STORE_POOL` | 4 | 1..=16; values are clamped, malformed values use 4 |

The SQLite page-cache estimate is `max_open_accounts × store_pool_size ×
store_cache_kib`. At defaults that is `32 × 4 × 8192 KiB = 1 GiB`. This is
only the maximum page-cache footprint; per-runtime service memory, stream
buffers, files and other process memory are additional and should be measured
on the target host. `eggui doctor` and startup report the effective values and
this estimate without printing data paths or secrets.

`/api/v1/readyz`, router readiness and the admin node list expose real
`open_runtimes` / `capacity_runtimes` and `active_streams` /
`capacity_streams` values from the content process (heartbeat values may lag
by one heartbeat interval). `capacity_streams` is the node-wide SSE limit; the
existing per-account SSE setting remains separate (default 8).

At the runtime limit the node evicts an idle, unpinned least-recently-used
runtime when it can. Already-open accounts, active runs and cancels continue
to work. If every runtime is pinned, a new account runtime is refused with
HTTP 503 `node_capacity_reached`; login can still succeed, and the first
authenticated API request that needs a runtime is where this refusal appears.
At the node-wide stream limit, a new run-event stream receives HTTP 503
`stream_capacity_reached`. Per-account stream exhaustion remains
`rate_limited` (429). Reads and cancels are not refused by the stream limit.

The router forwards requests based on placement and reachability; it does not
pre-refuse from a possibly stale capacity heartbeat. The owning node decides
admission and its typed refusal is returned through the router. If a node is
pinned at capacity, wait for work to finish, move accounts using the procedure
below, or raise the configured limit after checking host memory and restart
the node.

### Moving an account

A move is an operator procedure. The export quiesces the account first, so the
node stops writing to it, and the bundle carries a per-file SHA-256 manifest
that the import verifies before it writes anything:

~~~sh
# On the source node: quiesce the account and export it.
sudo -u eggui /usr/local/bin/eggui account export --account acct-b --node n1 \
  --out /var/tmp/acct-b.tar.gz --data-dir /var/lib/eggui/data

# On the destination node: import it, then place it and release the move.
sudo -u eggui /usr/local/bin/eggui account import --bundle /var/tmp/acct-b.tar.gz \
  --account acct-b --data-dir /var/lib/eggui/data
sudo -u eggui /usr/local/bin/eggui account place --account acct-b --node n2 \
  --data-dir /var/lib/eggui/data
~~~

`account export` refuses to run without `--node`, because the export names the
node that is being drained. While the move is in flight the placement is
`moving` and a request for that account is answered with `503 account_moving`
and a `Retry-After` header. `eggui account list` prints the nodes and the
placement of every account.

A drain marks the node `draining` and reports the accounts still on it; it does
not move bytes. Moving an account's bytes from an HTTP call would risk two
writers on one account, so the move stays an explicit operator procedure. The
placement admin endpoint therefore accepts an initial placement or a same-node
re-placement; a request to change `node_id` while the account is placed on
another node is refused with HTTP 409 `account_move_required` before anything
is written. Complete the `account export`, `account import` and
`account place` steps above (with the CLI) to move an account between
nodes.

### Per-account backups and freshness

`eggui backup --account <id> --out <bundle.tar.gz>` backs up one account without
stopping the server, and `GET /api/v1/admin/backups` reports when each account
was last backed up, so an operator can see what a node failure would cost today.
One account's backup never overwrites another account's freshness record.

The accepted recovery point for a hosted account is 24 hours, because a lost node
is restored from the last backup. The interval is a setable value rather than a
fixed constant, and 24 hours is both the default and the accepted interval for a
hosted account; an operator may set a shorter one for an account.

The interval is set per account:

| Route | Permission | What it does |
|---|---|---|
| `GET /api/v1/admin/accounts/{id}/backup-interval` | ServerRead | The interval this account is backed up on |
| `PUT /api/v1/admin/accounts/{id}/backup-interval` | ServerManage | Sets it, in milliseconds |

An account with no interval of its own reports the 24-hour default. An interval
longer than the accepted one is refused, and the refusal names the accepted
value: changing that limit takes an owner decision, not a configuration value.

A worker started with the `backup` kind runs the schedule. Each account is
backed up on its own interval, on the node that owns it, under the account
lease, and through the same export path the operator's backup command uses, so
one bundle writer and one restore path serve both. The backup is a queue kind,
so the worker process claims it: an installation that runs only `eggui serve`
has no claimant, and its accounts stay stale and are counted as such in
readiness. A worker started without the `backup` kind enqueues nothing either,
because the projection enqueues only the kinds its worker claims, so an upgrade
that adds this build keeps the queue empty until the kind is added. The remedy
is a worker with the kind on the node that owns the account. The bundle is
written to a temporary path and published by a rename, so a half-written bundle
is never visible as a restore point, and the freshness time moves only after
the bundle is written and verified: a failed backup advances neither the bundle
nor the time. The next attempt is one interval away, and the reason stays on the
queue item.

A bundle carries the account tree and a manifest of every file with its
SHA-256. It never carries the account database's write-ahead log or its
shared-memory index: those belong to the live database, and a stale log
recovered over a newer snapshot reverts the pages it holds. The snapshot
itself is taken through the SQLite backup API, so it is a consistent image of
the account database whatever the live database was doing at the time. The
tree is copied before the snapshot is taken, so the two are not one image: a
file written between the copy and the snapshot is absent from the bundle, and
a file deleted between them is in the bundle and referenced by nothing. A
restored database can therefore reference bytes the bundle does not carry.
`account export` marks the account moving and answers its requests with 503,
so a move's export cannot hit that window; `eggui backup --account` and the
scheduled job take no such step.

The bundles are written under `EGGUI_BACKUP_DIR`, which defaults to
`<data-dir>/backups`. The default lives on the node's own disk, so it protects
against corruption and operator error rather than against the loss of the node:
point `EGGUI_BACKUP_DIR` at a shared volume when the bundle has to survive the
node. The newest three bundles of an account are kept, and an older one is
removed only after a newer bundle has been published.

Staleness is judged per account, so an account on a one-hour interval goes stale
after an hour. `GET /api/v1/admin/backups` shows the interval it judged each
account against beside the last backup and its age, and `GET /api/v1/readyz`
carries `stale_backup_accounts`: the number of accounts that do not meet their
own interval, including the accounts that have never been backed up.

## The worker fleet

Background work leaves the HTTP process. `eggui worker --node-id <id> --kinds
tasks,bots,memory,library,coding,backup` claims work for the accounts placed on that
node and serves no request; the web nodes of the same installation run `eggui
serve --no-workers`, so an account never has two schedulers. Without the flag,
or without a worker, a single-host install keeps today's behaviour exactly.

The queue lives in the control plane (schema 8): one row per item, with the
kind, the account, the owning node, the instant it is due and the lease that
claims it. A worker's lease is 60 seconds, so a killed worker's item becomes
claimable again rather than being lost, and the existing transactional run
claim absorbs the repeat, so an occurrence never becomes two runs. Postgres
claims with `FOR UPDATE SKIP LOCKED`, so two workers on one node never claim
the same row.

The worker takes its own shared lock on the data directory, so it may run
beside the content node of the same host and two workers may run on one node;
the account lease is what serialises them. It never registers the node: the
content node owns the node row. `SIGTERM` stops the claim loop, lets the
current item finish within ten seconds and releases its lease.

Readiness reports the queue: `GET /api/v1/readyz` carries the depth by kind,
the age of the oldest due item, the number of leased items and the heartbeat of
the worker that serves the node. A kind whose oldest due item is more than
five minutes overdue and that holds no leased item means work is due and nothing
is claiming it, so the node answers 503. A kind that holds a lease that has not
run out is being drained, so an overdue backlog behind it is progress and not a
stall: the scheduled per-account backup arms every due account at once and
drains far longer than the stall window. A lease that has run out is not a
claimant, so a kind whose worker died turns readiness red again. `GET /api/v1/admin/work-items` lists the queue and
`GET /api/v1/admin/work-items/depth` reports its depth;
`POST /api/v1/admin/work-items/{id}/retry` puts a failed item back on the queue
and `DELETE /api/v1/admin/work-items/{id}` cancels a queued one.

## Bounded operations (H026)

Admin account, placement and backup listings use keyset pagination. Pass optional `limit` and opaque `cursor` query parameters; responses provide `next_cursor` only when more rows remain. Accounts are ordered by creation time and id; placements by account id.

`GET /api/v1/admin/accounts` and `GET /api/v1/admin/backups` default to 100 rows and accept 1–500. `GET /api/v1/admin/placements` defaults to 500 and accepts 1–1,000. An out-of-range limit returns `invalid_limit`; a malformed cursor returns `invalid_cursor`. The backup page contains account details only for that page; its summary counters remain installation-wide.

The worker portion of `GET /api/v1/readyz` is now scoped to the serving node: queue depth, live-lease status and placement count do not materialize other nodes' rows. `stale_backup_accounts` remains an installation-wide count, refreshed through a per-node single-flight cache with a maximum 60-second age. The backup freshness listing uses the same bounded account page and cached global summary.

Backup projection returns at most 256 ready placements for the local node per page, using the existing `(node_id, state)` index and an account-id keyset cursor. The index does not include account id: SQLite uses it with `USE TEMP B-TREE FOR ORDER BY`, and Postgres uses it with a `Sort Key: account_id`. Returned placement batches and subsequent settings, work-item and enqueue batches are capped, but these query plans do not establish database work bounded by the page size. No migration or index change was made. Schedule projection and seeding work one bounded account page at a time. Both in-memory cursors advance only after page reads and writes succeed; an error retries the same page on the next tick.

`EGGUI_WORKER_CONCURRENCY` controls total in-flight worker items (default 4, valid 1–32). Invalid or out-of-range values log a warning and use 4. Claims rotate through enabled kinds, offering a slot to each due kind before filling a second slot; with one slot the starting kind rotates between claims. Each pass makes at most the available-slot count multiplied by enabled kinds in claim calls, and total work remains within the configured limit.

`EGGUI_WORK_ITEM_RETENTION_DAYS` sets terminal queue retention (default 30, valid 1–365); invalid values warn and use 30. Once an hour, each worker node deletes at most four batches of 500 old `done` or `cancelled` work items. Queued, leased and failed items are not deleted; stable ids can be projected again after a terminal row is purged. This queue policy does not change the separate backup policy of keeping the newest three bundles per account.

H026 keeps control schema 9 and the existing H019 lease/fencing behavior.

## Attachment object storage

Each account uses one attachment backend, selected by the shared control-plane
server setting `attachment_backend/<account_id>`. `local` is the default and
keeps bytes on the node's disk in the shipped
`accounts/<account_id>/attachments/` layout; existing self-hosted installs are
unchanged. `s3` stores bytes in an S3-compatible bucket, and an account on `s3`
never writes to its node's attachment directory.

Object keys are content addressed:
`accounts/<account_id>/attachments/<sha256>`. Identical bytes are stored once
per account. The control plane keeps one row per object (`account_id`, `sha256`,
`bytes`, `backend`, `created_at_ms`), so verification and garbage collection do
not have to list the bucket on every pass. A read verifies the fetched bytes
against the SHA-256; a mismatch is refused with `attachment_hash_mismatch` and
corrupted bytes are never served. Reads go through the authenticated attachment
route, never a presigned URL. The browser never receives a bucket credential.
The route supports HTTP `Range` and answers `206 Partial Content` for a partial
read.

The environment supplies the bucket configuration; it is not stored in the
control-plane database or an account export. A bucket-backed backup records the
bucket and object count, as described below. Keep credentials in the environment
or a private credentials file. `EGGUI_S3_CREDENTIALS_FILE` must be a regular
owner-only file (mode 0600): a symlink or a file readable or writable by group or
other is refused before any credential is read. No credential reaches the
control plane, a log line, an export or a browser response.

Verified bucket bytes are held in one process-local cache shared by all bucket-backed
accounts. `EGGUI_BLOB_CACHE_MIB` sets its node-wide capacity: default 1024 MiB,
valid values 0..=65536, and `0` disables caching; invalid values fall back to
1024 MiB with a warning. The cache retains at most 4096 objects, keys each entry
by (account id, SHA-256), evicts least-recently-used entries, and re-verifies
every hit outside the cache lock. A corrupted entry is dropped and re-fetched,
and a hash mismatch is never cached. With caching disabled, reads still verify
the bytes but always fetch them from the bucket. Deleting an attachment that shares its SHA-256
with another attachment keeps the bucket object and catalogue row while another
content row still references that hash; deleting the last reference removes both
the object and its row. If the object delete fails after the content row is
gone, the catalogue row is kept for retry and the caller receives an error, not
a false success.

Uploads stream into private files in `data_dir/.upload-staging` before classification
and storage. `EGGUI_UPLOAD_STAGING_CONCURRENCY` defaults to 4 and accepts 1..=32;
malformed or out-of-range values fall back to 4 with a warning. If all staging
slots are occupied, the request gets HTTP 503 `upload_busy` with `Retry-After: 1`
before the body is read. On Unix the staging directory is mode 0700 and files are
0600. The streaming limit remains 25 MiB per attachment (with the existing 64 MiB
request cap); normal completion and read/generation errors clean staged files and
release permits, and stale files are swept at startup. Peak staging disk is bounded
by the configured concurrency times 25 MiB plus small filesystem overhead (100 MiB
at the default concurrency).

Local blob installs are hash-checked and atomic; bucket puts stream the staged file
through a single signed PUT. One canonical node-wide attachment barrier root (the
node's base data directory, or the content store parent for a single-owner layout)
is shared by upload publication, delete, GC/sweep, Library purge and the backup
shared lock. The barrier covers publication only, not body receipt,
classification, S3 transfer or extraction. Staged local publication syncs the
object temporary file before the object rename and the metadata temporary before
the metadata rename; a sync failure cleans both temporaries and publishes nothing.

A publication guard is armed after the backend object write and before catalogue
registration and disarmed after registration. On explicit errors it awaits
reference-safe cleanup under the canonical barrier; on a dropped future or panic
it spawns a bounded current-runtime cleanup. Cleanup re-checks content references
and removes only an unreferenced object, catalogue row and cache entry, so it
preserves bytes another upload registered for the same SHA. A `SIGKILL` between
the object write and catalogue registration cannot run this guard and may leave an
un-catalogued object until sweep or operator cleanup; that hard-crash window is
documented and not claimed closed. A crash before the local staged rename
publishes neither an object nor a catalogue row, and staged temporaries are subject
to the startup sweep. Existing per-account scheduled-backup consistency is
unchanged; H028 measures whether an additional per-account barrier is needed.

When the control-plane read that selects the account's backend fails, or when
the stored backend name is not `local` or `s3`, attachment operations fail
closed with `503 attachment_backend_unavailable` and write no file into the
node's attachment directory. The same refusal applies to an `s3` account whose
bucket configuration is missing or unreachable; a control-plane outage never
splits an S3 account onto local disk.

| Environment variable | Meaning |
|---|---|
| `EGGUI_S3_BUCKET` | Bucket name; required for any account on the `s3` backend. |
| `EGGUI_S3_REGION` | Bucket region; defaults to `us-east-1`. |
| `EGGUI_S3_ENDPOINT` | Endpoint URL for an S3-compatible service other than AWS, for example MinIO. Unset uses the AWS endpoint for the region. |
| `EGGUI_S3_ACCESS_KEY`, `EGGUI_S3_SECRET_KEY` | Static credentials. When unset, the backend reads `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY`. |
| `EGGUI_S3_CREDENTIALS_FILE` | Path to a private file holding credentials, for operators keeping them on disk instead of in the environment. |

### Moving an account's attachments to S3

Run the migration with the server stopped. A live server holds the exclusive
data-directory lock and caches each account's attachment backend in memory, so
it would not observe the flip and could keep writing local rows. The command
takes the same data-directory lock and the attachment barrier for the duration
of the migration, releasing both on success or error; while a server holds the
lock it refuses with `data_dir_in_use: stop the server before running eggui
attachments migrate.`

The migration reads the account's legacy local records and verifies each object
against its recorded SHA-256 before copying it. A missing or empty legacy
attachments directory is refused before anything is written and the account
stays on its previous backend (`legacy attachment directory ... does not
exist` or `no legacy attachment records were found ...`). Each object is
copied, re-read and verified against the target, then recorded in the control
plane; the account's backend is flipped only after every discovered object
succeeds. The command is resumable: an object already recorded for the target
backend whose target bytes verify is skipped. If any object fails to copy or
verify, the account stays on its previous backend and the failures are listed
by hash. A successful migration retains the local copy; removing it is a
separate, deliberate step.

~~~sh
eggui attachments migrate --account ID --to s3 [--data-dir PATH] [--config-dir PATH]
~~~

### Checking attachment storage

`doctor` reports accounts whose objects are missing from the backend or whose
bytes no longer match the recorded hash. With `--account` it checks one account;
without it, it sweeps every account in the control plane. Its report includes
the backend, the number of accounts whose backend is unreachable, and the
numbers of missing and mismatched objects.

~~~sh
eggui attachments doctor [--account ID] [--data-dir PATH] [--config-dir PATH]
~~~

### Backups, restore and garbage collection

A backup of an account on `s3` carries attachment metadata and object hashes,
not attachment bytes, and records the bucket and object count. The manifest's
`objects` list records the SHA-256 and byte length of every recorded object. A
local-backend account's backup still copies its attachment files, because there
is nothing else to link to. `eggui account import` verifies every recorded hash
and length against the configured bucket before it writes any account file: a
missing object fails with `attachment_object_missing`, a tampered object with
`attachment_object_mismatch`, an unreachable bucket with
`attachment_backend_unavailable`, and an old S3 bundle that carries objects but
no hash list is refused with `attachment_hashes_missing` (re-export it with this
binary). A `local` bundle keeps the existing per-file tar verification. The
whole-install restore keeps its bucket check and, on failure, returns
`restore_bucket_verification_failed` naming the account and hash and leaves the
previous data directory recoverable.

The garbage collector deletes an unreferenced object and its control-plane row
together. It refuses to delete an object still referenced by a conversation, a
Library asset, a page asset or another live attachment row with the same
SHA-256. Configure the bucket with versioning, server-side
encryption and a lifecycle policy that expires incomplete multipart uploads and
noncurrent versions.

### Failure drills

For an unreachable bucket, check that `doctor` reports the unreachable backend.
Reads can use a cached object when present; a cache miss returns 503 until the
bucket is reachable again. Exercise a slow bucket and observe proxied-read and
migration latency; do not treat slowness as a reason for an `s3` account to write
into its local attachment directory. For a corrupted object, confirm that the
authenticated read is refused with `attachment_hash_mismatch` and never serves
the bytes, and that `doctor` reports the mismatch.

## Limits, health, and readiness

The login limiter allows five failed attempts per normalized username and
effective client-address pair in a rolling 15-minute window. It is in-memory and
per process, so failures are not shared across routers and restart clears them.
Its map is capped at 4,096 keys and six timestamps per key; expired entries and
oldest unlocked entries are reclaimed, while active lockouts are never evicted.
When all 4,096 keys hold active lockouts, an unseen key is refused fail-closed
with the same bounded HTTP 429 `rate_limited` response and `Retry-After` before
account lookup or password hashing, while existing lockouts keep their normal
threshold and expiry. The refusal is the same for existing and unknown unseen
usernames, so it creates no username-existence or timing oracle. The limiter is
process-local; cross-process login limiting would require a shared store.
The Server tab controls per-account API requests/minute and burst, global
per-source-address requests/minute and burst, and concurrent SSE streams per
account. Defaults are 600/minute, burst 600, and 8 streams. Limits are persisted
in the control database and applied immediately. An API bucket is a token bucket
keyed by account or effective source address, and a stream slot is a lease with
a 15-second heartbeat and a 30-second expiry, so every node sharing one control
plane shares one budget. While that plane is unreachable a node falls back to
its own in-memory limiter, which is weaker across nodes but never absent, and a
crashed node's stream lease expires. Exceeded budgets return HTTP 429,
`rate_limited`, and `Retry-After`. Editable bounds are 1–60000 requests/minute,
bursts 1–10000, and 1–128 streams.

Rate-bucket rows are cleaned hourly by router and server roles in batches of at
most 500. A row is deleted only when both `updated_at_ms` and `refilled_at_ms`
are at least eight days old; this exceeds the slowest permitted full refill
(10,000 tokens at one token/minute), so a later charge recreates a full bucket.
No schema change is required.

The router charges the effective-source address bucket once before resolving an
account. With the shared router token configured on the router and every node,
the node skips only that verified forwarded address charge; a direct node
request still charges once. Without the token on both sides, router-forwarded
requests may consume one address token at each hop. The account bucket is charged
exactly once at the node, and a router error before forwarding charges no
account token. Health and readiness probes are exempt from both buckets.

GET /api/v1/healthz remains a minimal public liveness endpoint. Public
GET /api/v1/readyz reports the control backend, its round-trip time, control
schema version, aggregate account count, migration state, and content-schema
counts (current, lagging, unknown) without account details; a node that cannot
reach its control plane answers 503 with a named code. A count of accounts whose content database has not been opened
since an upgrade is not a failure: `eggui migrate --accounts all` opens every
account, runs its migrations and updates the inventory, and `eggui doctor` names
the lagging accounts. `eggui doctor` checks hosted bind and
public-URL consistency, proxy trust, bootstrap-password state, the configured
control backend with its schema and account count, data/config directory permissions, server-lock availability,
disk headroom, and the existing open-runtime/descriptor bound, alongside its
local storage and provider checks. Doctor output names remedies for failures.

## Metrics and capacity measurements

`GET /api/v1/admin/metrics` returns Prometheus text exposition format 0.0.4 and
requires the `server.read` permission. It reads process-local atomics only; a
scrape never opens a database and never includes account IDs, usernames, session
IDs, paths or content. Every family has a closed label set and bounded
cardinality. Scrape each server role separately; the values are per process.

| Area | Families |
|---|---|
| Store and SQLite | `eggui_store_ops_total`, `eggui_store_op_duration_ms`, `eggui_store_conn_opens_total`, `eggui_store_commit_duration_ms`, `eggui_store_pool_inflight`, `eggui_store_pool_wait_ms`, `eggui_store_busy_total` |
| Account runtimes and scheduler | `eggui_account_runtime_open`, `eggui_account_runtime_opens_total`, `eggui_account_runtime_open_duration_ms`, `eggui_scheduler_tick_duration_ms`, `eggui_scheduler_accounts_visited_total`, `eggui_scheduler_due_total` |
| Runs, SSE and replay | `eggui_runs_active`, `eggui_sse_streams`, `eggui_sse_replay_batches_total` |
| Provider and event journal | `eggui_provider_request_duration_ms`, `eggui_events_appended_total`, `eggui_event_flush_ms` |
| Control plane | `eggui_control_ops_total` with the closed `op` values `session_lookup`, `account_read`, `permissions_read`, `placement_read`, `rate_charge`, `session_touch`, `node_read` and `work_queue` |

`eggui_store_busy_total` counts SQLite operations that returned busy or locked;
the store keeps its existing five-second busy timeout and has no retry loop.
`eggui_control_ops_total` counts only the eight instrumented families
(`account_read`, `session_lookup`, `session_touch`, `permissions_read`,
`rate_charge`, `node_read`, `placement_read`, `work_queue`). `session_epoch`,
settings, audit and quota reads are outside the counter, so these values are not
installation-wide control totals. Every scraped value is process-local; scrape
each server role separately. For router-topology runs, set
`EGGUI_ROUTER_METRICS_ADDR` on the router to a loopback IPv4 or IPv6 address
with a non-zero port (for example `127.0.0.1:9091`). It is unset by default; the
listener serves the same bounded identifier-free metrics text, opens no account
database, adds no public route and refuses non-loopback addresses (including
`0.0.0.0`, `[::]`, hostnames and port 0) at startup. Bench reports carry
`control_ops_scope: "eight_closed_families"` and per-process
`control_ops_by_process` entries with `measured`, `before` and `after`;
`control_ops_summed` is emitted only when both processes are measured and the
addition does not overflow. `eggui_events_appended_total` and
`eggui_event_flush_ms` cover the generation-event append and coalescing-flush
paths.

### Release measurement procedure

Capacity claims require a named host, a release build, and a recorded workload;
debug-build numbers are labelled non-capacity and must not be quoted as service
objectives. For a comparable run:

1. Record the host and profile: CPU model and core count, RAM, OS/kernel,
   architecture/target triple, storage type, free disk, `rustc` version, git
   commit, build profile, and the sha256 of both binaries.
2. Build and keep the server and benchmark from the same tree. `eggui-bench`
   starts the sibling `eggui` binary, so pair `target/release/eggui-bench` with
   `target/release/eggui`. A before/after comparison must name which server
   binary each side used; do not rebuild the baseline between rows.
3. Record topology (single or router plus content node), control backend
   (`sqlite` or `postgres`), attachment backend (`local` or `s3`), stored and
   active account counts, stream count, and corpus bytes/compressibility. Use a
   fresh harness-owned scratch directory for every row. Secrets belong only in a
   private mode-0600 `--backend-config` file, never in arguments, reports, logs or
   committed files. Postgres rows require a dedicated empty benchmark database.
4. Keep fixture setup separate from scenario timing. `eggui-bench --stored-accounts
   N --active-accounts K` creates N accounts through the admin API and activates
   only the K users a scenario needs; `setup_ms` is reported separately and is not
   part of scenario percentiles. The legacy `--accounts N` activates all N.
5. Report request failures, premature closures, `eggui_store_busy_total` delta,
   control-operation deltas and replay/flush deltas with the percentiles. A
   refused, timed-out or corrupted row is an unmeasured/failed row with its
   reason, not a percentile sample.
6. Note monitor limits: whole-invocation server RSS and CPU samples include
   fixture setup and corpus upload and are not steady-state; wall duration
   includes corpus opens when a row uses the attachment corpus, while an admin
   scrape starts after corpus open. Shared-host load must be recorded. Do not
   smooth noisy 50-stream or scrape rows into a single claimed bound.

The shipped `eggserve-server` HTTP connection cap is 64. A harness opening more
simultaneous client connections than that cannot complete the scenario; record
such a row as unmeasured (or change the product limit in a separately approved
plan) rather than treating transport refusals as node capacity. The node-wide
SSE admission limit (`EGGUI_NODE_MAX_STREAMS`, default 256) is separate from that
HTTP connection cap.

Example release commands (run from the repository root; adjust stored/active
counts and backend options to the row being measured):

```sh
cargo build --release -p eggui-server --bin eggui
cargo build --release -p eggui-bench --bin eggui-bench
./target/release/eggui-bench probe --stored-accounts 10000 --probe-requests 90 --probe-rps 10
./target/release/eggui-bench stream --stored-accounts 200 --active-accounts 50 --streams 50
./target/release/eggui-bench stream --stored-accounts 200 --active-accounts 50 --streams 50 --scrape-interval-ms 100
```

Router/Postgres/S3 rows add `--topology router --control-backend postgres` and
(where bucket attachments are measured) `--attachment-backend s3` with a private
`--backend-config`; Postgres must be reachable first. The current measured
baseline, exact commands, unmeasured rows and host caveats are in
[the 2026-12-14 capacity baseline](../plans/research/2026-12-14-capacity-baseline.md)
and [the H022 closure record](../plans/closure/hosting/022-status.md).

## Due-work index

Control schema 5 adds `account_schedule`: one row per account and worker kind,
holding the next instant at which that account has work and an expiring lease. The
five ticking worker loops — scheduled tasks, library maintenance, memory extraction,
memory maintenance and coding maintenance — ask it which accounts are due before
opening a runtime, so a tick costs the work that is due rather than the number of
accounts on the host. Memory extraction and memory maintenance use distinct rows
(`memory` and `maintenance`), so a claim by one loop cannot advance the other
loop's due instant. A row is claimed under a 60-second lease, so a second loop or a
second process waits for the lease instead of running the same account twice; the
lease is what H013's worker fleet will rely on. Producers pull a row forward when a
task, a bot wake or an extraction job is created. A loop never advances a row by more
than 60 seconds of safety slack, so a producer the binary does not know about costs a
minute of latency rather than a lost occurrence. The table lives in the control
database, because content is per account and the control plane is the only shared
state; H011 ports it to Postgres without changing its shape.

## Not delivered

Windows service units, built-in TLS or ACME in EggUI, a messaging bridge and
push notifications remain out of scope. The responsive web app remains the UI;
no offline service worker or push service is added.

A multi-node cluster is delivered as a placement and routing model, not as
automatic failover. Nothing watches for a lost node and moves its accounts by
itself: recovery is the operator procedure above, and its cost is the backup
interval, because the bytes come from the last backup. The router trust token is
implemented as a configured-token check: deployments without
`EGGUI_ROUTER_TOKEN_FILE` keep the existing admission rule, and a node with the
file requires the matching token on router-forwarded placement requests. A
request that reaches a node directly is not weaker than one that reaches the
router, because the node applies the same Host, Origin and session admission
the router applies, but the router's address and the node's port should still
be reachable only by the nodes.

This milestone did not verify a systemd boot, a launchd boot, a real TLS proxy
host, or a public-URL browser login/SSE run; those require external deployment
hosts and a reachable public URL.
