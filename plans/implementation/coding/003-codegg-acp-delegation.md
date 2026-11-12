# Coding M003 — CodeGG ACP delegation

Status: **conditionally closed** — implemented and verified against the real coding image and ACP adapter; a full model-driven turn is blocked by the configured provider gateway. See [closure](../../closure/coding/003-status.md).

Repository baseline: planning at `ed12785` (schema 22). Implementation starts at the Coding M002 closure commit, which owns schema 23 and the workspace supervisor. Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [coding-roadmap](../../subsystems/coding-roadmap.md). Long-term requirements: [specification](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md), [roadmap](../../002-long-term-roadmap.md), [planning process](../../003-planning-process.md). Applicable ADRs: [ADR-0001](../../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0015](../../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md), [ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md), [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md).

Primary class: capability.

## 1. Objective

Let the general chat agent delegate real software work to CodeGG inside a Coding M002 workspace. In an ordinary chat, “build a web browser based pizza flappy bird game” should cause one `build_software` tool call; CodeGG writes and runs code inside its VM; the chat streams bounded progress; and the tool returns a compact result with the files it changed and a short summary. The same tool is available to scheduled tasks.

This milestone proves the execution loop. It does not add the in-chat artifact card, Library capture or preview; those are M004. It does require CodeGG to write the `.eggui/artifacts.json` manifest so M004 can capture deliverables without changing the agent contract again.

## 2. Readiness and dependencies

HARD: Coding M002 closed and its closure record recommends `closed`; [Coding 005](005-runtime-guest-environment.md) closed, providing `RunSpec.env` and the helper's `--env` flag; [Coding 006](006-coding-image.md) closed, providing the pinned coding image reference and digest. Those three are the contract.

The guest environment and the coding image were originally assumed to exist. Neither does: the helper cannot set any guest environment variable, and there is no build path for the image. Both are separate plans with their own acceptance because each is independently verifiable and each can fail on its own.

INTERFACE: `execute_tool_calls` and `ToolAvailability` (`crates/eggui-server/src/main.rs:7607`, `:4374`); `ToolRunState` (`:158`); `append_activity` (`:5271`); `ProviderManager` and `providers.toml` connection records (`crates/eggui-integrations/src/catalog.rs:54-160`); `app_settings`; the scheduled-task run lifecycle and watchdog (`crates/eggui-server/src/scheduled_tasks.rs:283`, `crates/eggui-store/src/lib.rs:331-338`); M001's `RuntimeManager::run`; M002's `WorkspaceSupervisor`; `SCHEMA_VERSION = 23`.

OPERATIONAL: the pinned coding image from [Coding 006](006-coding-image.md), built from CodeGG commit `1d2d9dce2` (or a later pinned commit). M003 pulls or loads that image through M001's runtime and never builds one. A real CodeGG turn is required for acceptance; a fake ACP fixture covers CI. Because the image build is the expensive, uncertain part, 006 carries its own stop condition: if the final crate cannot be built in a bounded time, coding stops there rather than here.

SOFT: CodeGG improvements (permission round-trip, tool-call diffs, structured results) are not dependencies.

## 3. Inspected current-state evidence

- CodeGG's ACP v1 adapter is `src/acp.rs` (1,695 lines). `initialize` advertises `loadSession: true` and `promptCapabilities {text: true, image: false, audio: false, embeddedContext: false}`; any protocol version other than 1 is rejected (`:147-162`).
- `session/new` requires `cwd` to be an absolute, existing directory (`absolute_cwd`, `:667-683`), registers a workspace and project in CodeGG's daemon, and returns `sessionId` plus one `default` mode (`:164-235`). It reads only `cwd` and `title`; it ignores `mcpServers`, `systemPrompt` and additional roots.
- `session/prompt` accepts `model` and `codeggAgent`. When policy flags were supplied on the command line, both are mandatory (`:264-271`). Only one active prompt is supported per connection (`:260`). A permission request cancels the turn and returns `-32011` (`:420-436`), so the embedded invocation must not reach one.
- Streaming is limited to `agent_message_chunk`, `tool_call` (title, status and a SHA-256 of arguments) and `tool_call_update` (status and a debug-formatted `rawOutput`) (`:871-873`). There are no thoughts, plans or diffs.
- `session/cancel`, `session/close` and `session/load`/`session/resume` exist; `session/load` replays a projection snapshot (`:237-255`, `:336-360`).
- Approval and sandbox are independent. `interactive` prompts the user, `automatic` routes to a reviewer model but defers to the user when none is configured, and `yolo` skips prompts while explicit denies and the sandbox still apply (`docs/tui.md:1276-1288`). Policy flags require an explicit `CODEGG_DAEMON_HOME` (`docs/cli.md:306-323`). Inside the M001 VM, `yolo` plus `full-host` is contained by the VM and avoids `-32011`; if the daemon refuses `full-host`, `workspace-write` with `HOME=/home/agent` is the recorded fallback.
- CodeGG providers are configured under `provider.<id>` with `auth` and an endpoint; built-in providers cover the common vendors, and custom OpenAI-compatible connections exist (`docs/providers.md`, `src/core/provider_connections.rs`). `codegg models -p <provider>` lists reachable models non-interactively; there is no non-interactive agent-list command, and `build` is the documented default agent (`README.md`, `docs/cli.md:39`).
- EggUI connections store a base URL, an optional API key or environment-variable reference, an optional model-discovery URL and an OpenCode session flag; the server never returns key material (`crates/eggui-integrations/src/catalog.rs:54-160`, `architecture/providers-and-events.md:3-7`).
- The scheduled watchdog is ten minutes (`SCHEDULED_TASK_RUN_WATCHDOG_MS`, `crates/eggui-store/src/lib.rs:336`) and finalizes a run with `error_code = "watchdog"` (`crates/eggui-server/src/scheduled_tasks.rs:283-315`). A coding build can exceed that.
- M001's helper starts the command after `--` as the VM process with piped stdio. M003 passes `codegg acp --approval-mode yolo --sandbox full-host`; there is no `container exec`, XPC hop, launchd service or `pkill`. M002's supervisor owns helper start/stop and the workspace mutex.
- ACP's security model states that the agent is not sandboxed by the protocol, permission requests are advisory, and clients should treat agent-authored text as untrusted (`https://agentclientprotocol.com/protocol/v1/security`). The M001 VM is therefore the containment boundary, and the chat still treats CodeGG output as untrusted data.
- **Correction (research, 2026-11-12): the helper cannot set guest environment variables.** No assignment to `environmentVariables` exists in `runtime/eggui-vm/Sources/EgguiVMRuntime/Runtime/`, and `RunSpec` has no environment field. With no `HOME`, CodeGG would resolve the root account's home from `/etc/passwd` and put its daemon state in the writable layer instead of the persistent home image. [Coding 005](005-runtime-guest-environment.md) adds the channel.
- **Correction (research, 2026-11-12): the CodeGG sandbox value is `full-host`, hyphenated.** The accepted values are `read-only`, `workspace-write` and `full-host`, and flags follow the subcommand: `codegg acp --approval-mode yolo --sandbox full-host`. `--yolo` is an exact alias for `--approval-mode yolo`.
- **Correction (research, 2026-11-12): `codegg acp` starts a daemon.** `session/new` calls `ensure_client`, which calls `connect_or_start_daemon(for_default_paths())`. Under policy flags the daemon also takes a lease file and refuses to start without an explicit `CODEGG_DAEMON_HOME`. The daemon is therefore a guest child of the ACP process, contained by the VM; EggUI never manages it and never talks to it directly.
- **Correction (research, 2026-11-12): the coding image does not exist and has no build path.** CodeGG publishes no Linux release assets, cross-compilation needs `cross` plus Docker (absent), and CodeGG's release profile (`lto = "thin"`, `codegen-units = 1`) makes the final crate very expensive to build in a small VM. [Coding 006](006-coding-image.md) owns the build, the single-layer OCI import, and its `diffIDs` caveat.
- **Correction (research, 2026-11-12): two binaries are needed.** `codegg` and `codegg-sandbox-helper` are a set; `codegg-eggsearch` is not needed for ACP.
- The pinned initfs is pulled by the helper on the first `run`; `probe` only reports presence. A workspace that has never run therefore does not have the initfs in its store, which matters when ordering the first coding call against setup.

## 4. Invariants and non-goals

Invariants:

- CodeGG always runs inside the M001 workspace VM, started by M002's supervisor through `RuntimeManager::run`. No host CodeGG process, no Apple `container` process, no `container exec`, no XPC.
- One ACP process per workspace; the workspace mutex serializes the prompt. A second concurrent call returns `coding_busy`.
- ACP frames are newline-delimited JSON, bounded at 1 MiB. Unknown fields and unknown `sessionUpdate` kinds are ignored; a non-JSON line is logged and skipped, never parsed as a result.
- `initialize` must return protocol version 1 and `agentInfo.name == "codegg"`. A mismatch disables coding with `coding_protocol_mismatch`.
- `session/prompt` always sends an explicit `model` and `codeggAgent`. There is no implicit CodeGG default that could diverge from the owner's setting.
- Provider credentials exist only in the workspace's private seed directory (mounted read-only at `/run/eggui-seed`) and, where CodeGG copies them, its home image at `/home/agent/.codegg/`. They are mode `0600`, never in `/workspace`, chat content, activity labels, tool results, logs, traces, screenshots or exports. The seed and home are removed when the workspace is deleted.
- The tool is advertised only when coding is enabled, M001's runtime is `ready`, the coding image is present with the pinned digest, and the run is an ordinary or scheduled chat run. It is never advertised in deep research.
- The model sees a compact result: a bounded summary, a bounded changed-file list, artifact manifest entries and error codes. Raw ACP logs and full command output stay server-side.
- Per-run limits: at most three coding calls, at most 45 minutes of coding wall time, at most 1,800 seconds per call. Cancellation is honored at every await point.
- Network mode is explicit: `allow` (default), `proxy` (with a validated proxy URL) or `offline`. M001's helper applies it at VM start; changing it stops and restarts the workspace VM, never mutates a running one.
- A coding call never deletes a workspace. Workspace lifecycle stays owner-controlled (M002).
- The agent is instructed to write `.eggui/artifacts.json`; EggUI treats the file as untrusted input and validates it in M004.

Non-goals:

- In-chat artifact cards, Library capture, previews, downloads and “continue editing” UI. Those are M004.
- Multi-file directory artifacts, dev-server previews or port publishing.
- Granular file, patch or shell tools in the general harness.
- ACP permission UI, MCP server injection, image prompts or embedded context.
- Running CodeGG outside the VM or falling back to a host process.
- A host-side provider proxy. Credentials live in the VM home in this milestone; the residual risk is recorded.
- Changing the scheduled-task minimum interval, concurrency, retention or notification schema.

## 5. Expected changes

### Storage (schema 24)

`crates/eggui-store/migrations/0024_coding_codegg.sql`:

```sql
ALTER TABLE coding_workspaces ADD COLUMN codegg_session_id TEXT;
ALTER TABLE coding_workspaces ADD COLUMN codegg_model TEXT;
ALTER TABLE coding_workspaces ADD COLUMN codegg_agent TEXT;
ALTER TABLE coding_workspaces ADD COLUMN network_mode TEXT;

ALTER TABLE scheduled_task_runs ADD COLUMN coding_deadline_ms INTEGER;
ALTER TABLE scheduled_task_runs ADD COLUMN coding_workspace_id TEXT
  REFERENCES coding_workspaces(id) ON DELETE SET NULL;

PRAGMA user_version=24;
```

`SCHEMA_VERSION = 24`. `coding_deadline_ms` is set when the first coding call starts and is cleared when the run finishes. The watchdog uses `max(started_at_ms + SCHEDULED_TASK_RUN_WATCHDOG_MS, coding_deadline_ms)` when present. A restart preserves the extension.

Store: `set_coding_session`, `set_coding_network_mode`, `set_run_coding_deadline`, `clear_run_coding_deadline`.

### Coding image

The image is produced by [Coding 006](006-coding-image.md), which owns the build, the OCI import and the verification transcript. M003 consumes it:

- a pinned reference and digest as constants in `crates/eggui-server/src/coding/mod.rs`, reported in runtime status;
- the helper verifies the digest before start;
- M003 never builds an image at runtime and never seeds one from a network path the owner did not configure.

The image contains `codegg` and `codegg-sandbox-helper` at `/usr/local/bin`, Node 22, Python 3, Git, curl, ca-certificates, `build-essential`, ripgrep, zip/unzip, a non-root `agent` user at UID 1000 with `/home/agent`, an empty `/workspace`, and no credential, SSH key or EggUI data.

### ACP client

New `crates/eggui-server/src/coding/acp.rs`:

- `AcpClient::spawn(workspace)` calls M002's supervisor to start `eggui-vm run` with the pinned coding image and `-- codegg acp --approval-mode yolo --sandbox full-host`, and with the guest environment carried on `RunSpec.env` (Coding 005): `CODEGG_TUI_CONFIG=/run/eggui-seed/config.json`, `CODEGG_DAEMON_HOME=/home/agent/.codegg/daemon`, `HOME=/home/agent`, plus the proxy variables when the network mode is `proxy`. Only non-secret values travel this way, because the helper's argv is visible to `ps`; a proxy URL that embeds credentials is refused and the owner is told to use a credential-free proxy.
- A reader task splits stdout on `\n`, enforces 1 MiB, parses JSON-RPC, resolves pending request IDs, and forwards notifications on an `mpsc` channel.
- A stderr task keeps a 64 KiB ring buffer and emits a redacted `tracing::debug!` line; it never enters the tool result.
- Requests: `initialize` (30 s), `session/new` (30 s), `session/prompt` (per-call timeout, default 1,800 s), `session/cancel` (notification), `session/close` (10 s), `session/load` (30 s).
- On prompt completion, collect the final agent text, `stopReason`, `codeggUsage` and `codeggEventGap` if present. A gap marks the result incomplete; it is reported to the model as a warning, not silently ignored.
- Cancellation sends `session/cancel`, waits up to 10 s for the prompt response, then asks the supervisor to stop the helper. The helper closes the VM; the workspace remains; the turn is `cancelled`. There is no `pkill` inside a container.
- A helper or CodeGG crash ends the VM. The supervisor marks the workspace `stopped`/`error`; the ACP client fails the tool with `coding_runtime_crashed`, keeps the workspace, and does not replay side effects. A later call starts a new helper and attempts `session/load`, then a new session.

### CodeGG configuration

At workspace start, generate `<data_dir>/coding/workspaces/<id>/seed/config.json` with mode `0600`, pass `--seed-dir <seed>` to the helper, and set `CODEGG_TUI_CONFIG=/run/eggui-seed/config.json`. The seed directory is mounted read-only in the VM and is not part of `/workspace`; it is removed when the VM stops.

```json
{
  "model": "<builtin provider>/<model>",
  "provider": {
    "<builtin provider>": {
      "base_url": "<connection base URL>",
      "auth": { "type": "api_key", "value": "<resolved key>" }
    }
  }
}
```

The shape above is the one CodeGG actually accepts, verified against its documentation and example configuration during research:

- the endpoint field is `base_url`, snake_case, at the top level of the provider block — not `options.baseURL`;
- the inline credential is `auth.value`; the documented resolution order is an explicit `env` name, then the conventional `{PROVIDER}_API_KEY`, then the inline `value`, then an encrypted value. The legacy `api_key` field also works and supports `${VAR}` substitution;
- `models` is an **additive** catalog block with `context_window`, `max_output_tokens` and `supports_tools`. It augments discovery and never replaces it, and it is not a `{name: …}` map. Omit it unless the endpoint serves no catalog.

Configuration discovery is `CODEGG_TUI_CONFIG`, then system, then global, then project. The seed file is therefore addressed by that variable and nothing else. The file is written with mode `0600`, is not in the workspace mount, and is never logged; the seed directory is removed when the VM stops, and the supervisor deletes it after the helper exits.

`codegg validate --config /run/eggui-seed/config.json` and `codegg models -p <builtin provider>` run once per config hash before the first prompt. A rejected shape fails with `coding_provider_unsupported` and a Settings link; there is no silent fallback to a different provider.

**Correction (implementation, 2026-11-12): the provider block must name a CodeGG built-in.** CodeGG resolves the model's provider segment against a fixed built-in registry and rejects any other id at prompt time with `provider_not_found`; a custom `eggui_<connection>` id is never registered. Each EggUI connection is therefore mapped to a built-in id and carries its own `base_url`: an `opencode.ai` gateway maps to `opencode_go`, an `openrouter.ai` endpoint to `openrouter`, and everything else to `openai`, the generic OpenAI-compatible built-in that applies the connection's `base_url` override. The model string is `<builtin>/<model>`, never the connection id. Verified in the built image: `codegg validate` accepts the generated file, `initialize` returns protocol 1, `session/new` returns a session with `codeggPolicy.effective = {approvalMode: yolo, sandbox: full_host}`, and a prompt with a custom id fails with `provider_not_found` while a built-in id starts a turn.

**Correction (implementation, 2026-11-12): a connection whose gateway needs a header CodeGG cannot send is routed through an in-VM relay.** The OpenCode gateway requires `x-opencode-session`; EggUI already sends it, CodeGG's generic provider cannot set a header, and its `opencode_go` provider uses a fixed endpoint and rejects models outside a reviewed list. The delegate therefore writes `gateway.json` (`{"upstream": …, "headers": {…}}`) into the seed, starts `/usr/local/bin/eggui-gateway-shim` before `exec`-ing CodeGG, and points CodeGG at `http://127.0.0.1:8787/v1` with the generic `openai` provider. The relay listens on loopback inside the guest only, adds the connection's headers and a fixed `User-Agent: eggui-coding/1.0`, streams the response unchanged, and never holds the key. The model id stays exactly the chat's. A real turn through the baked image and relay completed with `write`/`read`/`bash` tools, `stopReason: "end_turn"` and a written file; model compatibility is a property of the model (`claude-haiku-5-5` rejects CodeGG's assistant-prefill shape, `deepseek-v4.1-flash` completes).

Model selection: the conversation's model by default; `coding_model` overrides with `<connection_id>::<model_id>` (a double-colon separator, so model IDs containing `/` remain unambiguous). The tool result records the resolved CodeGG model and agent for audit.

### Tool

`ToolDefinition`:

```json
{
  "name": "build_software",
  "description": "Build or modify software in a local isolated Linux workspace. Writes code, runs commands, and returns the files it changed plus a short summary. Use for a concrete build, run, test or fix request. Do not use for explanation-only questions.",
  "parameters": {
    "type": "object",
    "properties": {
      "request": { "type": "string", "minLength": 1, "maxLength": 8000 },
      "constraints": { "type": "string", "maxLength": 2000 },
      "attachments": {
        "type": "array",
        "items": { "type": "string" },
        "maxItems": 8
      }
    },
    "required": ["request"],
    "additionalProperties": false
  }
}
```

Dispatch:

1. Reject if coding is unavailable, the workspace is busy, or the per-run budget is exhausted; return a tool message with a stable code.
2. Resolve or create the conversation workspace through M002 and ensure its helper/VM is running the coding command. If the workspace is running M002's probe/sleep command, stop it and start the coding image with `codegg acp`. A new workspace is titled from the request's first 80 characters.
3. Copy up to eight referenced attachments into `/workspace/inputs/` with sanitized names; reject attachments that are not owned by the conversation/run.
4. Build a brief (≤ 8 KiB): the request, constraints, the last relevant conversation instruction, attachment paths, environment facts (Linux arm64, Node/Python versions), and the artifact-manifest instruction. It does not include memory or secrets unless the request explicitly quotes them.
5. Start or reuse the ACP session. Send `session/prompt` with `model` and `codeggAgent`.
6. Stream activity: at most one row per second and 120 rows per call; labels are trimmed to 240 characters and contain no tool arguments, secrets or raw output.
7. On completion, read `git status --porcelain` through the workspace mount (or a helper command), cap at 50 paths, read `.eggui/artifacts.json` if present (validation is M004), and return a bounded result:

```text
Built in workspace "<title>".
Summary: <final agent text, 4,000 chars max>
Changed files: <up to 50 paths>
Artifacts: <manifest entries, names only>
Elapsed: <seconds>s
Warnings: <event gap, missing manifest, truncated output>
```

The full activity and server logs remain available for diagnostics; the model receives only this result.

### Scheduled tasks

`ToolAvailability` gains `coding_allowed`, true for ordinary chat and scheduled runs when the runtime is ready, false for deep research. `scheduled_tasks::spawn` and the run context pass the same settings. On the first coding call, the run sets `coding_deadline_ms = now + 30 minutes`; the watchdog uses it. A run that never calls coding keeps the ten-minute watchdog. A coding call that would exceed the deadline returns `coding_deadline_reached` rather than being killed mid-write; the run then finalizes normally with the partial result.

The scheduled notification body gains one line when a coding call completed: the workspace title and the summary's first 200 characters. It does not add a new notification schema; the conversation link is already the durable pointer, and M004 adds artifact links.

### Settings and UI

New settings: `coding_model` (empty = conversation model), `coding_agent` (default `build`), `coding_network_mode` (`allow`/`proxy`/`offline`, default `allow`), `coding_proxy_url` (empty; http only for loopback, https otherwise), `coding_turn_timeout_seconds` (60–3600, default 1800), `coding_max_calls_per_run` (1–5, default 3).

Settings → Coding gains a model picker (“Same as chat” or a connection-scoped model), an agent field under an advanced disclosure, a network mode segmented control with proxy input, a timeout field and a per-run call limit. The runtime card shows the M001 helper/kernel versions; the coding image digest is shown in an advanced row. A short disclosure explains that provider keys are available inside the VM and that network is allowed by default.

Chat activity rows use the existing activity surface with phase `coding`. The M003 result is a compact markdown card with the summary and changed-file list plus an “Open workspace” action. M004 replaces the plain result with the artifact card.

## 6. Ordered work packages

### A — Consume the prerequisites

Delivered by [Coding 005](005-runtime-guest-environment.md) and [Coding 006](006-coding-image.md), not by this plan. On entry, confirm three things in one transcript: `RunSpec.env` reaches the guest (`CODEGG_TUI_CONFIG`, `CODEGG_DAEMON_HOME`, `HOME` all visible to the guest process), the pinned image is present with its recorded digest, and a hand-driven `initialize` plus `session/new` with `cwd=/workspace` succeeds over the helper's piped stdio with no PTY.

Acceptance: a transcript naming the image digest, the environment seen by the guest, and the three ACP frames; no host CodeGG process and no `container` process.

If either prerequisite is missing or has drifted from its closure record, stop rather than re-implementing it here.

### B — Schema 24 and session persistence

Add the migration, `SCHEMA_VERSION = 24`, store methods and the watchdog column. Test on a schema-23 replica: `ALTER` applies, FK `SET NULL` works, a tombstoned workspace does not break a run row, and the watchdog query uses the extended deadline.

Acceptance: migration/store tests; restart preserves a deadline.

### C — ACP client

Implement framing, request routing, notifications, timeouts, cancellation, helper restart and session load. Use a fake ACP process for tests and the real binary for the gated integration.

Acceptance: tests for fragmented frames, multiple frames per read, oversized frame, unknown notification, duplicate ID, prompt error, gap reporting, cancel and helper kill, crash and load.

### D — Provider config and model mapping

Generate the CodeGG config from the selected EggUI connection, validate it, map the model and agent, and surface actionable errors. Assert that no config or key appears in `/workspace`, activity labels, tool results or logs.

Acceptance: unit tests for mapping and redaction; a real `codegg models` call; a missing-key and unsupported-provider case.

### E — Tool and prompt

Add `build_software` to the definitions and dispatch, the brief builder, attachment copying, workspace resolution, activity throttling, the result formatter and the per-run budget.

Acceptance: fixture ACP turn creates files, returns a summary and changed files; the tool is absent in deep research; limits and busy states return stable codes.

### F — Streaming, cancellation and budgets

Wire progress into the run, honor Stop, enforce per-call and per-run deadlines, and make a cancel leave a usable workspace. A cancelled turn must not produce a partial artifact event.

Acceptance: cancel while streaming; cancel during a long command; server shutdown mid-turn; restart recovery.

### G — Scheduled tasks and watchdog

Advertise the tool in scheduled runs, set and clear the coding deadline, extend the watchdog, and include the coding summary in notifications. Test a fake 12-minute coding call and a >30-minute one.

Acceptance: a scheduled run completes a 12-minute coding call; the watchdog kills a 31-minute call; a run without coding still dies at 10 minutes; restart preserves the deadline.

### H — Settings and UI

Add the model, agent, network, timeout and call-limit settings; the coding image status; the activity rows and the M003 result card; and the “Open workspace” action.

Acceptance: settings validation; model picker shows connection-scoped IDs; network mode change stops/restarts the VM; browser tests for the build flow with a fake runtime.

### I — Real CodeGG qualification

In a fresh conversation, ask for a small single-page game. Confirm: one `build_software` call; CodeGG runs inside the VM as the helper's child; files appear in the workspace; activity streams; the result is compact; Stop cancels and the helper stops; a second request reuses the workspace and session; a scheduled task can run a coding call; no secret is present in the workspace or logs.

Acceptance: transcript, screenshots, workspace file list and `ps` proof that CodeGG is inside the helper's VM and no `container` process exists.

## 7. Crash, cancel, error and concurrency semantics

- A workspace holds one ACP client and one active prompt. A second call returns `coding_busy`; it does not queue indefinitely.
- A prompt timeout sends `session/cancel`, waits 10 seconds, asks the supervisor to stop the helper, and returns `coding_timeout`. The workspace remains usable; the next call starts a new helper and starts or loads a session.
- A CodeGG or helper crash ends the VM. The supervisor records `error`; the tool returns `coding_runtime_crashed`; no automatic replay of a partially executed prompt.
- Server shutdown sends `session/close` where possible and stops every helper. The next start reconciles; a workspace can be started again and `session/load` attempted.
- A cancelled scheduled run clears `coding_deadline_ms` and finalizes as `cancelled`; it does not leave a deadline that extends a later run.
- An attachment copy failure aborts before the prompt and reports the attachment; it does not start a turn with a partial input set.
- A model/agent validation failure aborts before the prompt with `coding_model_unavailable` or `coding_agent_unavailable`; it does not fall back to a different model silently.
- Config generation failure leaves the workspace `stopped` but the tool unavailable with `coding_provider_unconfigured`; the manager offers “Reconfigure coding”.
- ACP event gaps are reported as warnings. A gap never turns a failed tool into a success.
- Activity writes are best-effort; a failed activity insert does not fail the coding turn.

## 8. Migration and compatibility

Schema 24 is additive. Existing workspaces from M002 gain nullable CodeGG fields and remain usable for files but not coding until configured. Existing scheduled runs have `coding_deadline_ms = NULL` and keep the ten-minute watchdog. `SCHEMA_VERSION` advances; older binaries refuse the database. The tool is absent when the runtime, image or provider is not ready, so existing chats are unchanged. Export format 7 is unchanged; no CodeGG session, prompt or credential is exported. Local Ops backup excludes CodeGG homes and workspace roots; a restored database keeps workspace rows but no session state, and the next coding call creates a new CodeGG session. The ACP protocol version is pinned at 1; a future CodeGG ACP v2 requires a new decision.

## 9. Tests

Focused:

- Rust unit: JSON-RPC framing, request routing, timeouts, redaction, model/agent mapping, brief size, result bounds, activity throttling.
- Store: schema 24 migration, deadline set/clear, session persistence.
- Server: tool availability matrix (ordinary, scheduled, deep research), budget, busy, missing runtime, provider failure.
- Fake ACP fixture: success, error, gap, cancel, crash, resume.
- Scheduled: 12-minute fake call survives; 31-minute call is killed; no-coding run keeps 10 minutes.

Broad: the standard fmt/clippy/test/web/Playwright gates from M002, plus:

- `EGGUI_CODEGG_IT=1 cargo test -p eggui-server coding_codegg -- --test-threads=1`
- a manual fresh-chat build transcript.

Security assertions: no key substring in any tool result, activity row, `run_events`, server log capture or exported bundle; `config.json` mode 0600; `/workspace` has no `.codegg` or seed file; the seed directory is removed after stop.

## 10. Documentation

- `architecture/coding-workspaces.md`: ACP lifecycle, helper stdio, model/agent mapping, network modes, credential location, cancellation and watchdog extension.
- `architecture/supported-features.md`: the `build_software` capability and its limits.
- `architecture/chat-flow.md`: tool availability and the coding activity/result shape.
- `architecture/scheduled-tasks.md`: coding availability and the extended watchdog.
- `architecture/providers-and-events.md`: CodeGG config generation and the no-secret boundary.
- Settings copy and the M003 result card.

## 11. Acceptance

1. A fresh ordinary chat builds a small single-page game with one `build_software` call, and the files exist under the workspace root.
2. CodeGG runs inside the workspace VM as the helper's child; `ps` shows no host CodeGG, no Apple `container`, and no `container-apiserver`.
3. The result is compact (summary, changed files, artifacts, warnings) and the activity stream is bounded.
4. Stop cancels the turn within 15 seconds, stops the helper/VM, and leaves the workspace usable for a follow-up.
5. A second request reuses the same workspace and CodeGG session; a restart can load or recreate the session.
6. The tool is absent in deep research and present in ordinary and scheduled runs when the runtime is ready.
7. A scheduled coding call completes past ten minutes and before thirty; a 31-minute call is killed.
8. A missing provider, missing model or unsupported custom provider produces an actionable error, not a silent fallback.
9. No provider key appears in the workspace, activity, tool result, logs, events or export.
10. Network mode `offline` prevents package installation; `proxy` routes through the configured proxy; `allow` is the default.

## 12. Stop conditions

Stop and re-scope if:

- The pinned CodeGG build cannot run inside the helper's Linux VM, or the helper cannot carry ACP stdio reliably without a PTY.
- The ACP handshake or prompt requires a permission round-trip that the VM policy cannot avoid.
- Model/provider mapping cannot be made explicit without exposing credentials outside the VM or inventing an unsupported provider API.
- A coding call cannot be cancelled without killing the VM or leaving an unkillable guest process.
- A scheduled coding call cannot be bounded or reconciled after restart.
- Any secret reaches a model-visible surface.
- The tool would need to be advertised in deep research or outside the existing tool loop.

## 13. Closure evidence and handoff

The closure record must include: implementation commit; the prerequisite check from work package A; schema-24 migration transcript; fake-ACP and real-CodeGG test results; a fresh-chat transcript with the call, activity, result and file list; a cancellation transcript; a scheduled 12-minute and 31-minute watchdog transcript; a no-secret scan covering the seed directory, the guest environment, activity rows, tool results, logs and exports; `ps` evidence showing CodeGG inside the helper VM and no `container` process; screenshots of settings, activity and result; and the exact commands. M004 starts only after this record recommends `closed`.
