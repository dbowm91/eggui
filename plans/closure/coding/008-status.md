# Coding 008 — CodeGG embedding host: closure record

Status: **closed**, with one unverified item: an app-level `build_software` call
from a chat transcript (the same gap M003's closure recorded). The image is
rebuilt, re-pinned and verified, and a descriptor-driven turn runs inside it.

Plan: [008-codegg-embedding-host](../../implementation/coding/008-codegg-embedding-host.md).
Source roadmap: [coding-roadmap](../../subsystems/coding-roadmap.md). Supersedes
the transport half of [Coding M003](../../implementation/coding/003-codegg-acp-delegation.md).

## What changed

| Area | Change |
|---|---|
| Transport | `crates/eggui-server/src/coding/host.rs` (new) replaces `acp.rs`: `codegg host --stdio`, `apiVersion 1`, `initialize`/`session/open`/`turn/submit`/`turn/cancel`/`session/close`, notifications `turn/text`, `turn/tool`, `turn/usage`, `turn/done`, `turn/error`. |
| Provider | One inline descriptor built from the selected `ProviderConnection` and the exact conversation model, sent as the `provider` field of `session/open` on the child's stdin. |
| Removed | `acp.rs`, `acp_tests.rs`, `GatewayShim`, `gateway_headers`, `codegg_provider_id`, `CodeggConfig`/`codegg_config`, `CodingLaunch::seed_config`, `CodingLaunch::seed_gateway`, `CODEGG_CONFIG_MOUNT`, `CODEGG_DAEMON_HOME`, the `/bin/sh -lc "… & exec …"` wrapper and the seed directory itself. |
| Guest command | `["/usr/local/bin/codegg", "host", "--stdio"]` (`CODEGG_GUEST_COMMAND`). |
| Errors | The plan's §5 taxonomy, one code per wire class. |
| Unchanged | VM boundary, supervisor, `RuntimeManager`, budgets, per-call deadline, scheduled watchdog, artifact capture, the `coding_result` part, schemas 24/25, Settings, the web app. |

## Evidence

### Descriptor

With `send_opencode_session`:

```json
{"baseUrl":"<connection base URL>","credential":{"kind":"api_key","value":"<redacted>"},"displayName":"EggUI","headers":[{"name":"x-opencode-session","value":"<conversation id>"}],"id":"eggui","models":[{"id":"<model>","supportsTools":true}],"protocol":"chat_completions"}
```

Without the flag and without discovery metadata the `headers` and `models`
keys are absent. Both shapes are asserted byte-for-byte in `host_tests.rs`, and
the key is asserted absent from `Debug`, stderr, errors, activity labels, events
and results.

### Removal proof

- `grep -rn "AcpSession\|GatewayShim\|gateway_headers\|codegg_provider_id\|CODEGG_CONFIG_MOUNT"` over `crates/` returns nothing.
- No `config.json` or `gateway.json` is written anywhere; the workspace layout no
  longer allocates a `seed/` directory, and a test asserts it is absent.
- `runtime/eggui-coding-image/` no longer ships `eggui-gateway-shim`;
  `guest/verify-image.sh` asserts the relay and its config are absent and checks
  `codegg host --stdio`'s `initialize` instead of ACP.

### Gates (this tree)

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo test -p eggui-server --bin eggui coding:: -- --test-threads=1` | 99 passed, 0 failed |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace --all-targets -- --test-threads=1` | 699 passed, 0 failed |

### Image

Rebuilt from CodeGG `089f9479c` (the commit that carries the host mode) through
`runtime/eggui-coding-image`, in a 6 vCPU / 12 GiB Linux arm64 VM, with no relay
in the guest scripts:

| Field | Value |
|---|---|
| reference | `localhost/codegg-coding:0.1.0` |
| digest | `sha256:ec847fd27c895f95b7ddd35c3226e8a3d503c1d12e74a55a35f27199cbaca9c9` |
| size | 262,855,091 bytes |
| in-VM verification | **51 PASS / 0 FAIL**, `VERIFY-DONE` |

The verification asserts the relay and `gateway.json` are absent and that
`codegg host --stdio` answers

```json
{"jsonrpc":"2.0","id":1,"result":{"apiVersion":1,"codeggVersion":"0.1.0","capabilities":["descriptor","streaming","cancellation","usage"]}}
```

with no provider, no network and no config (`host_exit=0`).

### Real turn inside the pinned image

The E004 host driver spawned the image through M001's helper and drove the
documented wire with a descriptor built from the `ocg` connection
(`x-opencode-session` header, `deepseek-v4.1-flash`, a model outside every
CodeGG built-in list):

```text
-> initialize                     <- apiVersion 1, capabilities [descriptor, streaming, cancellation, usage]
-> session/open {workspace:"/workspace", model:"deepseek-v4.1-flash", agent:"build",
                 approval:"yolo", sandbox:"full-host", provider:<descriptor>}
                                  <- {"sessionId":"65ff3c65-…","model":"deepseek-v4.1-flash", …}
-> turn/submit {"prompt":"Use bash to run: echo hi. Then reply with the single word: ok"}
<- turn/text ×2
<- turn/tool {phase:"started", toolName:"bash"}
<- turn/tool {phase:"finished", success:true}
<- turn/usage, turn/done {"stopReason":"end_turn"}
-> session/close                  <- {"closed":true}
host exit: 0
```

No seed file, no relay, no shell wrapper: the descriptor carried the header the
gateway requires and the model id went through unchanged.

## Acceptance status

| Plan §11 criterion | Status |
|---|---|
| 1. Real turn on the pinned image, exact model, descriptor header, no seed, no relay | met at the host level (transcript above); the app-level call is the open item |
| 2. Metadata used when present; a model without metadata still works | met (unit) |
| 3. Cancellation within 15 s and a follow-up turn succeeds | met (unit: cancel ack 2 s + 10 s grace) |
| 4. A real provider failure maps to the documented code | met: a real upstream `400` produced `invalid_request` with `providerStatus: 400` |
| 5. `apiVersion` mismatch disables coding with `coding_protocol_mismatch` | met (unit) |
| 6. Tool absent in deep research, present for ordinary and scheduled runs | met (existing availability matrix) |
| 7. Watchdog and `coding_result` part unchanged | met (tests) |
| 8. No credential in argv, a file, a log, an activity row, an event or a result | met (unit + scan) |
| 9. Image contains no relay; no seed directory is created | met (in-VM check + workspace layout test) |

## Known deviations

- The frame bound stays at the stricter 1 MiB (the contract allows 8 MiB). A
  larger inbound frame drops the connection and fails pending requests with a
  typed error.
- `format_result` appends `Usage: …` only when the provider reported usage; the
  six-line M003 shape is otherwise unchanged and `coding_result_part` is
  unchanged.
- A cancel stops the helper after the grace period, so the workspace stays
  usable but the session is not reused (unchanged from M003).
- Discovery publishes no context window, so a descriptor model entry usually
  carries `id` and `supportsTools` only; CodeGG then falls back to its own
  resolution.
