# Integration Milestone 005 — Deep research and composer tools

Status: **closed** — see [closure record](../../closure/integration/005-status.md)

Source roadmap: `plans/subsystems/integration-roadmap.md`

ADRs: `plans/adrs/ADR-0002-narrow-eggsearch-tool-loop.md`, `plans/adrs/ADR-0005-expanded-search-budget-and-deep-research.md`

Predecessors: Integration M001–M004, Provider M003, Chat M005.

Repository baseline: `5971bf7`.

## 1. Objective

Reduce avoidable search-budget exhaustion, add a user-invoked deep-research path with broad source coverage and factuality signals, and replace the standalone paperclip with a tools picker available from `+` and `@`.

## 2. Required changes

- Raise the standard model-search loop to four searches, six fetches, eight provider rounds, eight result cards, and two excerpts per search.
- Require a live Eggsearch probe before advertising tools; keep provider-facing tools limited to `web_search` and `web_fetch`.
- Add a server-owned deep-research pipeline using Eggsearch `research_search` and `batch_fetch`: up to 24 cards, eight fetched sources, two per domain, focused extracts capped at 6,000 characters each.
- Persist all deep sources and fetched extracts as run evidence; add a bounded system brief with coverage, independent-domain support, conflicts, gaps, and a validation protocol.
- Apply the extended deep budget of eight searches, twelve fetches, and twelve provider rounds.
- Parse `@deepresearch` from user text and accept a typed `tool` part on new and edited user messages. Store selection structurally so visible text, auto-titles, and provider prompts stay clean.
- Add a data-driven composer tool registry. `+` opens the list; `@` opens a filtered list as the user types. Deep research is the default tool; attachments move into the list as `Attach files`.
- Support keyboard selection, disabled reasons, and mobile-safe popup layout.
- Add unit and browser coverage for standard/deep budgets, structured tool parts, tool availability, the `+` list, `@` filtering, real Eggsearch-shaped fixture research calls, and evidence persistence.

## 3. Tests and acceptance

- Rust adapters parse research groups, claims, gaps, conflicts, suggested fetch targets, and focused batch extracts without leaking frame markers.
- A run can execute four standard searches; a fifth returns a bounded budget error and the model can still answer.
- A `@deepresearch` run emits planning/read/verify activity, stores multi-source evidence, includes a validation brief, and strips the marker from titles, display text, and provider user content.
- Deep research requires `research_search` and `batch_fetch` in the live Eggsearch tool list; an older server leaves the tool disabled and does not fail ordinary chat.
- `+` lists Deep research and Attach files; typing `@dee` filters to Deep research; Enter inserts the mention.
- Attach-file upload remains functional through the hidden file input and appears in the tools list.
- Full fmt, clippy, Rust, web check/unit/build, and Playwright gates; live deep smoke against real Eggsearch 0.4.4.

## 4. Out of scope

Generic MCP execution, arbitrary tool servers, model-selected deep research, autonomous crawling, provider-native tools, task continuation after restart, PDF/OCR changes, and automated truth guarantees.
