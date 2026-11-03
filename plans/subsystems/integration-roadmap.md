# Optional Eggstack Integrations Roadmap

Status: proposed; M001 blocked on Chat M001 + Provider M001.
Refs: `plans/000-long-term-specification.md`, `plans/002-long-term-roadmap.md`, ADR-0001.

## Purpose and boundaries

Own optional search/MCP/tool integrations; preserve independently usable core chat and constrain external context. Eggpool provider adapter belongs to Provider, not a second model runner here. Eggsearch remains an independent deterministic search engine, not a durable RAG database.

## Milestones

- **M001 — Eggsearch-powered web retrieval and citations** (capability; hard: Chat M001 and Provider M001; interface: Persistence M001 for evidence references). Connect through MCP Streamable HTTP initially, with an optional embedded Rust SDK only after size/build parity evidence. Explicit search action or user-enabled per-conversation auto-search; source display, bounded fetch, failures surfaced without harming core chat.
- **Later, not yet implementation-authorized**: generic MCP tool execution with approvals, tool schema discovery, audit, and adverse-content boundary; separate ADR + milestone plans required.

## Invariants and risks

External content is untrusted; URL retrieval must reuse Eggsearch SSRF controls, not raw unrestricted Eggfetch. Bound result counts, source bytes and model context inclusion. Never execute tool calls based only on model-generated text; never leak provider secrets via tool results.

## Exit

Optional search provides traceable citations, is disableable, and does not prevent offline app startup, direct chat or restart.
