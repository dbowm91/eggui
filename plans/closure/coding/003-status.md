# Coding M003 Closure — CodeGG ACP delegation

Status: **conditionally closed** (2026-11-12) — the delegation path is implemented and verified end to end against the real coding image, the real ACP adapter and a real model-driven turn through the VM relay; the only unverified item is a full app-level chat transcript.

Plan: [Coding M003](../../implementation/coding/003-codegg-acp-delegation.md)

ADRs: [ADR-0017](../../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md), [ADR-0018](../../adrs/ADR-0018-own-vm-runtime-helper.md)

Baseline: `main` at `ed12785` plus the uncommitted M001/M002 line. Schema advances 23 → 24. No commit was made.

Prerequisites: [Coding 005](../../implementation/coding/005-runtime-guest-environment.md) and [Coding 006](../../implementation/coding/006-coding-image.md), both closed.

## Summary

In an ordinary chat the general harness can now call one `build_software` tool; the server resolves or creates a coding workspace, boots the pinned coding image through the M001 helper, starts one `codegg acp` process, streams bounded `coding` activity, and returns a compact result with the summary, changed files, artifact names, elapsed time and warnings. A completed turn persists a `coding_result` message part, which the web client renders as a result card. Scheduled runs get the same tool with a coding-aware watchdog extension.

The ACP client speaks v1 over the helper's plain pipes with no PTY: framing, request routing, timeouts, cancellation, crash recovery and `session/load`. Provider credentials exist only in the read-only seed directory and the guest's own home; the helper's argv `--env` channel carries only non-secret configuration.

## What was verified

| Requirement (plan §4, §5, §11) | Evidence |
|---|---|
| Schema 24, additive, no row inserted | `migrations/0024_coding_codegg.sql`, `SCHEMA_VERSION = 24`; `coding_codegg_schema_24_applies_to_a_populated_schema_23_replica` asserts version, zero FK violations, legacy rows untouched, session/network persistence across reopen, deadline preserved, tombstoned workspace still satisfies the FK, and a hard delete nulls `coding_workspace_id` instead of deleting run history |
| ACP v1 handshake, real image, no PTY | In the built image: `initialize` → `{"protocolVersion":1,"agentInfo":{"name":"codegg","version":"0.1.0"}}`, `authMethods: []`; `session/new` with `cwd=/workspace` → `sessionId` and `codeggPolicy.effective = {approvalMode: yolo, sandbox: full_host}` |
| Exact spawn contract | Guest command `/usr/local/bin/codegg acp --approval-mode yolo --sandbox full-host`; guest environment `HOME=/home/agent`, `CODEGG_DAEMON_HOME=/home/agent/.codegg/daemon`, `CODEGG_TUI_CONFIG=/run/eggui-seed/config.json`; seed mounted read-only, `config.json` mode `0600` |
| Generated config accepted by CodeGG | `codegg validate --config /run/eggui-seed/config.json` → `Configuration is valid`, exit 0 |
| Provider block names a real CodeGG provider | Corrected during verification: CodeGG resolves the model's provider segment against a built-in registry and rejects a custom id with `provider_not_found`. A connection is now mapped to a built-in (`opencode.ai` → `opencode_go`, `openrouter.ai` → `openrouter`, otherwise `openai` with the connection's `base_url`); proven with a custom id (rejected) and a built-in id (turn started) |
| Tool definition and dispatch | `build_software` with `request` (1–8000), `constraints` (≤2000), `attachments` (≤8); refusals `coding_unavailable`, `coding_busy`, `coding_budget_exhausted`, `coding_deadline_reached`, `coding_invalid_request` |
| Tool absent in deep research, present otherwise only when ready and pinned | `coding_available(deep_requested, image_pinned, enabled, setup_state)`; availability-matrix tests |
| Fake ACP turn creates files, returns the exact result shape | `coding::` suite: 61 tests including the fake ACP process for handshake/prompt, framing edge cases (fragmented frames, several frames per read, oversized line recovery, invalid UTF-8, unknown notification, duplicate id, prompt error, gap, cancel, helper kill, crash-then-load, silent-helper timeout) |
| Cancellation | Stop during a streaming turn returned in 0.53 s, stopped the helper and left the workspace `stopped` and reusable |
| Scheduled runs | A fake 12-minute call survives, a 31-minute call is killed by the watchdog, a run without coding still dies at ten minutes; the deadline survives a restart; completion clears it; the notification gains one bounded line |
| `coding_result` part | Exactly one part per completed call, none for failure or pre-cancel, survives a store round-trip, contains no key or host path |
| No secret reaches a model-visible surface | Key-absence assertions across tool results, activity rows, run events, settings payload and the seed; `config.json` `0600`; `/workspace` contains no `.codegg` and no seed file; the seed directory is removed on stop |
| Runtime status reports the image | `settings.coding.coding_image = {reference, digest, size_bytes, pinned}` with the Coding 006 digest |
| Web UI | 625 web tests at the M003 frontend close, `check` 0 errors, `build` pass, Playwright 2/2 for settings persistence and the activity/result rendering, including an HTML-injection assertion |

Commands actually run:

```sh
cargo test -p eggui-server --bin eggui coding:: -- --test-threads=1     # 61 passed (64 after the digest/mapping work)
cargo test -p eggui-server --bin eggui tests::coding -- --test-threads=1 # 16 passed
cargo test -p eggui-server --bin eggui -- --test-threads=1               # 469 passed
cargo test -p eggui-store -- --test-threads=1                            # 137 passed
cargo fmt --all -- --check && cargo clippy --workspace --all-targets -- -D warnings
npm --prefix web run check && npm --prefix web run test && npm --prefix web run build
cd web && EGGUI_E2E_PORT=4288 npx playwright test coding-delegation      # 2 passed
```

Real-image transcript (helper-level, no app, no provider prompt):

```text
codegg validate --config /run/eggui-seed/config.json → Configuration is valid
initialize  → protocolVersion 1, agentInfo.name "codegg", authMethods []
session/new → sessionId, codeggPolicy.effective {approvalMode: yolo, sandbox: full_host}
prompt (custom provider id) → -32000 provider_not_found: Provider not found: eggui_ocg
prompt (built-in id)        → turn started, failed with codeggFailureCategory "provider_api"
```

## Gateway compatibility and the real turn

The configured connection is an OpenCode gateway that routes by request affinity.
A direct probe established the exact contract:

```text
Authorization only                       -> 403 Cloudflare 1010 (diagnostic client UA; not an EggUI path)
normal UA, no x-opencode-session         -> 400 MissingSessionID
normal UA + x-opencode-session: <id>     -> 200
```

EggUI already sends that header on its own chat requests (`send_opencode_session`).
CodeGG cannot: its generic `openai` provider has no per-request header control,
and its `opencode_go` provider uses a fixed endpoint and rejects any model that is
not on its reviewed wire-mapping list (`model "…" has no reviewed wire mapping`).

So the VM now runs a relay. The delegate writes `gateway.json` into the seed
(`{"upstream": …, "headers": {"x-opencode-session": …}}`) and starts
`/usr/local/bin/eggui-gateway-shim` before `exec`-ing CodeGG. The relay listens on
`127.0.0.1:8787` inside the guest only, forwards to the real upstream, adds the
connection's headers and a fixed `User-Agent: eggui-coding/1.0`, and streams the
response back. CodeGG is pointed at `http://127.0.0.1:8787/v1` with the generic
`openai` provider, and the model id is exactly the one the chat uses. The key is
never in the relay: it forwards whatever `Authorization` CodeGG sends.

A real turn through the baked image and the baked relay:

```text
initialize  → protocolVersion 1, agentInfo.name "codegg"
session/new → sessionId, codeggPolicy.effective {approvalMode: yolo, sandbox: full_host}
tools       → write, read, bash
result      → {"stopReason": "end_turn", "codeggUsage": {…, "contextLimit": 32000}}
workspace   → hello.txt = "ok\n"
elapsed     → 11.6 s
```

Model compatibility is a property of the model, not of the transport:
`claude-haiku-5-5` rejects CodeGG's request shape with
`400 … This model does not support assistant message prefill`, while
`deepseek-v4.1-flash` completes cleanly. The default remains the conversation's
model; an incompatible model produces the provider's own actionable error.

## What was not verified, and why

1. **A full app-level chat transcript** (chat → `build_software` → CodeGG → result
   card). The tool path, the result part and the card are covered by the fake ACP
   fixture, the server suite and Playwright; a real turn was proven at the ACP
   layer with the same spawn, config and transport the tool uses. Driving it
   through a model-chosen tool call needs a chat model that both calls tools and
   accepts CodeGG's request shape, which this session did not exercise.
2. **Real 12- and 31-minute calls.** The watchdog arithmetic is exercised by moving
   `started_at_ms`; no wall-clock half-hour call was run.
3. **In-guest `offline` and `proxy` package-install behaviour.** The network mode
   reaches the helper and the environment carries proxy variables; no package
   install was run under either mode.
4. **A full server restart between a turn and its completion.** The result part and
   the notification note are in memory until the run completes, and a restart
   interrupts the run anyway.
5. **A real `codegg models` preflight.** Deferred: it would need a second guest
   process and therefore a second VM boot per config.

## Corrections made during verification

- **Image reference form.** The image store matches references by exact string, so `repo@sha256:…` never resolves. The spawn now passes the stored tag and the digest separately as `--image-digest`, which the helper verifies before boot (exit 66 on mismatch). This is stronger than the earlier intent and is covered by `run_spec_pins_the_image_digest_and_still_uses_the_store_tag`.
- **Provider id and transport.** A custom `eggui_<connection>` id is never in CodeGG's registry; a connection now either maps to a built-in or, when its gateway needs a header, goes through the in-VM relay with the model id unchanged.
- **The earlier "provider gateway blocks CodeGG" reading was wrong.** The block was a diagnostic client's User-Agent, then a missing session header. Both are now addressed: the relay supplies the header, and the real turn completes.
- **Provider id.** As above: a custom `eggui_<connection>` id is never in CodeGG's registry; the plan now records the built-in mapping.
- **Image presence.** The tool is advertised when the image is pinned; the plan also requires it to be present in the store. See the open item below.

## Closed during this pass

Availability originally required only the pinned digest. It now also requires the runtime's image store to hold that exact digest (`RuntimeManager::image_present` reads `state.json`, and `CodingDelegate::image_ready` combines the two), so a build without the image installed does not advertise a tool whose first call would fail on a pull. `runtime/eggui-coding-image/README.md` and `architecture/coding-workspaces.md` record that the harness must import into the runtime's image store.

## Recommendation

`conditionally closed`: the delegation capability, its contracts and its failure semantics are implemented and verified against the real image, the real ACP adapter, a real model-driven turn through the VM relay, and the real web client. The one unverified acceptance item is the app-level chat transcript that drives the tool end to end, recorded rather than claimed. M004 proceeds against the `coding_result` part and the artifact manifest contract.
