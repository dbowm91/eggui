# ADR-0017 — Local coding workspaces and CodeGG delegation

Status: accepted, 2026-11-11. **Amended 2026-11-16**: decision 5 is clarified — it
described a milestone's tool surface and a context-economy rationale, not a
durable prohibition on file or shell tools. See the amendment below. The runtime
mechanism (Apple `container`) is superseded by
[ADR-0018](ADR-0018-own-vm-runtime-helper.md); the product scope and ownership
decisions remain in force.

Related: [ADR-0001](ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0014](ADR-0014-local-document-ingestion-and-file-tools.md), [ADR-0015](ADR-0015-owner-scheduled-tasks-and-notifications.md), [ADR-0016](ADR-0016-local-asset-library.md).

## Context

The owner wants ChatGPT-like coding inside ordinary chat: a request such as “build a web browser based pizza flappy bird game” should give the chat agent real tools to write and run code, without the owner choosing a directory or leaving the app. The intended product is a general chat harness with a bounded coding capability, not a second coding IDE. The owner's CodeGG agent harness is the preferred executor, controlled through ACP or an equivalent local mechanism.

The owner has fixed the following direction:

- Fully local first. A remote runner is not an end goal for this line.
- A per-workspace Linux VM is the immediate isolation goal. Hardened path-deny rules on a host process are expected to be so restrictive that normal builds fail, so they are not the primary design.
- Network access is allowed by default because coding agents need it. Settings may disable it or route it through a proxy.
- The chat model is reused for CodeGG by default; a separate CodeGG model may be selected in Settings.
- The capability is delegation: the general chat harness calls CodeGG. It does not become a coding harness.
- Workspaces persist until deleted. A workspace manager reachable from the “You” menu shows size and activity, supports manual deletion and artifact removal, and offers an optional TTL auto-prune.
- Scheduled tasks may invoke coding. Completed deliverables are captured to the Library and rendered in chat for the owner to preview, download, reuse and continue editing.

EggUI today has no filesystem or shell execution. Its tool loop is hand-rolled in `crates/eggui-server/src/main.rs` around `execute_tool_calls` (`:7607`), with an explicit `ToolAvailability` matrix (`:4340`). It already has an isolated second listener for MCP Apps (`crates/eggui-server/src/sandbox.rs`) and a local Library whose generated assets reuse the attachment store ([ADR-0016](ADR-0016-local-asset-library.md)). There is no host-process supervisor, workspace store, VM backend or coding tool.

CodeGG is a Rust coding agent with a daemon, sandbox backends, an ACP v1 stdio adapter (`src/acp.rs`), an `exec` JSON mode, and a feature-gated HTTP/WebSocket server. Its ACP adapter supports `initialize`, `session/new`, `session/prompt`, `session/cancel`, `session/close` and `session/load`; it streams `agent_message_chunk`, `tool_call` and `tool_call_update`. It requires an absolute existing `cwd`, accepts `model` and `codeggAgent` on `session/prompt`, and rejects a turn that reaches an unanswered permission request (`-32011`). It has no general MCP server surface, and neither the ACP adapter nor the documented CLI exposes a general remote tool-execution backend.

Apple's `container` tool runs each OCI container as a lightweight Linux VM on Apple silicon, requires macOS 26, and exposes `run`, `exec -i`, bind mounts, resource limits, JSON listings, stats and disk usage. It is Apache-2.0. At the time of this decision, the verification host is macOS 26.6.2 on arm64 with virtualization support; `container` is not installed yet. Lima is a viable future fallback for older macOS releases but is not required by this line.

## Decision

1. **Local-only execution.** Coding runs on the owner's machine. This ADR does not authorize a remote runner, a cloud sandbox, or a hosted coding service. Remote execution would need a new ADR.

2. **One Linux VM per coding workspace, through Apple `container`.** A workspace is a VM-backed container with a bind mount of exactly one workspace root and one private CodeGG home. Containers are labeled `eggui.managed=1` and `eggui.workspace=<id>`; there is no shared long-lived VM across workspaces. The backend is selected by a trait so a Lima adapter can be added later without changing the workspace contract.

3. **No silent host fallback.** If the host is not macOS 26+ on Apple silicon, if `container` is not installed, or if the service or image is unavailable, the feature is unavailable with actionable setup guidance. EggUI never falls back to running generated code as a host process. This is deliberate: a host fallback would be a weaker security boundary presented as the same product.

4. **CodeGG runs inside the VM, controlled over ACP v1 stdio.** EggUI spawns `container exec -i <name> codegg acp` and speaks newline-delimited JSON-RPC. The VM is the containment boundary, so CodeGG runs with `--approval-mode yolo --sandbox full-host` inside it and never produces an unanswered permission request. If the pinned daemon refuses `full_host`, the fallback is `workspace-write` with `HOME=/workspace/.home` and package caches inside the workspace, recorded as the effective policy. ACP permission round-trips are a CodeGG improvement, not a prerequisite for this line. CodeGG uses a private `CODEGG_DAEMON_HOME` inside the workspace home mount.

5. **One coarse delegation tool for coding turns.** The general harness exposes `build_software`, not CodeGG's coding-specific toolset (patch, LSP, repository operations, package managers). The chat model decides when to delegate; EggUI remains responsible for research, memory, scheduling, attachments and the final answer. CodeGG's internal tools are not mirrored into EggUI. *(Clarified 2026-11-16: this clause is about context economy and about not mirroring the coding toolset. It does not deny general file, shell or document tools; see the amendment below and [ADR-0021](ADR-0021-granular-workspace-tools.md).)*

6. **The server procures workspaces; the owner never supplies a path.** A workspace is an opaque `workspace_id` with a title, a conversation link, a size, a state and a last-used time. Paths are internal. The workspace root lives under the EggUI data directory at `coding/workspaces/<id>/root`; the CodeGG home lives beside it at `coding/workspaces/<id>/home`. The API never returns either path.

7. **Network is allowed by default.** The default container network is unrestricted so package installs and model calls work. Settings offer an explicit proxy and an offline mode; offline mode attaches an internal container network. The active mode is visible in the workspace manager and in the coding settings.

8. **Reuse the chat model by default.** The conversation's selected model is mapped to a CodeGG `provider/model` identity. A separate CodeGG model can be selected in Settings. Provider credentials are written only into the workspace's private CodeGG home, never into `/workspace`, chat messages, activity rows, logs, screenshots, exports or plans. Generated code runs as the same VM user and can read that home; this is a recorded residual risk. A host-side provider proxy that keeps keys outside the VM is future work, not part of this line.

9. **Workspaces persist until deleted.** Manual deletion is a soft tombstone followed by container and directory removal. Containers stop when idle to release CPU and memory; the workspace, files and CodeGG home persist, and a later start resumes them. At most two containers run by default. An optional `workspace TTL` (default: never) prunes workspaces whose `last_used_at_ms` is older than the TTL and that are not active. Pruning is a maintenance task, never an implicit side effect of chat deletion.

10. **Deliverables are Library assets and chat parts.** A coding run may declare single-file deliverables in a workspace manifest. EggUI validates every path, copies the bytes into the existing attachment store, registers a `generated` Library asset, and emits a versioned `coding_artifact` event. Chat renders a card with a sandboxed preview for HTML, download, Library link and “continue editing”. Deleting a workspace never deletes a Library asset.

11. **Scheduled tasks may delegate.** When coding is enabled and the runtime is ready, scheduled runs advertise `build_software`. A run that starts a coding call extends its watchdog deadline to a bounded coding deadline (30 minutes) instead of the ten-minute scheduled watchdog. The extension is recorded on the run and survives restart.

12. **CodeGG and the image are pinned.** EggUI pins a CodeGG commit or release artifact and an image digest. A mismatch between the running image's CodeGG version and the pinned version disables the tool with an actionable error; it does not silently run an unknown agent.

## Amendment — 2026-11-16: decision 5 clarified

Decision 5 was recorded as "the general harness exposes `build_software`, not
file, patch or shell tools". Read as a durable prohibition, that sentence was
wrong, and the owner has corrected the intent.

**What the clause was for.** CodeGG carries a wide, coding-specific surface:
patch editing, LSP operations, repository management, package managers, test
runners. Loading that breadth into every chat turn costs schema and tokens for
capability the turn does not need. Decision 5 kept the general harness small so
ordinary chat stayed cheap, and kept the coding loop in the tool that is good at
it.

**What it was not for.** It was never the intent to deny the agent general file,
shell or document work. A harness that cannot read a file it just produced, write
a note, search a directory or run a command inside its own sandbox cannot do
ordinary work for the owner. Withholding those tools does not preserve context;
it removes capability.

**Corrected direction.**

1. **General work tools are authorized.** File, shell and document tools are a
   first-class part of the harness; the workspace boundary and the tool budgets
   are [ADR-0021](ADR-0021-granular-workspace-tools.md)'s. A browser is a
   separate, larger boundary and remains subject to
   [ADR-0022](ADR-0022-browser-automation-boundary.md).
2. **CodeGG's coding toolset is still not mirrored.** `build_software` remains
   the delegation path for coding turns. The general tools do not become an IDE
   surface.
3. **Context economy moves to the tool catalog.** The owner controls each tool
   individually in Settings, and a tool that is off is neither advertised nor
   callable ([ADR-0024](ADR-0024-owner-tool-catalog.md)). That is a better
   mechanism than withholding capability: the schema stays small by default and
   the owner can widen it.
4. **The "granular MCP surface is future work" sentence is superseded.** A
   general MCP client is authorized by
   [ADR-0023](ADR-0023-general-mcp-client.md).

The coding roadmap's "no granular file/shell tools in the general harness" known
limit is withdrawn and replaced by [Coding M009](../implementation/coding/009-workspace-file-and-shell-tools.md).

## Consequences

- A new Coding subsystem owns the VM runtime, workspace store, ACP client, artifact capture and settings. It is the first EggUI capability that executes generated code.
- Schema additions: 23 `coding_workspaces`, 24 CodeGG session/watchdog fields, 25 `coding_artifacts`. All are additive.
- A new build artifact is required: a Linux arm64 CodeGG binary and an OCI image containing it plus common toolchains (Node, Python, Git, build tools). The image is built locally on setup; it is not downloaded from a registry in M001–M003.
- Local Ops backups continue to carry the database and referenced attachment bytes only. Workspace roots and images are not backed up. After a restore, workspace rows reconcile to `error` until the owner recreates or deletes them. M003 extends the backup reference sweep to include Library assets and coding artifacts, closing an existing gap for standalone generated assets.
- Portable export format 7 is unchanged. Workspace metadata and artifact metadata are not exported by this line; Library bytes already follow the existing attachment rules.
- Security posture improves over a host process: generated code cannot read the host data directory, provider configuration, SSH keys or the EggUI database. Residual risks remain: network egress is allowed by default, the VM shares the host kernel's attack surface through Virtualization.framework, provider keys are readable inside the VM, and prompt injection through workspace files can steer the coding agent within its VM.
- The feature is unavailable on macOS releases before 26 and on Intel Macs. This is a product limitation, not a silent degradation.
- ACP limitations are accepted for this line: text-only prompts, no diff content in tool calls, one active prompt per connection, and no permission round-trip. Plans work around them; CodeGG improvements are tracked separately.
- The first coding turn is slow because the VM boots and the image may need to be built. Warm containers are reused per workspace; the image build is a one-time setup cost.

## Affected subsystems

Coding (new), Chat UX (tool activity and artifact cards), Library (generated assets and backup references), Scheduled Tasks (tool availability and watchdog), Persistence (schemas 23–25), Local Operations (runtime setup, disk accounting, backup and restore reconciliation), Settings (runtime, model, network, retention).

## Alternatives considered

- **Host process with CodeGG's Seatbelt/Landlock sandbox.** Rejected as the primary design: on macOS the profile is write-confined but reads are broad, so generated code can read the EggUI data directory and provider configuration. Hardening reads enough to protect those paths is expected to break normal builds, which is the owner's stated concern.
- **A single shared Linux VM for all workspaces.** Rejected: workspaces could read each other, and one runaway build could exhaust the shared VM. Per-workspace VMs cost more boot time but give a real boundary.
- **Lima or Tart as the first backend.** Deferred. Apple `container` is the native, per-container-VM option on macOS 26; Lima remains a fallback for older hosts or if Apple's tool proves unsuitable.
- **Embed CodeGG as a Rust library.** Rejected: daemon and workspace architecture coupling, a large dependency graph, release lockstep and no clear embedding API.
- **CodeGG as an MCP server exposing coding tools.** Rejected for this line: CodeGG is an MCP client with only a small IDE server, MCP has no prompt-turn streaming or session lifecycle, and a tool-per-file surface would make EggUI a coding harness. Revisit only for an optional granular mode.
- **Build file and shell tools directly in EggUI.** Rejected: duplicates sandboxing, approvals, tool quality and provider context that CodeGG already owns, and widens the general harness.
- **Remote runner now.** Rejected by the owner. ACP over `ssh` remains the natural later transport.
- **Automatic host fallback when the VM is unavailable.** Rejected: it would present a weaker boundary as equivalent and violate the isolation premise.

## Compatibility

Schemas 23–25 are additive. A database at schema 23+ opened by an older binary is refused by the existing version check; no existing table or row is rewritten. Chat, provider, attachment, Library, scheduled-task and export contracts are unchanged except for additive events and settings. The coding tool is absent when the runtime is not ready, so existing chats behave exactly as before. Workspace roots are excluded from Local Ops backups by construction; restore reconciliation is documented. The feature does not change the loopback-only server posture, the provider transport, or the existing sandbox listener's origin isolation.

## Residual risks

- Generated code can exfiltrate its own provider key because network is allowed and the key is in the VM. Mitigation: scoped keys, a future provider proxy, and clear disclosure in Settings.
- A malicious workspace can attack the VM kernel through Virtualization.framework. The boundary is the hypervisor, not a separate physical machine.
- A prompt-injected coding agent can run any command inside its VM. The VM limits blast radius to that workspace and its network egress, not to the host filesystem.
- Image builds require network access and may fail on restricted networks. Setup reports the failure; coding remains unavailable.
- CodeGG's ACP surface may change. The adapter is pinned and the ACP client tolerates unknown fields; a version mismatch disables the capability instead of guessing.
