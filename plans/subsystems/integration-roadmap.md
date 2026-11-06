# Optional Eggsearch Integrations Roadmap

Status: M001 closed.
Refs: `plans/000-long-term-specification.md`, `plans/002-long-term-roadmap.md`, ADR-0001.

## Purpose and boundaries

Own optional search/MCP/tool integrations; preserve independently usable core chat and constrain external context. Eggpool provider adapter belongs to Provider, not a second model runner here. Eggsearch remains an independent deterministic search engine, not a durable RAG database.

## Milestones

- **M001 — Eggsearch-powered web retrieval and citations** (closed; hard: Chat M001 and Provider M001; interface: Persistence M001 for evidence references). Explicit search action, bounded fetch, persisted run provenance, trust-marked context, citation resolution, and optional failure handling are implemented. Verification: `plans/closure/integration/001-status.md`.
- **Later, not yet implementation-authorized**: model-invoked `web_search` / `web_fetch`, and generic MCP tool execution with approvals, tool schema discovery, audit, and an adverse-content boundary. Chat M003 only relocates the explicit M001 controls into the chat workspace. A tool loop reverses the M001 invariant against executing model-written tool calls and needs a superseding ADR plus its own milestone. Do not start that work from Provider M002 or Chat M003.

## Invariants and risks

External content is untrusted; URL retrieval must reuse Eggsearch SSRF controls, not raw unrestricted Eggfetch. Bound result counts, source bytes and model context inclusion. Never execute tool calls based only on model-generated text; never leak provider secrets via tool results.

## Exit

Optional search provides traceable citations, is disableable, and does not prevent offline app startup, direct chat or restart.

M001 closes this exit. Generic MCP tool execution remains a separately planned future capability.
