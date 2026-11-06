# Provider M003 Closure — Chat Completions tool-call rounds

Status: **closed**

Plan: [Provider M003](../../implementation/provider/003-chat-completions-tool-calls.md)

## Implementation summary

- OpenAI adapter (`crates/eggui-integrations/src/openai.rs`): optional `tools` / `tool_choice: auto` on `ChatRequest`, streamed assembly of `delta.tool_calls`, non-terminal `ToolCallsReady` after `[DONE]` when `finish_reason` is `tool_calls`, caps on call count and argument size.
- Core (`crates/eggui-core/src/lib.rs`): `GenerationEventKind::ToolCallsReady`, `ToolCallReady`, plus `ToolActivity` for downstream UI handoff.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Tools only when caller supplies them; no tool text as assistant prose | Integration uses conditional tools; integrator unit tests and store append path |
| `tool_calls_ready` only after `[DONE]` with complete calls | Adapter logic + workspace tests |
| Persistence stores non-terminal tool events | `eggui-store` journal; export `format_version` 2 when any event is tool-related |

## Verification

```text
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
npm --prefix web run check
npm --prefix web run test:e2e
```

Rust workspace tests and full Playwright e2e (9 tests) passed after the run-dispatch fix (see Chat M004 / server closure notes).

## Known limits

This milestone does not execute tools; execution is Integration M002. Live OpenCode Go smoke remains optional operational evidence for Provider M002, not a gate here.

## Recommendation

**Closed.** Integration M002 may proceed; adapter can emit and persist tool rounds.
