# Optional Eggsearch Integrations Roadmap

Status: M001–M004 closed.
Refs: `plans/000-long-term-specification.md`, `plans/002-long-term-roadmap.md`, ADR-0001, ADR-0002.

## Purpose and boundaries

Own optional search/MCP/tool integrations; preserve independently usable core chat and constrain external context. Eggpool provider adapter belongs to Provider, not a second model runner here. Eggsearch remains an independent deterministic search engine, not a durable RAG database.

## Milestones

- **M001 — Eggsearch-powered web retrieval and citations** (closed; hard: Chat M001 and Provider M001; interface: Persistence M001 for evidence references). Explicit search action, bounded fetch, persisted run provenance, trust-marked context, citation resolution, and optional failure handling are implemented. Verification: `plans/closure/integration/001-status.md`.
- **M002 — Model-invoked Eggsearch** (closed; hard: Provider M003; interface: Chat M004 instructions message). ADR-0002 authorizes the loop for `web_search` and `web_fetch` only; M004/ADR-0004 supersede its default-off clause. See `plans/closure/integration/002-status.md`.
- **M003 — Ready-to-use Eggsearch web search** (closed; hard: Integration M001/M002, Provider M003, Chat M004). Default loopback discovery, live capability status, Eggsearch 0.4.4 response normalization, clean tool context, URL/round hardening, and real-shape fixture coverage. Verification: `plans/closure/integration/003-status.md`.
- **M004 — Web search on by default** (closed; hard: Integration M001–M003). New/existing conversations default on, persisted global Settings opt-out, live-probe gating, and composer/Instructions controls. Verification: `plans/closure/integration/004-status.md`; ADR-0004.
- **Later, not implementation-authorized**: generic MCP tool execution, arbitrary search backends, tool schema discovery, and any tool besides the two named functions.

## Invariants and risks

External content is untrusted; URL retrieval must reuse Eggsearch SSRF controls, not raw unrestricted Eggfetch. Bound result counts, source bytes and model context inclusion. Never execute a tool call that is only model-written prose. ADR-0002 allows execution of two structured Eggsearch functions under the M002 caps. Never leak provider secrets via tool results.

## Exit

Optional search provides traceable citations, is disableable, and does not prevent offline app startup, direct chat or restart.

M001 closes the explicit-search exit. M002, once closed, adds the opt-in model loop without making Eggsearch mandatory. Generic MCP tool execution remains a separately planned future capability.
