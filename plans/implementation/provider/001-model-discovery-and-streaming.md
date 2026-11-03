# Provider Milestone 001 — Model discovery and bounded chat streaming

Status: closed

Repository baseline: `fc5e5a9627e8ee591f0709adc93d44ec7c62b302` (planning-only bootstrap; **no EggUI runtime code** at original handoff); Foundation M001 is now closed in the current worktree.

Source roadmap: `plans/subsystems/provider-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, governance `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`.

Primary class: capability

## 1. Objective

Connect EggUI to direct OpenAI-compatible model endpoints including Eggpool, allow discovery/selection and generate typed incrementally streamed answers with truthful error/usage/reasoning states.

## 2. Why this milestone is blocked / dependencies

HARD: Foundation M001 closure (HTTP API, build and task lifetime) is satisfied. INTERFACE: Persistence M001 run/event/usage DTO is frozen as `eggui_core::GenerationEvent` in `architecture/generation-event-v1.md`; preserve that wire shape while implementing.

## 3. Current implementation evidence

No EggUI provider code yet. Eggpool exposes authenticated GET /v1/models and POST /v1/chat/completions with SSE, plus stateless /v1/responses; it does not store chat. Eggfetch-core supports streaming client bodies. LM Studio/Ollama OpenAI-compatibility may vary by feature; do not assume every upstream implements exactly the same event contract.

## 4. Invariants that must not regress

Provider keys backend-only; connection-scoped model identity; cancel propagates to client HTTP task; never buffer entire stream; never synthesize success on EOF; no implicit retry after visible output; model-specific settings are capability gated; missing Eggpool is not a startup failure; no unbounded error/log payload.

## 5. Scope

IN: endpoint profiles, create/edit/delete connection UI/API (without exposing keys), connection test, model catalog, defaults/favorites primitive, Chat Completions finite+SSE, typed events, cancellation, usage and reasoning where provable. OUT: native Anthropic/Gemini, OpenAI Responses stateful features, browser tool execution, provider account management, local model inference.

## 6. Required production changes

Introduce ModelBackend trait, ConnectionConfig with private secret reference, Eggfetch-backed transport with endpoint allowlist/configured base URL, timeout and body limits, request builder handling message parts, SSE frame parser that survives arbitrary chunk splits/CRLF/multiline data, typed GenerationEvent v1 with monotonic seq, run_id, content/reasoning/usage/terminal/error. Normalize finish_reason and [DONE] according to documented endpoint variant; unknown vendor events must not be emitted as ordinary assistant text. Version request/response DTOs. Use Eggpool as another configured endpoint, not a required crate or history owner.

## 7. Ordered work packages

### Work package A — connection/capabilities

Required changes: Add persisted, private connection settings and public metadata projection; support /v1/models discovery, manual ID fallback with explicit warning, endpoint health and precise connection errors; validate URL schemes/loopback and explicit remote endpoints.

Acceptance evidence: Local mock/Eggpool /v1/models discovery and no-key-leak assertions pass; browser never receives API keys.

### Work package B — streaming and decoding

Required changes: Build bounded incremental SSE parser and normalized event state machine, including reasoning/usage only when transport genuinely supplies them. Model request and stream response must support client cancellation and bounded response channels.

Acceptance evidence: Fragmented UTF-8, multiline events, error chunk, unknown fields, terminal evidence, EOF before terminal, and cancellation fixtures pass.

### Work package C — integration proof

Required changes: Connect provider adapter to Foundation API/run service seam; verify one configured direct mock and one Eggpool-compatible fixture; parameter mapping behavior and model refresh offline behavior.

Acceptance evidence: Multiple connection model IDs remain unambiguous; failure details are concise and actionable; no auto retry duplicates generated content.

## 8. Failure, cancellation, restart and contention semantics

Timeout before response differs from missing terminal midstream. Once visible tokens are emitted, retry requires an explicit new run, never automatic replay. Provider 401/403/429/5xx are distinct typed errors. Cancellation drops upstream response and promptly releases bounded capacity. Invalid/malformed vendor payload produces failure or explicit unsupported detail, not fabricated assistant text.

## 9. Compatibility and migration

No history schema changes except agreed run linkage to Persist M001. Connection secrets private and excluded from export; migrations must preserve previously saved connection metadata if format evolves. No assumption every model supports images, reasoning or tool calls.

## 10. Required tests

Tokenizer-independent chunk-split SSE property tests; UTF-8 split fuzz/fixtures; timeout/rate-limit/provider-401/500; terminal and incomplete EOF; concurrency/cancel; URL parsing/secret redaction; model catalog cache/offline state; typed API compatibility tests.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run. Run the focused suites as the workspace introduces them, then the broad gate; document environment exceptions.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
# test mock model and optional real local Eggpool smoke (not required for offline CI)
```

## 12. Documentation updates

architecture/providers-and-events.md, connection configuration/secret storage, supported compatibility semantics, provider error taxonomy, capability matrix and registry status.

## 13. Acceptance criteria

From UI/API a user can configure an endpoint, discover/select a model, request a streamed response, stop it, view explicit upstream failure and see accurate usage/reasoning only when supported; Eggpool outage doesn't make app or local history unusable.

## 14. Stop conditions

If direct provider SDK assumptions contradict the observed wire contract, capture fixture and revise adapter; never silently send unsupported multimodal items or expose a key to frontend.

## 15. Closure evidence required

Recorded versions, live or mock endpoint evidence, SSE raw fixture coverage, browser evidence for error states, duration/cancel bounds, no-secret proof, precise compatibility limits.

## 16. Handoff notes

Keep transport and protocol codecs isolated from the chat domain. Do not introduce provider-specific routing logic already owned by Eggpool.

Closed in the current worktree. See `plans/closure/provider/001-status.md` for the requirement matrix, mock/browser evidence, exact verification gate, and known compatibility limits.
