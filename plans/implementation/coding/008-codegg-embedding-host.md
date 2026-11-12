# Coding 008 — CodeGG embedding host

Status: **blocked — requires CodeGG embedding host E001–E003 (inline provider descriptor, `codegg host --stdio`, `codegg-sdk`)**. Not started.

Repository baseline: `ed12785` plus the uncommitted Coding M001–M004 line (schema 25). Do not stage, rewrite or revert unrelated owner work.

Source roadmap: [coding-roadmap](../../subsystems/coding-roadmap.md). Long-term requirements: [specification](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md), [roadmap](../../002-long-term-roadmap.md), [planning process](../../003-planning-process.md). Applicable ADRs: [ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md), [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md).

Primary class: capability.

## 1. Objective

Replace EggUI's ACP delegation with CodeGG's embedding host protocol so EggUI
controls the coding session directly: it supplies the provider connection inline
(endpoint, key, headers, model metadata), names the exact model, sets policy per
session, receives structured events and usage, cancels precisely, and maps a
typed provider failure to an actionable code — with no seed configuration file
and no in-VM gateway relay.

The VM boundary is unchanged: CodeGG still runs inside the per-workspace Linux
VM, started by the M001 helper, one session per workspace.

## 2. Readiness and dependencies

HARD: CodeGG embedding host **E001** (inline provider descriptor), **E002**
(`codegg host --stdio`, `apiVersion: 1`), **E003** (`codegg-sdk`, conformance).
This plan consumes their published contract and does not re-implement it.

INTERFACE: `crates/eggui-server/src/coding/acp.rs` (the file this plan replaces),
`supervisor.rs` (`CodingLaunch`, `start_coding`), `runtime_manager.rs`
(`RunSpec.env`, image pin), `main.rs` (`run_coding_tool`, activity, result part),
`crates/eggui-integrations/src/catalog.rs` (`ProviderConnection`), the coding
image harness in `runtime/eggui-coding-image/`.

OPERATIONAL: a rebuilt coding image containing a CodeGG commit that includes
E002/E003, imported into the runtime image store and pinned; a real connection
and model for qualification.

SOFT: CodeGG improvements to structured file results; not required.

## 3. Inspected current-state evidence

- `acp.rs` speaks ACP v1 over the helper's pipes, checks `agentInfo.name ==
  "codegg"` and `protocolVersion == 1`, and has no way to influence the provider
  beyond the seed file.
- The seed config is written with `base_url` and `auth.value`; provider ids must
  be CodeGG built-ins (`codegg_provider_id`), because a custom id fails with
  `provider_not_found`.
- A gateway that needs `x-opencode-session` forces `gateway.json` plus
  `/usr/local/bin/eggui-gateway-shim` and a `command` wrapper
  (`/bin/sh -lc "… & exec codegg acp …"`); the relay is baked into the image.
- CodeGG has no place to accept model metadata: `ProviderConfig.models` carries
  only `{name, variants}`. The conversation's model id is passed, but its
  context window and tool support are guessed by CodeGG.
- Provider failures surface as `codeggFailureCategory: "provider_api"` with no
  status or class; the tool maps that to a single
  `coding_provider_unsupported`.
- A real ACP turn through the relay succeeds (tools, `stopReason: "end_turn"`,
  a written file), so the transport is functional; the limits above are contract
  limits, not failures.
- The relay and seed are two extra credential carriers and an extra process
  inside the VM that exist only to work around the missing embedding surface.

## 4. Invariants and non-goals

Invariants:

- CodeGG always runs inside the workspace VM, started by the M002 supervisor
  through `RuntimeManager::run`. No host CodeGG, no `container` daemon.
- One host session per workspace; one active turn; a second call returns
  `coding_busy`.
- The provider credential travels on the host's stdin, never on argv, never in a
  file, never in a log, activity row, result or event.
- The exact conversation model id is passed unchanged; nothing is remapped to a
  CodeGG catalogue.
- The session handshake is versioned: `apiVersion: 1` plus a capability check. A
  mismatch disables coding with `coding_protocol_mismatch` rather than guessing.
- The tool is advertised only when the runtime is ready, the image is pinned and
  present, and the host protocol is available.
- Budgets, cancellation bounds, the scheduled watchdog, artifact capture and the
  `coding_result` part are unchanged.
- Every previous ACP-only affordance (seed removal on stop, stderr redaction,
  1 MiB frame bound, activity caps) has an explicit replacement.

Non-goals:

- Running CodeGG outside the VM, or in-process.
- A second transport alongside the host protocol (no ACP fallback in the pinned
  image; the image pin makes the requirement unambiguous).
- Changing the workspace, artifact, Library or scheduled-task schemas.
- Passing tools, MCP servers or system prompts to CodeGG beyond the existing
  brief.
- A host-side provider proxy.

## 5. Expected changes

### Host client

New `crates/eggui-server/src/coding/host.rs` replacing `acp.rs`:

- Spawn `codegg host --stdio` through the supervisor with the workspace, home and
  `HOME`/proxy environment (no `CODEGG_TUI_CONFIG`, no seed).
- `initialize` → require `apiVersion == 1`; record capabilities.
- `session/open` with `{workspace: "/workspace", model, agent, approval: "yolo",
  sandbox: "full-host", provider: <descriptor>}`.
- `turn/submit`, an event pump, `turn/cancel`, `session/close`.
- Reader task with a bounded frame; writer serialized; 1 MiB cap retained.

### Provider descriptor

Built from the selected `ProviderConnection`:

```json
{
  "id": "eggui",
  "baseUrl": "<connection base URL>",
  "protocol": "chat_completions",
  "headers": [{ "name": "x-opencode-session", "value": "<uuid>" }],
  "credential": { "kind": "api_key", "value": "<resolved key>" },
  "models": [{ "id": "<model>", "contextWindow": 128000, "maxOutputTokens": 8192, "supportsTools": true }]
}
```

Field names are CodeGG's wire spelling (camelCase, matching the rest of its
protocol types); the contract of record is CodeGG's `docs/embedding.md`. `headers` carries `x-opencode-session` when the connection
sets `send_opencode_session`; the key comes from the same resolution as today;
the model entry is filled from EggUI's discovery data when available, and omitted
when not (CodeGG then resolves its own default). The descriptor is written to the
child's stdin as part of `session/open`, never to a file.

### Removals

- `coding/acp.rs`, `GatewayShim`, `gateway_headers`, `codegg_provider_id`,
  `gateway.json`, the `config.json` seed write, `CodingLaunch::seed_config` and
  `seed_gateway`.
- `runtime/eggui-coding-image/guest/eggui-gateway-shim` and its install/verify
  steps.
- The `/bin/sh -lc "… & exec …"` command wrapper.

### Tool integration

- Activity from `turn/text` and `turn/tool` through the existing throttle (one
  row per second, 120 rows, 240-character labels).
- Result from `turn/done` (stop reason, usage, summary) plus the existing
  `git status` read and artifact manifest read.
- Error mapping: `auth` → `coding_provider_unconfigured` (with a Settings link),
  `model_not_found`/`model_not_supported` → `coding_model_unavailable`,
  `context_length` → `coding_context_too_large`, `rate_limit` →
  `coding_rate_limited`, `transport`/`protocol` → `coding_runtime_crashed`,
  `cancelled` → the existing cancelled turn.

### Settings and image

- Settings are unchanged; the model picker still selects the conversation model
  or `coding_model`.
- The image is rebuilt from a CodeGG commit containing the host mode, the relay
  is dropped, the digest is re-pinned, and the settings payload's image object is
  unchanged.

## 6. Ordered work packages

### A — Descriptor builder

Build and validate the descriptor from a connection and model; header from
`send_opencode_session`; metadata from discovery when present. Acceptance: a
table-driven test for the descriptor shape, the header presence/absence, the
credential redaction, and a model without metadata producing a descriptor with
no `models` entry.

### B — Host client and session

Implement spawn, handshake, `session/open`, `turn/submit`, event pump, cancel and
close against a fake host fixture. Acceptance: ordered events, usage, busy
refusal, cancellation, crash, protocol mismatch, and a bounded frame.

### C — Tool integration and removals

Wire activity/result/errors into `run_coding_tool`, delete the ACP path, the
relay and the seed. Acceptance: the existing tool tests are ported; the result
part is unchanged; no reference to `GatewayShim` or `codegg_provider_id`
remains.

### D — Image and pin

Rebuild `runtime/eggui-coding-image/` without the relay, with a CodeGG commit
that has `host`; re-import, verify `codegg host --stdio` answers `initialize`,
and re-pin the digest. Acceptance: an in-VM transcript and the new constant.

### E — Qualification, docs and closure

Run the real turn with the owner's connection and exact model, a cancellation,
and a scheduled call; update the architecture docs and write the closure.

## 7. Crash, cancel, error and concurrency semantics

- One session and one active turn per workspace; a second call is `coding_busy`.
- Cancel sends `turn/cancel`, waits up to 10 s, then stops the helper; the turn
  is `cancelled` and the workspace remains usable.
- A host or CodeGG crash ends the VM; the supervisor records `error`; the tool
  returns `coding_runtime_crashed` and does not replay side effects.
- A protocol mismatch (missing `apiVersion: 1`, wrong capabilities, unexpected
  method) stops the helper and disables coding with
  `coding_protocol_mismatch`; it never falls back.
- Server shutdown closes the session where possible and stops every helper.
- EOF or a broken pipe fails pending requests with a typed error.

## 8. Migration and compatibility

No schema change: 24 (CodeGG session fields) and 25 (artifacts) stay as they are;
the stored `codegg_session_id` becomes a host session id and is reused the same
way. Settings are unchanged. The ACP path and the relay are deleted in this
milestone; there is no dual protocol, because the image pin and the handshake
make the requirement explicit. A database restored from an ACP-era backup keeps
its workspace rows; their stored session ids are ignored and a new session is
opened.

## 9. Tests

Focused:

- Descriptor: header presence/absence, credential redaction, metadata present and
  absent, invalid base URL, oversized header list.
- Host client: handshake version mismatch, ordered events, usage reported and
  absent, busy, cancel, crash, bounded frame, unknown notification ignored.
- Tool: availability matrix, result shape, error mapping per class, budget and
  deadline unchanged.

Broad:

- The full Rust suite, web build and the coding Playwright specs.
- A gated real test `EGGUI_CODEGG_IT=1` that opens a session with a descriptor
  and completes one turn on the pinned image.
- An image verify that `codegg host --stdio` answers `initialize` with
  `apiVersion: 1`.

Security assertions: the key appears in no argv, file, log, activity row, event,
tool result or export; headers carry no credential; the descriptor is not
persisted.

## 10. Documentation

- `architecture/coding-workspaces.md`: the transport section is replaced — host
  protocol, descriptor, removals, error taxonomy, no relay.
- `architecture/providers-and-events.md`: the descriptor section replaces the
  seed-config section.
- `architecture/supported-features.md` and `chat-flow.md`: the coding capability
  wording.
- `runtime/eggui-coding-image/README.md`: no relay; the host binary is the guest
  command.

## 11. Acceptance

1. A real coding turn completes on the pinned image with the conversation's exact
   model, a descriptor-supplied header, no seed file and no relay.
2. The descriptor's model metadata is used when present; a model without
   metadata still works.
3. Cancellation ends the turn within 15 s and a follow-up turn succeeds.
4. A real provider failure maps to the documented code (auth, model, context,
   rate limit or transport), not to a single generic class.
5. `apiVersion` mismatch disables coding with `coding_protocol_mismatch`.
6. The tool remains absent in deep research and present for ordinary and
   scheduled runs when the runtime and image are ready.
7. The scheduled watchdog and the `coding_result` part are unchanged.
8. No credential appears in argv, a file, a log, an activity row, an event or a
   result.
9. The image contains no relay and no seed directory is created.

## 12. Stop conditions

Stop and re-scope if:

- CodeGG's host protocol cannot accept an inline descriptor with headers.
- The host protocol needs a daemon, a global config or a project/worktree the VM
  does not have.
- A secret must cross argv or a file to make the path work.
- Model metadata cannot be supplied without changing CodeGG's public contract.
- The image cannot ship a CodeGG commit with the host mode.
- Any ACP-era guarantee (cancellation bound, redaction, scheduled watchdog)
  cannot be preserved.

## 13. Closure evidence and handoff

The closure record must include: the CodeGG E001–E003 closure references; the
descriptor transcript with the header name and the credential redacted; the host
session transcript (initialize → open → events → done); the cancellation timing;
the error-class matrix; the image digest and the in-VM `initialize`; the removal
proof (no relay, no seed); the security scan; the full gate results; and the
roadmap and registry updates. Coding M003's ACP path is recorded as superseded by
this milestone.
