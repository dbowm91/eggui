# Local Persistence and Conversation Model Roadmap

Status: proposed; M001 blocked on Foundation M001; M002 blocked on Chat M001.
Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, ADR-0001.

## Purpose / owner

Own SQLite schema/migrations, conversation/message/version graph, run event journal, atomic commits, local FTS search and lifecycle of persistent drafts/organization metadata; files are separately owned by attachments.

## Invariants

One logical local data authority, stable IDs, immutable committed message versions, explicit terminal run outcomes, no silent data loss on edit/regeneration, WAL and bounded writes, restart recovery and consistent backups. Provider secrets are not in exported history. SQLite is not exposed directly to browser.

## State / dependencies

No existing schema. M001 hard-depends on Foundation M001 for configuration/runtime. Its typed schema and DTOs are an interface dependency for Provider M001 and Chat M001.

## Milestones

- **M001 — SQLite conversation/branch/run persistence and recovery** (infrastructure; blocked until Foundation M001). Own migrations and typed CRUD; run checkpointing, replay cursor and post-crash interruption state; browser-facing read/update routes.
- **M002 — Local search, titles, organization and exports** (capability; hard: M001 and Chat M001). SQLite FTS5, title generation opt-in with manual override, pin/folder/archive, bounded JSON/Markdown export/import, backup transaction contract and draft preservation.

## User-visible exit / risks

Reload/restart retains chats; edit/retry alternatives remain navigable; search shows only local results and export can round-trip. Risks include SQLite FTS index repair, interrupted WAL backups, stream write amplification and schema migration irreversibility. Never use an unsafe file copy of a hot SQLite database as an accepted backup.
