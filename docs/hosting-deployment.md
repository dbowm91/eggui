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
is included.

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

## Limits, health, and readiness

The login limiter allows five failed attempts per normalized username/source
address pair in a rolling 15-minute window. In addition, the Server tab controls
per-account API requests/minute and burst, global per-source-address
requests/minute and burst, and concurrent SSE streams per account. Defaults are
600/minute, burst 60, and 8 streams. Limits are persisted in the control
database and applied immediately. The counters that enforce them are rows too:
an API bucket is a token bucket keyed by account or source address, and a
stream slot is a lease with a 15-second heartbeat and a 30-second expiry, so
every node sharing one control plane shares one budget. While that plane is
unreachable a node falls back to its own in-memory limiter, which is weaker
across nodes but never absent, and a crashed node's stream lease expires.
Exceeded budgets return HTTP 429, `rate_limited`, and `Retry-After`. Editable bounds are 1–60000 requests/minute, bursts
1–10000, and 1–128 streams.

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

## Due-work index

Control schema 5 adds `account_schedule`: one row per account and worker kind,
holding the next instant at which that account has work and an expiring lease. The
five ticking worker loops — scheduled tasks, library maintenance, memory extraction,
memory maintenance and coding maintenance — ask it which accounts are due before
opening a runtime, so a tick costs the work that is due rather than the number of
accounts on the host. A row is claimed under a 60-second lease, so a second loop or a
second process waits for the lease instead of running the same account twice; the
lease is what H013's worker fleet will rely on. Producers pull a row forward when a
task, a bot wake or an extraction job is created. A loop never advances a row by more
than 60 seconds of safety slack, so a producer the binary does not know about costs a
minute of latency rather than a lost occurrence. The table lives in the control
database, because content is per account and the control plane is the only shared
state; H011 ports it to Postgres without changing its shape.

## Not delivered

Windows service units, built-in TLS or ACME in EggUI, a messaging bridge, push
notifications, and a multi-node cluster remain out of scope. The responsive web
app remains the UI; no offline service worker or push service is added. This
milestone did not verify a systemd boot, a launchd boot, a real TLS proxy host,
or a public-URL browser login/SSE run; those require external deployment hosts
and a reachable public URL.
