# Hosted deployment and remote access

> **Status: not ready for public exposure.** These artifacts supervise a
> loopback-only EggUI process and provide reverse-proxy examples, but the
> current binary does not implement the hosted public-URL/trusted-proxy
> contract. Do not expose this build to the Internet through these examples.

## Implemented now versus operator steps

The binary currently accepts `--bind` (loopback addresses only), `--widget-port`,
`--config`, `--data-dir`, and `--config-dir`. It rejects non-loopback binds. It does
**not** accept `--public-url` or `--trust-proxy`; both are **not yet implemented**.
Consequently, the planned startup contract—refuse remote bind unless an HTTPS
public URL and trusted forwarding peer are configured—does not exist yet.
There is no public-URL setting and forwarded headers are not trusted. The app
also checks the request Host and Origin against its listener origin, so the
examples below cannot make this build work at an external HTTPS origin.

EggUI has no TLS listener. TLS termination and certificate issuance/renewal are
operator responsibilities of nginx, Caddy, a load balancer, or a WAF. The
service units bind to `127.0.0.1:4173` and use only flags accepted by this
binary. Install the units for supervised **local** operation, not as evidence
that public access is supported.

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
sudo install -d -o eggui -g eggui -m 0700 /var/lib/eggui/data /var/lib/eggui/config
sudo install -d -o root -g root -m 0700 /etc/eggui
# Create /etc/eggui/eggui.env with a protected editor or secret manager.
sudo chown root:root /etc/eggui/eggui.env
sudo chmod 0600 /etc/eggui/eggui.env
~~~

Keep the data directory at mode 0700, database files at 0600, and secret files
(including the EnvironmentFile) at 0600. EggUI creates private directories and
restricts database/config files on Unix; verify modes after installation and
upgrades. Keep config files under the service user's control where the app
needs to update provider settings.

## Reverse proxy and firewall

See the [nginx](../deploy/nginx/eggui.conf) and
[Caddy](../deploy/caddy/eggui.caddy) examples. The nginx file is standalone and
uses placeholder certificate paths. Caddy's example relies on Caddy's own
automatic HTTPS/ACME. In both cases, the proxy is a separate service that owns
TLS; EggUI remains plain HTTP on loopback. That is not EggUI built-in TLS or
ACME, and forwarded headers do not become trusted by the current binary merely
because the proxy sends them.

For a future supported hosted deployment, allow inbound HTTPS (TCP 443) only to
the TLS proxy; allow HTTP (TCP 80) only if it is needed for redirect or
certificate validation. Do not open EggUI's port 4173 to the network. Restrict
SSH/administration to the operator's management network. Keep the app upstream
on loopback or a private interface accessible only to the proxy. These firewall
rules are operator actions, not app-enforced network policy.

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

## Limits, health, and readiness

The implemented login limiter allows five failed attempts per normalized
username/source-address pair in a rolling 15-minute window. It returns HTTP 429
with rate_limited and retry_after_ms. The counter is in memory and resets on
restart. Its fixed constants live in the server auth code; this build has no
administrator setting for the limit. The planned general API budget, global
address budget, and per-account SSE stream cap are not yet implemented and are
not configurable.

GET /api/v1/healthz is the implemented public liveness/health endpoint. There
is no GET /api/v1/readyz readiness endpoint in this binary; do not claim
migration/account readiness checks or configure a readiness probe against a
nonexistent route. The server's eggui doctor checks local directories, embedded
assets, database integrity/schema, attachments, provider settings, provider
environment variables, and Eggsearch configuration; it is not a remote
readiness API.

## Not delivered

This artifact/documentation change does not deliver Windows service units,
built-in TLS or ACME in EggUI, a messaging bridge, push notifications, or a
multi-node cluster. It also does not implement public-URL/trusted-proxy support
or a readiness endpoint in the binary. The responsive web app remains the UI;
no offline service worker or push service is added.
