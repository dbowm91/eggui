# Provider Connectivity Roadmap

Status: M001 closed; future protocol surfaces require separate planning.
Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, ADR-0001.

## Purpose / owner

Own model connection configuration, model list, capability metadata, outbound HTTP adapter, streaming protocol decoder, error normalization and resource limits. Does not persist conversations, decide branching, or execute tools.

## Invariants

Credentials never enter browser or logs; connections are independent of Eggpool; stream terminal evidence is authoritative; no text/reasoning/tool event misclassification; unknown event types bounded and handled explicitly; cancellation propagates; model identities are connection-scoped.

## State / dependencies

Foundation M001 is closed. Interface: Persistence M001 for per-run usage and model metadata; the shared generation event envelope is frozen in `architecture/generation-event-v1.md`. Eggpool HTTP routes are stable integration surface, not code to vendor.

## Milestones

- **M001 — OpenAI-compatible model discovery and bounded chat streaming** (capability; closed). Configurable local/remote endpoints, model discovery/manual fallback, typed events, connection test and failure/cancel handling. See `plans/closure/provider/001-status.md`.

## User-visible exit / risks

User can discover/select models and see meaningful connection errors; streaming can recover from malformed chunks and premature EOF without false success. Some Ollama/LM Studio features are not necessarily portable over OpenAI compatibility; gate explicitly. Further protocol surfaces (Responses, Anthropic native, attachments/reasoning refinements) require separate plans when justified.
