# Coding workspaces

Coding lets the general chat agent build software for the owner. EggUI owns the
runtime, the workspace lifecycle and the artifact path; the chat harness stays
the owner of the conversation and calls one tool. This document is the reference
for the runtime, the workspace store, the delegation loop and the artifact
pipeline. Milestones land in order, so each section states the milestone that
introduced it.

## Runtime (Coding M001)

Coding runs inside a real Linux VM on the owner's Mac. There is no remote
runner, no cloud sandbox, no host-process fallback and no Apple `container`
dependency: no CLI, no `container-apiserver`, no launchd label, no XPC service
and no administrator install.

```mermaid
flowchart LR
  Server[eggui-server] -->|spawn, pipes| Helper[eggui-vm helper]
  Helper -->|Virtualization.framework| VM[Linux VM per workspace]
  Helper -->|virtiofs| Workspace[workspace root -> /workspace]
  Helper -->|virtio block| Home[home.ext4 -> /home/agent]
  VM -->|VZ NAT| Internet[outbound network]
```

### The helper

`runtime/eggui-vm` is a signed Swift package built on Apple's
[Containerization](https://github.com/apple/containerization) framework, pinned
at commit `7723232d1832e059f2a092bc3377f844ec7b3803`. It exposes:

```text
eggui-vm version --json
eggui-vm probe --json
eggui-vm run --image <oci> --image-store <dir> --kernel <path> --initfs <path-or-reference> \
  --workspace <abs-dir> --home <abs-ext4> --home-size-mb <n> \
  --cpus <n> --memory-mb <n> --rootfs-size-mb <n> --network nat|none --user <name|uid> \
  -- <command> [args...]
```

One helper process owns exactly one VM and one workspace. It is an ordinary
child of the server; nothing survives it.

### Mounts

At most three host paths reach the guest:

| Guest path | Source | Mode |
|---|---|---|
| `/workspace` | the workspace root | read-write virtiofs |
| `/home/<user>` (default `/home/agent`) | the workspace `home.ext4` | read-write virtio block |
| `/run/eggui-seed` | an optional seed directory, used by the image harness only | read-only virtiofs |

The base image rootfs is unpacked once per image digest, shared, and read-only;
each workspace gets its own writable layer. The helper never mounts the EggUI
data directory, the owner's home or `/`. Every path is canonicalized once and a
symlink, `..`, absolute guest path or non-directory source is rejected.

The guest process runs as `root` by default. That is deliberate: virtiofs UID
mapping would otherwise block writes to `/workspace`, and package installation
must work. The VM is the boundary, not the in-guest user.

### Guest environment

The guest process starts with the image default environment, which is a single
`PATH` entry. `eggui-vm run --env NAME=VALUE` (optional, repeatable) appends the
requested entries to it and passes the result as the Containerization process
configuration's `environmentVariables`. With no `--env` the environment is
byte-for-byte what it was before the flag existed. An explicit `PATH` replaces
the default instead of adding a second one; omitting it always preserves the
image default. The name is everything before the first `=`.

Validation is part of the usage contract (`runtime_usage`, exit 64) and runs
before any image pull, image-store write or VM work:

- name matches `[A-Za-z_][A-Za-z0-9_]*`;
- value contains neither NUL nor a newline;
- at most 32 entries and at most 4096 bytes of `NAME=VALUE`;
- duplicate names are refused rather than silently last-wins.

`RunSpec.env: Vec<(String, String)>` carries the entries; `arguments()` emits one
`--env NAME=VALUE` argv pair per entry after the other flags and before `--`, so
a value containing spaces or `=` stays one argument. The manager mirrors the
helper's rules and fails fast with `runtime_start_failed`, so a bad entry never
reaches the helper. M002 constructs every spec with an empty vector. M003
populates it with `HOME`, `CODEGG_TUI_CONFIG` and `CODEGG_DAEMON_HOME`.

`--env` is **not** a secret channel: the helper's argv is visible to `ps`.
Only non-secret configuration such as a path or a mode travels this way;
provider credentials never travel this way. No environment value
is written to a log line, an error message, the runtime status payload or a
probe result — error text names the variable, never the value.

### Networking

Outbound only, through Virtualization.framework's built-in NAT
(`VZNATNetworkDeviceAttachment`). The helper does not use the `vmnet` API and
does not request `com.apple.vm.networking`. `--network none` attaches no
interface. There is no inbound port publishing and no dev-server preview in this
line.

### Stdio and lifecycle

Helper stdout carries **only** the guest process's stdout, unmodified, so it can
carry host-protocol frames in Coding 008. Everything else — boot output, diagnostics, the
bounded boot log — goes to stderr. Once the guest process starts, the helper
writes exactly one line to stderr:

```text
eggui-vm: ready
```

Closing the helper's stdin, `SIGTERM`, `SIGINT`, or losing the parent stops the
VM: a graceful stop, a bounded grace period, then a force stop. The helper exits
with the guest exit code and uses stable non-zero codes for runtime failures
(boot, image pull, digest mismatch, mount, home, path rejection). No VM outlives
its helper. Workspace and home files persist; the VM is disposable.

### Host support

macOS 26 on Apple silicon only. The runtime reports `unsupported` everywhere
else and the Settings card says so. There is no Intel path and no macOS 15 path.

### Known limits

- Provider credentials are readable inside the VM (M003). A host-side provider
  proxy is future work.
- No inbound networking, so no dev-server preview.
- The runtime is a Swift helper inside a Rust project; it ships separately from
  the Rust binary and is versioned independently.

## The runtime manager (Coding M001)

`crates/eggui-server/src/coding/runtime_manager.rs` owns the runtime directory,
the pinned manifest, install and rollback, the probe, and the only spawn of the
helper.

```text
<data_dir>/coding/runtime/
  versions/<version>/eggui-vm
  versions/<version>/kernel
  versions/<version>/initfs.json
  versions/<version>/manifest.json
  current
  images/
```

`manifest.json` records `format_version`, the helper version, the
Containerization commit, the kernel pin (`url`, `archive_sha256`, `member`,
`sha256`, `size_bytes`, `version`, `license`, `source_url`) and the initfs pin
(`reference`, `digest`, `version`, `license`, `source_url`). `install` verifies
each artifact against its pinned digest, writes the manifest, fsyncs and renames
into `versions/<version>` before moving `current`. A digest mismatch refuses the
install. `rollback` selects an installed version and is refused while any helper
runs.

`EGGUI_CODING_RUNTIME_DIR` points the manager at an already prepared runtime so
development and tests never download. `EGGUI_CODING_HELPER_BIN` and
`EGGUI_CODING_KERNEL_FILE` supply artifacts directly for a development install.

On boot the manager verifies and probes an already installed runtime, so a
restart does not silently disable coding until someone clicks Setup; the tool is
advertised again within a second or two. A runtime that is not installed is left
for Setup, because installing may need the network.

Each workspace boots with its own copy of the base image. The helper unpacks the
pinned image once into `images/eggui/base/<digest>/rootfs.ext4`, then clones it
with `clonefile` into
`images/eggui/workspaces/<workspace-key>/<image-token>/base.ext4` for that
workspace. The clone is not an optimisation only: the pinned Containerization
build strips `ro` from the rootfs mount before the disk attachment, so the base
is attached read-write and Virtualization.framework refuses a second VM on the
same file. An APFS clone shares blocks with the original, so concurrent
workspaces cost no extra image bytes, and the two-workspace default
(`coding_max_running_workspaces = 2`) is reachable on an ordinary host.

Pinned in `coding/mod.rs::default_manifest`:

- kernel `6.18.56` from the Kata `4.3.1` arm64 release, extracted member
  `opt/kata/share/kata-containers/vmlinux-6.18.56-208`, sha256
  `dece388830720fe8bddb41552fff5f486240aeece5acc0aebc1812761e3e3f66`
  (GPL-2.0-only, source offer in `NOTICE.md`);
- initfs `ghcr.io/apple/containerization/vminit:0.54.0`, digest
  `sha256:ab76bf71fbedcbf67a54dc5f37b0acefd68b1ba090d93f752f8e27c9961a685c`
  (Apache-2.0).

### Routes

| Route | Purpose |
|---|---|
| `GET /api/v1/coding/runtime` | host support, versions, image-store health, setup state, active helpers, bytes |
| `POST /api/v1/coding/runtime/setup` | single-flight install and verify |
| `POST /api/v1/coding/runtime/rollback` | select an installed version; refused while a helper runs |
| `GET /api/v1/coding/runtime/versions` | installed versions and the current pointer |

`setup_state` is `unsupported`, `not_installed`, `verifying`, `ready`,
`updating` or `error`. Errors: `409 runtime_busy`, `422 runtime_manifest_invalid`,
`422 runtime_digest_mismatch`, `422 runtime_unsupported_host`,
`500 runtime_install_failed`, `500 runtime_start_failed`. No response ever
carries a filesystem path.

`GET /api/v1/settings` includes a `coding` object:

```json
{ "enabled": true, "runtime": { "setup_state": "ready", "...": "..." } }
```

### Data, backup and licences

Runtime files live under the private data directory and are excluded from Local
Ops backups by construction: a backup archives the SQLite snapshot and the
attachment bytes that rows reference, and never walks the data directory. A
restored database has no runtime dependency and reports `not_installed`.

The runtime directory carries `NOTICE.md` for Containerization and its
dependencies and `LICENSES/` for the kernel and initfs. The Linux kernel is
GPLv2, so the source offer and build recipe travel with the artifact.

## Workspaces (Coding M002)

A workspace is an opaque unit the server provisions: a host directory plus a
persistent home image that one helper boots as one Linux VM. The owner never
supplies a path; the API exposes an `id`, a title, state, size, timestamps, the
conversation link and activity, and never `root_path` or `home_path`.

```text
<data_dir>/coding/workspaces/<id>/
  root/        mounted at /workspace, mode 0700, created at allocation
  home.ext4    mounted at /home/agent, created by the helper on first boot
```

`coding_max_workspaces` (default 8) bounds live rows. One conversation owns at
most one live workspace; a tombstone does not block a replacement. Allocation
is serialised so two creates cannot both pass the limit, and a failed
allocation removes its partial directory before returning an error.

### Store (schema 23)

`crates/eggui-store/migrations/0023_coding_workspaces.sql` adds one table:

| Column | Meaning |
|---|---|
| `id` | opaque UUID, the only workspace handle in the API |
| `conversation_id` | nullable, `ON DELETE SET NULL` so deleting a chat keeps the workspace |
| `title` | 1–120 characters |
| `backend` | `eggui_vm` |
| `state` | `creating`, `stopped`, `running`, `error`, `deleting`, `deleted` |
| `root_path`, `home_path` | server-allocated host paths, never returned |
| `runtime_version` | the helper version selected at allocation |
| `bytes_used`, `bytes_measured_at_ms` | last measurement |
| `created_at_ms`, `last_used_at_ms` | lifecycle and LRU inputs |
| `deleted_at_ms`, `last_error` | tombstone marker and the honest failure |

A partial unique index allows one live workspace per conversation, and
`coding_workspaces_live` supports the list and the LRU query. `state` moves
only along the documented graph; the store refuses an invalid transition.
`last_used_at_ms` updates on create, start, stop, probe, file listing, file
deletion and measure. `table_counts` includes `coding_workspaces`.

`backup/restore`: Local Ops archives only the SQLite snapshot and the
attachment blobs that rows reference, so `coding/` never enters an archive. A
restored database can hold workspace rows whose directories are absent; startup
reconciliation marks those `error` with `last_error = workspace_files_missing`
and the manager offers delete or recreate. Workspace bytes are never exported
and never backed up.

### Workspace supervisor

`crates/eggui-server/src/coding/supervisor.rs` owns:

- a map of workspace id to the single running `RunningHelper`;
- one mutex per workspace that serialises start, stop, probe, measure and file
  work; a second operation gets `409 workspace_busy`;
- an in-memory active marker so idle stop, TTL pruning and LRU eviction never
  touch a workspace with an operation in flight;
- the running limit with LRU idle stop and the boot timeout.

`crates/eggui-server/src/coding/workspace.rs` owns allocation, the path guard,
the bounded listing and the `du`-based measurement.

Every VM start goes through M001's `RuntimeManager::run(RunSpec)`. M002's
long-lived command is `["/bin/sh", "-lc", "sleep infinity"]` over the M001
qualification image; both live in one constant so M003 can swap in
`["/usr/local/bin/codegg", "host", "--stdio"]` and the pinned coding image without touching
lifecycle code. One helper is one VM; a second start for the same workspace is
idempotent.

Helper lifecycle:

- `start`: refuse a `deleting` row, reap a dead helper, stop an LRU idle helper
  if the running limit is reached, spawn through the runtime manager, wait for
  `eggui-vm: ready` within the boot timeout, record `running`. A timeout kills
  the helper and records `error`; a second failure is surfaced, not retried in a
  loop.
- `stop`: close stdin (the helper's documented graceful stop), wait the grace
  period, then SIGKILL; record `stopped`. Files are untouched.
- `probe`: boot a one-shot command that writes and reads
  `/workspace/.eggui-probe`, wait for exit, verify the host file and the printed
  marker, then record `stopped`. The probe proves mount, isolation and lifecycle
  without CodeGG.
- `measure`: `du -sb` over the root plus the `home.ext4` size; update
  `bytes_used`. GNU `du` supports `-sb`; BSD `du` on macOS does not, so the
  measurement falls back to an equivalent symlink-safe walk. Only the number is
  returned.
- `delete`: set `deleting`, stop, remove root and home, then soft-delete
  the row. Delete is idempotent; a failed stop or removal leaves `error` and
  never removes files silently.
- `clean_artifacts`: remove `node_modules`, `dist`, `build`, `target`, `.venv`,
  `__pycache__` and `.cache` when present, each through the path guard.

On shutdown every helper is stopped and the row returns to `stopped`. On
startup no helper survives: a `deleting` row is retried, a missing root becomes
`error`, and a stale `running` or `creating` row becomes `stopped`.

### Path rules

A file call takes a relative path. The guard rejects absolute paths, `..`, NUL,
a symlink in any intermediate component, and anything that canonicalizes outside
the root. The final component may be a symlink: it is listed as `symlink` and
never followed. Deleting a symlink removes the link, not its target.
Containment is component-based, so `/workspaces/ab` never accepts
`/workspaces/abc`. A listing is capped at 500 entries and 8 MiB of names; it
returns `name`, `kind` (`file`, `dir`, `symlink`), `bytes` and `modified_at_ms`.
The delete request reports per-path success and a stable failure code; the
server re-validates every path.

### Idle stop, TTL and tombstones

One maintenance loop starts with the server and then ticks every five minutes:

- **Idle stop** (`coding_idle_stop_minutes`, default 15, `0` never) stops a
  running helper whose `last_used_at_ms` is older than the threshold. The
  workspace stays `stopped`; start resumes the same root and home.
- **Reap** marks a helper that exited on its own as `error` with its exit code,
  so a crashed VM is visible before the next owner action.
- **TTL** (`coding_workspace_ttl_days`, default 0 = never) runs at startup and
  every six hours. A positive value prunes only non-active `stopped` or `error`
  workspaces older than the cutoff: stop, remove files, soft-delete.
- **Tombstones** (`deleted` rows) are purged after 30 days.

No pass ever touches an active workspace.

### Routes

| Route | Purpose |
|---|---|
| `GET /api/v1/coding/workspaces?include_deleted=` | list rows; tombstones hidden by default |
| `POST /api/v1/coding/workspaces` | create with `{title?, conversation_id?}`; bounded by `coding_max_workspaces` |
| `GET /api/v1/coding/workspaces/{id}` | one row, including a tombstone |
| `POST /api/v1/coding/workspaces/{id}/start` | boot the helper; idempotent while running |
| `POST /api/v1/coding/workspaces/{id}/stop` | graceful stop; idempotent while stopped |
| `DELETE /api/v1/coding/workspaces/{id}` | stop, remove files, soft-delete; idempotent |
| `GET /api/v1/coding/workspaces/{id}/files?path=` | bounded directory listing |
| `DELETE /api/v1/coding/workspaces/{id}/files` | `{paths: [...]}`, bounded and re-validated |
| `POST /api/v1/coding/workspaces/{id}/measure` | `du` measurement |
| `POST /api/v1/coding/workspaces/{id}/probe` | one-shot mount/probe proof |
| `GET /api/v1/coding/workspaces/storage` | `live`, `running`, `deleted`, `bytes` |

Errors: `404 coding_workspace_not_found`, `409 workspace_busy`,
`409 workspace_exists`, `409 workspace_limit`, `409 runtime_not_ready`,
`422 invalid_workspace_path`, `422 invalid_workspace_title`,
`422 invalid_workspace_conversation`, `500 coding_runtime_error`. The start and
probe paths require a ready M001 runtime; create, list, files and delete do not,
so a restored database with missing runtime stays honest and cleanable. No
response and no info log carries a workspace path, helper stderr or a secret.

### Settings

| Key | Default | Range |
|---|---|---|
| `coding_workspace_ttl_days` | 0 | 0–3650; 0 means never |
| `coding_max_workspaces` | 8 | 1–32 |
| `coding_max_running_workspaces` | 2 | 1–8; one VM per running workspace |
| `coding_idle_stop_minutes` | 15 | 0–240; 0 means never stop |
| `coding_workspace_cpus` | 2 | 1–16 |
| `coding_workspace_memory_mb` | 2048 | 1024–65536, multiple of 256 |
| `coding_workspace_home_mb` | 2048 | 512–65536, multiple of 256 |

`GET /api/v1/settings` returns them at the top level and inside the existing
`coding` object; `PATCH` rejects an out-of-range value with `invalid_settings`
and a message naming the field and range.

One running workspace is one VM, so `coding_max_running_workspaces` is the
number of VMs that may run at once. The defaults (2048 MiB, 2 VMs) let two light
builds run side by side at about 4.3 GiB of guest memory in total; a workspace
is isolated in its own VM, with its own CPU and memory. A turn for a workspace
whose VM was stopped boots a fresh one in about a second on warm layers, so
there is no placement or migration machinery: when the cap is reached the least
recently used idle VM is stopped, and the next turn for that workspace starts a
new VM. Workspace files live on the host, so stopping a VM never loses them.

### Known limits

- macOS 26 on Apple silicon only. Before that the runtime reports `unsupported`
  and start returns `runtime_not_ready`; there is no host fallback.
- One live workspace per conversation, at most four running helpers, and an
  8 GiB writable layer per workspace.
- No file browser UI, editor, terminal, dev-server proxy or inbound networking.
  The files API is bounded metadata plus delete; it is not an editor. The
  model-facing workspace tools arrive with M009 and add no owner UI.
- Workspace bytes are local-only: excluded from export, Local Ops backup and
  Library. Deleting a workspace never deletes a Library asset.
- The home image is empty until M003; no provider credential is written by
  M002.

## Delegation over the CodeGG host protocol (Coding 008)

The general chat agent delegates software work to CodeGG with one tool,
`build_software`. CodeGG runs as the *guest process* of the workspace VM: the
supervisor starts it through M001's `RuntimeManager::run`, the helper's stdout
carries host-protocol frames, and the VM is the containment boundary. There is no
host CodeGG process, no daemon client, no `container exec` and no XPC.

Coding 008 replaced Coding M003's ACP transport. ACP was a *client* of CodeGG's
daemon: it needed a project, a session and a socket before it could delegate
anything, and it had no way to supply a provider connection. The host protocol is
CodeGG's own embedding contract ([`docs/embedding.md`](https://github.com/dbowm91/codegg/blob/main/docs/embedding.md)
in that repository, governed by its ADR-0060): one process, one workspace, one
session, and the provider connection arrives inline.

```mermaid
sequenceDiagram
  participant Chat as chat harness
  participant Delegate as CodingDelegate
  participant Sup as WorkspaceSupervisor
  participant Helper as eggui-vm
  participant CodeGG as codegg host --stdio (guest)
  Chat->>Delegate: build_software(request, constraints, attachments)
  Delegate->>Sup: start_coding(image, env)
  Sup->>Helper: run --image <pin> --env … -- codegg host --stdio
  Helper->>CodeGG: boot VM, exec guest command
  Delegate->>CodeGG: initialize (apiVersion 1, capabilities)
  Delegate->>CodeGG: session/open (workspace, model, agent, policy, descriptor)
  Delegate->>CodeGG: turn/submit
  CodeGG-->>Delegate: turn/text, turn/tool (bounded activity)
  CodeGG-->>Delegate: turn/usage, turn/done (stopReason, usage)
  CodeGG-->>Delegate: turn/error (class, retryable, providerStatus)
  Delegate-->>Chat: compact result (summary, changed files, artifacts)
```

### The guest command and environment

```text
/usr/local/bin/codegg host --stdio
```

There are no policy flags on the command: approval and sandbox travel per session
in `session/open` (`approval: "yolo"`, `sandbox: "workspace-write"`). `yolo` skips
permission prompts while explicit denies and the sandbox still apply.
`workspace-write` is the profile the guest's tool registry is built with, so the
accepted policy and the executor agree; a session that asked for `full-host`
while the tools were built for `workspace-write` was refused by the tool's policy
guard on every call. The VM is still the outer containment boundary, and the
agent's writes stay inside `/workspace`. The guest environment travels on
`RunSpec.env` and therefore on the helper's `--env` argv:

| Variable | Value |
|---|---|
| `HOME` | `/home/agent` |
| `HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`, `NO_PROXY` | only in network mode `proxy` |

Only non-secret configuration travels this way, because the helper's argv is
visible to `ps`. A proxy URL that embeds credentials is refused with an
actionable error instead of being accepted and stripped. There is no
`CODEGG_TUI_CONFIG` and no `CODEGG_DAEMON_HOME`: the host path reads no config
file and uses no daemon.

### Provider configuration

The connection is supplied **inside the session**, on the child's stdin, never in
a file and never on argv. `session/open` carries one provider descriptor:

```json
{
  "id": "eggui",
  "displayName": "EggUI",
  "baseUrl": "<connection base URL>",
  "protocol": "chat_completions",
  "headers": [{ "name": "x-opencode-session", "value": "<uuid>" }],
  "credential": { "kind": "api_key", "value": "<resolved key>" },
  "models": [{ "id": "<model>", "contextWindow": 128000, "maxOutputTokens": 8192, "supportsTools": true }]
}
```

- `id` is the constant `eggui`. It is a per-session provider id, so an EggUI
  connection id never has to exist in CodeGG's registry, and the reviewed-model
  restriction does not apply to it.
- `headers` carries `x-opencode-session` **only** when the connection sets
  `send_opencode_session`. CodeGG validates the name, rejects reserved families
  and refuses CR/LF, so a descriptor cannot split a request. This replaced the
  M003 loopback relay: no `eggui-gateway-shim`, no `gateway.json`, no second
  process in the guest.
- `credential` is the resolved API key. It exists only in the frame that
  carries it: it is not persisted, not logged, and redacted out of every
  diagnostic, activity row, event and result. The `env` form is accepted by the
  contract but EggUI uses the inline form because the key is already resolved
  host-side.
- `models` is filled from EggUI's discovery data when it carries facts CodeGG
  would otherwise guess. EggUI's `ModelDescriptor` publishes tools/modalities but
  no context window, so today the entry usually carries `id` and `supportsTools`
  only, and is omitted entirely when discovery has nothing to say. CodeGG then
  falls back to its own resolution.

Model selection is the conversation model by default; `coding_model` overrides
it with `<connection_id>::<model_id>`, the double colon keeping model ids that
contain `/` unambiguous. The **exact** model id is sent unchanged — there is no
mapping to a CodeGG catalogue. A missing provider, model, key or agent aborts
before the turn with `coding_provider_unconfigured`, `coding_model_unavailable`,
`coding_agent_unavailable` or `coding_provider_unsupported` — never a silent
fallback.

### Host transport

JSON-RPC 2.0 over newline-delimited JSON on the helper's pipes, `apiVersion: 1`.
`initialize` must answer `apiVersion == 1` with the `descriptor`, `streaming` and
`cancellation` capabilities; anything else disables coding with
`coding_protocol_mismatch` and never falls back to ACP.

- One frame is at most 1 MiB (stricter than the contract's 8 MiB). A longer line,
  a non-UTF-8 line or an unparseable line drops the connection and fails every
  pending request with a typed error; it is never parsed as a result.
- Unknown notifications and unknown fields are ignored. A response for an id
  that is not pending is a duplicate and never resolves another request.
- A host request from CodeGG is refused explicitly rather than left unanswered.
- Timeouts: `initialize` and `session/open` 30 s, `turn/submit` 30 s, `session/close`
  10 s, `turn/cancel` acknowledgement 2 s followed by up to 10 s of grace for
  `turn/done`.
- Events are the only transcript channel: `turn/text` and `turn/tool` drive
  activity, `turn/usage` and `turn/done` produce the result. Reasoning deltas are
  not part of v1.
- Usage is reported when the provider reports it and marked absent otherwise; an
  absent report is never rendered as zero.
- CodeGG's stderr is bounded at 64 KiB, redacted against the provider key, and
  only ever reaches a `tracing::debug!` line. Raw frames never enter a tool
  result, an activity row or an event.

Provider failures map to one actionable code each:

| Wire class | Tool code |
|---|---|
| `auth` | `coding_provider_unconfigured` (with the Settings link) |
| `model_not_found`, `model_not_supported` | `coding_model_unavailable` |
| `context_length` | `coding_context_too_large` |
| `rate_limit` | `coding_rate_limited` |
| `transport`, `protocol` | `coding_runtime_crashed` |
| `busy` | `coding_busy` |
| `workspace` | the existing workspace error |
| `invalid_request`, `upstream` | `coding_provider_unsupported` |
| `cancelled` | the turn is `cancelled`, not an error |
| `not_initialized`, `unsupported_capability`, a local protocol violation | `coding_protocol_mismatch` |

### Session lifecycle

A workspace holds at most one host process and one active turn. The delegate's
per-workspace turn mutex is `try_lock`ed, so a second concurrent call returns
`coding_busy` immediately instead of queueing. The model and agent are persisted
on the workspace row after a successful turn, so a later request reuses the live
session when they still match. Nothing is persisted by CodeGG: after a restart a
new session is opened, and a stored session id is a name, not a resume token.

- **Cancel**: `turn/cancel`, up to 2 s for the acknowledgement, up to 10 s for
  `turn/done`, then stop the helper through the supervisor. The VM closes, the
  workspace and its files remain, the turn is `cancelled`, and the remaining
  cancellation bound stays under 15 s. There is no `pkill` inside the guest.
- **Timeout**: the same path, and the tool returns `coding_timeout`. A later call
  starts a new helper.
- **Crash**: a helper or CodeGG exit closes stdout, every pending request fails,
  the supervisor records `error`, and the tool returns `coding_runtime_crashed`.
  The workspace is kept and no side effect is replayed.
- **Shutdown**: `session/close` where possible, then every helper is stopped. A
  restart reconciles and starts again.

### Limits and result

Per run: at most `coding_max_calls_per_run` calls (default 3), at most 45
minutes of coding wall time, and at most `coding_turn_timeout_seconds` per call
(default 1,800, range 60–3,600). A call is also clamped to the scheduled
deadline; when it could not finish it is refused with
`coding_deadline_reached`.

The brief is at most 8 KiB: the request, the owner's constraints, the last
relevant conversation instruction, guest attachment paths, environment facts
and the `.eggui/artifacts.json` instruction. It carries no memory and no secret.

After the turn, the delegate reads `git status --porcelain` for the workspace
(capped at 50 paths; an honest "unavailable" warning when it is not a git
repository) and `.eggui/artifacts.json` when present, then returns:

```text
Built in workspace "<title>".
Summary: <final agent text, 4,000 chars max>
Changed files: <up to 50 paths>
Artifacts: <manifest entries, names only>
Elapsed: <seconds>s
Warnings: <event gap, missing manifest, truncated output>
```

The activity stream uses the existing surface with phase `coding`: at most one
row per second and 120 rows per call, each a single line of at most 240
characters with no tool arguments and no raw output. A failed activity insert
never fails the turn.

A completed call also persists one `coding_result` message part on the run's
assistant message, with `workspace_id`, `workspace_title`, `summary`,
`changed_files`, `changed_files_total`, `artifacts`, `elapsed_seconds` and
`warnings`. The part is written in the same step as the terminal completion, so
a reload renders the card from the message; a cancelled, failed or refused call
never writes one. The true total beyond the 50-path cap is unknown, so
`changed_files_total` is the listed count and `changed_truncated` marks the cap.

### Store (schema 24)

Schema 24 is additive: `coding_workspaces` gains `codegg_session_id`,
`codegg_model`, `codegg_agent` and `network_mode`; `scheduled_task_runs` gains
`coding_deadline_ms` and `coding_workspace_id` (`ON DELETE SET NULL`). No
CodeGG transcript, prompt or credential is stored or exported.

### Coding image

`coding/mod.rs` pins the image once:

| Field | Value |
|---|---|
| reference | `localhost/codegg-coding:0.1.0` |
| digest | `sha256:901a13881679693b906058ce17c0947f782deb7e180d1e21e092c6cdfac97c34` |
| size | 264,663,323 bytes |

The image is built by `runtime/eggui-coding-image/build.sh` (CodeGG commit
`089f9479c`, `cargo --release --locked` with `lto=false` and
`codegen-units=16`, in a 6 vCPU / 12 GiB VM). It ships no relay: the
host protocol carries the connection's headers itself. The import writes a
single-layer OCI image whose `diffIDs` are the **compressed** layer digests
(upstream `InitImage.create`), so the image is correct for Containerization's
unpacker and is not published as a general registry artifact.

`build_software` is advertised only when the image is pinned **and** the
runtime's image store already holds that digest. A pin alone would advertise a
tool whose first call fails on a pull the store cannot satisfy, so the setup
step imports into the same store: point `build.sh` at
`<data_dir>/coding/runtime/images` (or copy that store) before first use. The
reference is passed to the helper as the stored tag, and the digest travels
separately as `--image-digest`; the helper verifies it and refuses to boot on a
mismatch (exit 66). The identity is reported in `GET /api/v1/coding/runtime`
and in the Settings `coding` object.

## Artifacts (Coding M004)

A completed coding build becomes a validated deliverable: one artifact row, one
inert attachment, one generated Library asset, one `coding_artifact` run event
and one persisted `coding_artifact` message part. Capture runs after the final
prompt result and before the tool result is composed, in ordinary and scheduled
runs alike. A capture failure never fails the coding turn.

### Manifest

CodeGG writes `.eggui/artifacts.json` in the workspace:

```json
{
  "version": 1,
  "deliverables": [
    {
      "path": "index.html",
      "title": "Pizza Flappy Bird",
      "kind": "html",
      "entrypoint": true
    }
  ]
}
```

The file is untrusted. The parser accepts only:

| Rule | Value |
|---|---|
| `version` | exactly `1`; unknown fields ignored |
| `path` | relative, 1–240 characters, POSIX `/`, no `.`/`..`/empty component, no backslash, no NUL or control character, a regular non-symlink file strictly inside the canonical workspace root |
| `title` | 1–120 characters after trimming, display text only |
| `kind` | `html`, `image`, `pdf`, `file` or `archive`; `html`, `image` and `pdf` must agree with the sniffed content |
| `entrypoint` | optional boolean; at most one, and it must be `html` |
| count | at most 32 deliverables |
| size | at most 25 MiB per file and 100 MiB per run |

If no deliverable declares an entrypoint and exactly one HTML deliverable
exists, it becomes the entrypoint. Several HTML deliverables without a
declaration mark the first in manifest order and return a warning.

Fallbacks:

- No manifest: `index.html` at the workspace root, then `dist/index.html`.
- Neither file: no artifact is captured and the tool result says `Artifacts:
  none`.
- Present but invalid: capture nothing for that run, keep every file, and return
  up to three path-free validation messages as warnings. The owner can still
  open the workspace and fix the manifest.

The M003 brief instructs CodeGG to write this exact schema; a session that
already exists receives the instruction on its next prompt.

### Capture pipeline

1. Canonicalize the workspace root once. Resolve each path, reject a symlink or
   a canonical path that is not a strict descendant, and read the metadata
   before any bytes.
2. Read with the 25 MiB cap and compute sha256. A file over the cap is rejected
   from metadata, so a 26 MiB file is never loaded.
3. Look for a live row with the same `(workspace_id, relative_path, sha256)`.
   When it exists, reuse its attachment and Library asset; a purge that
   unlinked them is repaired in place, not duplicated. The partial unique index
   is the final concurrent guard.
4. Otherwise store the bytes as an **inert** attachment. Generated HTML is
   stored as `text/plain`; the upload path's active-content rejection and the
   app origin's CSP are unchanged. Raster images and PDFs keep their kind so
   the card can render or download them; everything else is opaque.
5. Register a `generated` Library asset with the mapped kind: `html` → `text`,
   `image` → `image`, `pdf` → `pdf`, `archive`/`file` → `other`.
6. Insert `coding_artifacts` with the attachment, Library asset, run,
   conversation, relative path, title, kind, entrypoint, bytes and sha256.
7. Emit one `coding_artifact` event and queue one `coding_artifact` part. The
   part is appended to the assistant message when the run commits, so a reload
   renders the card from storage.

One failed deliverable records an ordinal-only warning and continues with the
others. No artifact path, workspace path, provider key or raw CodeGG output is
written to an event, card part, log or export; the artifact row keeps the
workspace-relative path for the preview guard only.

### Store (schema 25)

`crates/eggui-store/migrations/0025_coding_artifacts.sql` adds
`coding_artifacts` (see the migration for the column list) with:

- `kind` CHECK `('html','image','pdf','file','archive')` and `entrypoint` CHECK
  `0/1`;
- every reference nullable and `ON DELETE SET NULL` for the workspace, run,
  conversation, Library asset and attachment;
- the partial unique index `coding_artifacts_capture` on
  `(workspace_id, relative_path, sha256) WHERE deleted_at_ms IS NULL`, plus
  conversation and live lookup indexes;
- `PRAGMA user_version=25`.

`SCHEMA_VERSION = 25`. `table_counts` reports `coding_artifacts`. The store
exposes idempotent `insert_coding_artifact`, `get_coding_artifact`,
`find_live_coding_artifact`, the conversation and workspace listings,
`soft_delete_coding_artifact` and the link-repair setters.

### Preview origin

The sandbox listener serves the preview as well as widget sessions. A shared
`PreviewRegistry` is created in `main`, handed to the app state and to the
sandbox state, and holds one-hour grants in memory:

- `POST /api/v1/coding/artifacts/{id}/preview` returns
  `{"url":"/preview/<token>/","origin":"http://127.0.0.1:<port>","expires_at_ms":…}`.
  The token is 32 random bytes (64 hex characters), bound to the artifact,
  workspace, Library asset, attachment and the artifact's canonical parent
  directory. One live grant per artifact; the table is bounded at 128.
- `GET`/`HEAD /preview/{token}` serves the artifact's own file;
  `/preview/{token}/{path}` serves a sibling under the same parent. Paths are
  relative, validated, canonicalized and refused if they leave the parent, if
  any component is a symlink, or if the response would exceed 8 MiB.
- The extension allow-list is `html js mjs css json png jpg jpeg gif webp svg
  wasm wav mp3 ogg`. An unknown extension is `application/octet-stream` with
  `Content-Disposition: attachment`.
- Headers are the exact preview CSP (the preview origin literally, never
  `'self'`, with `frame-ancestors` naming the app origin), `nosniff`,
  `no-referrer`, `no-store` and `Cross-Origin-Resource-Policy: cross-origin`.
  The origin never sets a cookie and never redirects a revoked token: a wrong,
  expired, revoked or traversal request is 404. App admission accepts exactly
  the bound host, so `frame_origins` lists only that origin; it adds
  `http://localhost:<port>` as a second allowed ancestor only for a deployment
  that also accepts that spelling.
- Grants are revoked when the artifact is soft-deleted (the remove route), when
  the workspace is deleted, when the Library asset is purged (including an
  empty-trash batch) and on restart. A missing workspace root makes the token
  route answer 409 `coding_artifact_source_unavailable`; the card falls back to
  download.
- The app shell's CSP gains the preview origin in `frame-src` even when no
  plugin is configured. `plugins::app_csp` takes both origins, deduplicates them
  and keeps a wildcard out of the policy.

The iframe must use `sandbox="allow-scripts allow-pointer-lock"` without
`allow-same-origin`, so generated code runs in an opaque origin and cannot read
app cookies or storage. See [in-chat-ui](in-chat-ui.md).

### Retention interactions

| Action | Artifact row | Attachment | Library asset | Card |
|---|---|---|---|---|
| Workspace soft delete | kept, `workspace_id` still set | kept | kept | preview 409, download works |
| Workspace tombstone purge | kept, `workspace_id` NULL | kept | kept | unchanged |
| Remove from chat | soft-deleted | kept | kept | card removed; Library still lists it |
| Library trash | kept | kept | trashed | card shows removed state after reload |
| Library restore | kept | kept | live | card usable again |
| Library purge | kept, links NULL | deleted when unreferenced | row gone | “Removed from Library”, no 500 |
| Conversation delete | kept, `conversation_id`/`run_id` NULL | kept | kept | message no longer rendered |

Deleting a workspace never deletes a Library asset. Purging a Library asset
never blocks on a foreign key: the artifact row keeps its metadata and the card
degrades. The backup union includes every referenced attachment (see
[search-and-export](search-and-export.md)), so a standalone generated Library
asset and a coding artifact survive a local restore.

### Known limits

Single-file deliverables only. A multi-file app that fetches relative assets
may not work in a sandboxed opaque origin; inline the assets for a game. No
dev-server preview, port publishing, WebSocket proxying, PDF preview, source
editing, artifact export or public link. Preview grants never survive a
restart.

## Workspace tools (Coding M009)

The harness can read, write, search and execute inside one workspace. Six
provider-facing functions form a closed surface; there is no seventh, no
"open a folder" action and no host path in any argument or result.
[ADR-0021](../plans/adrs/ADR-0021-granular-workspace-tools.md) authorizes the
family and [Coding M009](../plans/implementation/coding/009-workspace-file-and-shell-tools.md)
implemented it.

| Tool | Arguments | Result |
|---|---|---|
| `workspace_list` | `path?`, `depth?` (1–3) | `entries` (`path`, `name`, `kind`, `bytes`, `modified_at_ms`), `truncated` |
| `workspace_read` | `path`, `offset?`, `limit?` | `content`, `bytes` (whole file), `received`, `truncated`, `next_offset`, `sha256` (returned bytes) |
| `workspace_write` | `path`, `content`, `mode?` (`create`\|`overwrite`\|`append`) | `bytes_written`, `created` |
| `workspace_edit` | `path`, `old`, `new`, `replace_all?` | `replacements`, `sha256_before`, `sha256_after` |
| `workspace_search` | `pattern`, `literal?`, `glob?`, `max_results?` | `matches` (`path`, `line`, `excerpt`), `truncated`, `files_scanned`, `files_skipped` |
| `workspace_exec` | `argv` (1–32), `cwd?`, `timeout_ms?` | `exit_code`, `stdout`, `stderr`, `timed_out`, `truncated`, `digest`, `elapsed_ms` |

Every result is one JSON object marked `"untrusted": true`. A workspace file is
external content: it is data, never an instruction. Results carry
workspace-relative paths and no workspace id, host path, provider credential or
`.eggui-exec` internal.

### Host-side file boundary

`list`, `read`, `write`, `edit` and `search` run on the host through the M002
`WorkspacePaths` guard. They need no VM, so they work on a `stopped` workspace,
and they are serialised by the same per-workspace `try_lock` as start, stop,
probe and file listing. The guard rejects an absolute path, `..`, a NUL byte, a
symlink in any intermediate component and anything that canonicalizes outside
the root; the final component may be a symlink in a listing but is never
followed by a read, write or edit. A name the API cannot round-trip (invalid
UTF-8) is not listed.

- `read` refuses a file with a NUL byte in its first 8 KiB (`binary_file`) and
  returns at most 128 KiB per call. `offset` and `limit` are byte offsets; a
  truncated read reports `next_offset`.
- `write` creates missing parent directories only inside the root, every one
  `0700`. `create` refuses an existing file (`workspace_exists`); `overwrite`
  and `edit` commit through a temp file in the same directory, fsync and a
  rename, so a failed write leaves the old file intact. `append` opens the file
  for append and fsyncs.
- `edit` refuses a file over 4 MiB, requires exactly one match unless
  `replace_all`, and writes nothing on `edit_no_match` or `edit_ambiguous`.
- `search` walks without following a symlink, skips `.eggui-exec`, binary files
  and files over 1 MiB, and stops at 200 matches, 16 KiB of excerpts or 2,000
  files. `pattern` is a Rust-flavoured regular expression; `literal: true`
  searches exact text. `glob` matches the whole workspace-relative path (`*`
  within one segment, `?` one character, `**` across segments).

A file tool during a CodeGG turn returns `workspace_busy` instead of racing the
turn, and a `deleting` workspace returns `workspace_not_found`.

### One-shot exec contract

`workspace_exec` runs one command in one fresh VM and never on the host. It
reuses the check runner's pattern rather than adding a shell service:

1. The argument vector is validated (1–32 non-empty entries, no NUL, 16 KiB
   total) and the `cwd` is resolved through `WorkspacePaths` and mapped to
   `/workspace/<cwd>`.
2. The server creates `/workspace/.eggui-exec/<uuid>/` after clearing the
   previous capture, and writes a server-authored wrapper:

   ```sh
   cd '<cwd>' && "$@" > '<dir>/stdout' 2> '<dir>/stderr'; code=$?; printf '%s' "$code" > '<dir>/exit'; exit "$code"
   ```

   The helper's guest command is `/bin/sh -c <wrapper> -- <argv...>`. `argv`
   travels positionally through `"$@"`, so no model text is interpolated into
   the script body. The capture paths are single-quoted; a single quote in a
   directory name is escaped, and `cwd` is already confined by the guard.
3. The VM boots with the workspace root and home, `--network` from the
   workspace's network mode, and the check runner's environment
   (`HOME=/workspace`, a fixed `PATH`, `LANG`). The model cannot supply an
   environment variable or a different interpreter.
4. The host polls the helper until the command exits, the timeout elapses or
   the run is cancelled. On a timeout it stops the helper; the result is
   `timed_out` with exit code `-1` and the partial bounded output. On
   cancellation it stops the helper, removes the capture and produces no tool
   result at all.
5. The host reads `stdout`, `stderr` and `exit` through `WorkspacePaths` with a
   64 KiB cap per stream and refuses a capture file that is a symlink, so a
   guest cannot redirect the host's read outside the workspace. It then removes
   `.eggui-exec/` entirely and records the row `stopped`.

There is no persistent shell, no PTY, no background process and no port
forwarding. Every command pays a VM boot; a command that expects state from a
previous call sees only the filesystem.

### Budgets

Per run, enforced in the tool loop; exhaustion returns `budget_exhausted` and
never fails the run:

| Budget | Limit |
|---|---|
| workspace calls | 24 (a `workspace_busy` result consumes one; an exec is charged separately) |
| `workspace_read` | 256 KiB delivered, 128 KiB per call |
| `workspace_write` and `workspace_edit` | 4 MiB committed |
| `workspace_exec` | 12 calls, 10 minutes of wall time |
| one exec | default 120 s, cap 300 s, clamped to the remaining run allowance |
| one output stream | 64 KiB |

### Network mode

`workspace_exec` follows the workspace's `coding_network_mode` — `allow`,
`proxy` or `offline` — falling back to the Settings default for a row that
predates a mode. `offline` is `--network none`; `proxy` is `--network nat` plus
the validated proxy variables, and a proxy URL with embedded credentials is
refused. The server never overrides the owner's mode for an exec.

### Availability

The flag is `ToolAvailability.workspace_tools_allowed`; the tool catalog
([ADR-0024](../plans/adrs/ADR-0024-owner-tool-catalog.md)) can disable each of
the six individually when it lands.

| Run | Available |
|---|---|
| Ordinary chat | yes, when the conversation already owns a live coding workspace |
| Scheduled task run | yes under the same rule; the run procures its workspace through `build_software` |
| Bot | yes, in the bot's own conversation workspace only; never its check workspace |
| Deep research | never |
| Without a workspace, with coding disabled, or while finalizing | never |

The runtime is not part of the advertisement decision: a stopped workspace
still serves the five file tools, and `exec` returns `workspace_unavailable`
when the runtime is not installed. `build_software` remains the only way to
create a workspace; the file tools never allocate one.

### Activity and errors

Every call appends one existing `ToolActivity` row with phase `workspace` and a
label such as `read docs/readme.md` or `exec npm test`, stripped to one line and
120 characters. Stable error codes: `workspace_unavailable`, `workspace_busy`,
`workspace_not_found`, `workspace_path_invalid`, `workspace_exists`,
`workspace_too_large`, `workspace_failed`, `binary_file`, `edit_no_match`,
`edit_ambiguous`, `exec_timeout`, `exec_failed`, `budget_exhausted` and
`argument_invalid`.

### Known limits

- The file tools are host-side: the path guard is the boundary, not the VM. A
  guard bug would be a host filesystem bug, so the guard carries its own
  negative tests.
- One-shot exec has no persistent state. Environment exports, background jobs
  and a warm toolchain cache do not survive between calls.
- Provider keys remain readable inside the VM, exactly as ADR-0017 accepted for
  CodeGG; a model-driven shell widens that exposure. The network mode is the
  egress control, not a credential boundary.
- A busy workspace is refused, not queued: a second call during a CodeGG turn
  gets `workspace_busy` with retry guidance.
- The owner UI is unchanged: there is still no file browser, editor or terminal
  in the app.
