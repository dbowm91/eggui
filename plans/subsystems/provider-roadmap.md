# Provider Connectivity Roadmap

Status: proposed; M001 blocked on Foundation M001.
Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, ADR-0001.

## Purpose / owner

Own model connection configuration, model list, capability metadata, outbound HTTP adapter, streaming protocol decoder, error normalization and resource limits. Does not persist conversations, decide branching, or execute tools.

## Invariants

Credentials never enter browser or logs; connections are independent of Eggpool; stream terminal evidence is authoritative; no text/reasoning/tool event misclassification; unknown event types bounded and handled explicitly; cancellation propagates; model identities are connection-scoped.

## State / dependencies

No code yet. Hard: Foundation M001 for app transport/build; interface: Persistence M001 for per-run usage and model metadata. Eggpool HTTP routes are stable integration surface, not code to vendor.

## Milestones

- **M001 — OpenAI-compatible model discovery and bounded chat streaming** (capability; blocked until Foundation M001 closes). Provide configurable local/remote endpoint and optional Eggpool profile, finite/streaming fixtures, model selection, typed SSE events, protocol error states and connection test.

## User-visible exit / risks

User can discover/select models and see meaningful connection errors; streaming can recover from malformed chunks and premature EOF without false success. Some Ollama/LM Studio features are not necessarily portable over OpenAI compatibility; gate explicitly. Further protocol surfaces (Responses, Anthropic native, attachments/reasoning refinements) require separate plans when justified.
