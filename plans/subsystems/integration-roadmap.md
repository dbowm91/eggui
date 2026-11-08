# Optional Eggsearch Integrations Roadmap

Status: M001–M007 closed; M006 and M007 with known limits; M008 gated.
Refs: `plans/000-long-term-specification.md`, `plans/002-long-term-roadmap.md`, ADR-0001, ADR-0002, ADR-0004, ADR-0005, ADR-0006, ADR-0007.

## Purpose and boundaries

Own optional search/MCP/tool integrations; preserve independently usable core chat and constrain external context. Eggpool provider adapter belongs to Provider, not a second model runner here. Eggsearch remains an independent deterministic search engine, not a durable RAG database.

## Milestones

- **M001 — Eggsearch-powered web retrieval and citations** (closed; hard: Chat M001 and Provider M001; interface: Persistence M001 for evidence references). Explicit search action, bounded fetch, persisted run provenance, trust-marked context, citation resolution, and optional failure handling are implemented. Verification: `plans/closure/integration/001-status.md`.
- **M002 — Model-invoked Eggsearch** (closed; hard: Provider M003; interface: Chat M004 instructions message). ADR-0002 authorizes the loop for `web_search` and `web_fetch` only; M004/ADR-0004 supersede its default-off clause. See `plans/closure/integration/002-status.md`.
- **M003 — Ready-to-use Eggsearch web search** (closed; hard: Integration M001/M002, Provider M003, Chat M004). Default loopback discovery, live capability status, Eggsearch 0.4.4 response normalization, clean tool context, URL/round hardening, and real-shape fixture coverage. Verification: `plans/closure/integration/003-status.md`.
- **M004 — Web search on by default** (closed; hard: Integration M001–M003). New/existing conversations default on, persisted global Settings opt-out, live-probe gating, and composer/Instructions controls. Verification: `plans/closure/integration/004-status.md`; ADR-0004.
- **M005 — Expanded search and deep research** (closed; hard: Integration M001–M004, Chat M005). Standard search rises to 4 searches/6 fetches/8 rounds with richer cards; an explicit, user-invoked deep-research profile executes Eggsearch `research_search` + `batch_fetch` over up to 24 cards and 8 focused reads, emits validation coverage, and uses an 8/12/12 model follow-up budget. The composer gains a `+`/`@` tools registry with Deep research default and attachments as a listed tool. Verification: `plans/closure/integration/005-status.md`; ADR-0005.
- **M006 — Perspective fanout and evidence cards** (closed with known limits; hard: Integration M001–M005, Chat M005, committed M005 baseline at `a0699aa`, ADR-0006). Replace the single deep-research call with one bounded model-planned set of 4–6 perspective queries, concurrent searches, a metadata-aware merge/rank, 16 focused reads plus up to four gap-fill reads, and 24–32 deterministic evidence cards. Discovery may exceed 24 sources; only fetched cards enter the provider context. No schema migration, new provider tool, or model-agent fanout. Verification: `plans/closure/integration/006-status.md`; ADR-0006 accepted. Known limits: planner validity 18/20, full-prep p95 23.8s, median 13 unique cited sources.
- **M007 — Academic deep-research reports and verified PDF delivery** (closed with known limits; implementation commit `c3fd708`; hard: Integration M006, ADR-0007; closure: `plans/closure/integration/007-status.md`). Deep runs use an academic paper prompt, six perspectives, 24 initial plus up to eight gap reads (32 total), 32–48 cards, a 16/24/20 model budget, and a post-draft verification pass. The server builds an academic reference list, renders a local PDF, stores it as an attachment, and the chat shows a PDF download card instead of the inline report. Standard web-search citations remain unchanged. Verification: `plans/implementation/integration/007-academic-deep-research-reports.md`.
- **Later, not implementation-authorized**: M008 six-to-eight-worker exhaustive mode (gated on the M006 closure limits), generic MCP tool execution, arbitrary search backends, model-discovered tool schemas, crawlers, and any tool beyond the server-owned `web_search`, `web_fetch`, `research_search`, and `batch_fetch` allowlist.

## Invariants and risks

External content is untrusted; URL retrieval must reuse Eggsearch SSRF controls, not raw unrestricted Eggfetch. Bound result counts, source bytes and model context inclusion. Never execute a tool call that is only model-written prose. ADR-0002/ADR-0005 allow only the server-owned Eggsearch functions and finite standard/deep profiles. Never leak provider secrets via tool results.

## Exit

Optional search provides traceable citations, is disableable, and does not prevent offline app startup, direct chat or restart.

M001 closes the explicit-search exit. M002, once closed, adds the opt-in model loop without making Eggsearch mandatory. Generic MCP tool execution remains a separately planned future capability.
