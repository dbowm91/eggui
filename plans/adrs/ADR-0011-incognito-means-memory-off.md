# ADR-0011 — Incognito is memory-off on a saved chat; remove the ephemeral incognito workspace

Status: accepted (2026-11-08). Supersedes the ephemeral-incognito half of [ADR-0008](ADR-0008-owner-controlled-scoped-memory-and-incognito.md). This ADR does **not** authorize a no-save or zero-trace chat mode, OAuth, remote access, or any change to provider egress.

Related: [`plans/000-long-term-specification.md`](../000-long-term-specification.md), [`plans/001-terminology-and-domain-model.md`](../001-terminology-and-domain-model.md), [`plans/002-long-term-roadmap.md`](../002-long-term-roadmap.md), [`plans/subsystems/memory-roadmap.md`](../subsystems/memory-roadmap.md), [`plans/registry.md`](../registry.md), [`architecture/memory.md`](../../architecture/memory.md), [`architecture/chat-flow.md`](../../architecture/chat-flow.md), [`plans/implementation/memory/003-memory-off-and-incognito.md`](../implementation/memory/003-memory-off-and-incognito.md), [`plans/closure/memory/003-status.md`](../closure/memory/003-status.md).

## Context

ADR-0008 defined two privacy modes: a **memory-off saved chat** and a separate **ephemeral incognito chat**. Memory M003 implemented both. The ephemeral mode shipped as `crates/eggui-server/src/incognito.rs` with an in-process session registry, five `/api/v1/incognito/sessions` routes and a `#/incognito` web workspace that kept messages and its bearer-like session id only in component memory.

The owner clarified the intent: Incognito was meant to mean "memory off", not "ephemeral workspace". The implementation therefore carried two competing incognito surfaces with different capability sets. A saved chat with memory off kept tools, attachments, web search, deep research, search, export and the durable transcript; a text-only ephemeral workspace kept none of them. Both sent every prompt to the configured provider, so the ephemeral mode never delivered anonymity, and the product has no secure-erasure or zero-local-trace guarantee to offer.

## Decision

- Incognito is a per-conversation toggle in the chat header. It replaces the former "Use memory for this conversation" checkbox (and the separate header memory switch) with one **Incognito** button that exposes `aria-pressed`; no second memory control remains. The stored representation remains `conversations.memory_enabled = 0`.
- While Incognito is on, future runs perform no memory retrieval, inject no memory block, emit no memory sources, expose no `memory_search` tool, and schedule no automatic capture or summary job.
- Nothing else changes. All ordinary tools, attachments, web search, deep research, local search, export/import, the durable transcript, the sidebar entry and drafts keep working. The chat remains searchable and exportable. Re-enabling affects future runs only and does not learn from earlier turns.
- The separate ephemeral incognito workspace is removed: `crates/eggui-server/src/incognito.rs`, its five routes (`POST /api/v1/incognito/sessions`, `POST /api/v1/incognito/sessions/{id}/runs`, `GET /api/v1/incognito/sessions/{id}/events`, `POST /api/v1/incognito/sessions/{id}/cancel`, `DELETE /api/v1/incognito/sessions/{id}`), the `#/incognito` web route and workspace, the New-chat menu item and the command-palette entry.
- No-save chat is not replaced. There is no zero-trace chat mode after this change.

## Consequences

Positive: one clear privacy control instead of two competing incognito surfaces; the full capability set stays available while memory is off; the chat remains durable, searchable and exportable, so the privacy control no longer risks losing work; the stored flag, export format and run policy are unchanged; and the product no longer implies a no-local-trace guarantee it cannot prove.

Negative: EggUI no longer offers a zero-local-trace chat mode. That capability is explicitly given up, and an owner who wants no local transcript cannot get one from this product. Provider egress is unchanged and remains disclosed in the UI copy.

## Out of scope

No no-save or zero-trace mode, no local secure erasure, no OAuth or remote access, no change to provider egress, and no change to memory retrieval, extraction or summary policy beyond the per-conversation switch. Reintroducing an ephemeral workspace requires a new ADR and a privacy review.
