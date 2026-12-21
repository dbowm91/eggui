# Local Persistence and Conversation Model Roadmap

Status: M001 and M002 closed; corrective plan 003 closed (2026-12-20).
Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, ADR-0001.

## Purpose / owner

Own SQLite schema/migrations, conversation/message/version graph, run event journal, atomic commits, local FTS search and lifecycle of persistent drafts/organization metadata; files are separately owned by attachments.

## Invariants

One logical local data authority, stable IDs, immutable committed message versions, explicit terminal run outcomes, no silent data loss on edit/regeneration, WAL and bounded writes, restart recovery and consistent backups. Provider secrets are not in exported history. SQLite is not exposed directly to browser.

## State / dependencies

Foundation M001 and Persistence M001 are closed. Chat M002 branch semantics are now closed and define the immutable message paths used by search and export. Chat M004 adds migration `0006` for conversation instructions and a run snapshot. Integration M002 adds the following migration for the web-search opt-in and moves export format to version 2. Neither change is a new persistence milestone.

Memory M001 adds migration `0009` for scoped memory items, memory FTS/entities, project/conversation memory flags, run memory snapshots and export format 3. Memory M002 adds migration `0010` for derived summaries and extraction jobs. These are Memory-subsystem milestones implemented under this roadmap's migration, transaction, durability and portability rules; they do not renumber Persistence milestones. Memory M003 is expected to use the M001 conversation flag and add no migration.

## Milestones

- **M001 — SQLite conversation/branch/run persistence and recovery** (infrastructure; closed). Numbered v1 migration, typed APIs, checkpointing, replay cursor and killed-process recovery. See `plans/closure/persistence/001-status.md`.
- **M002 — Local search, titles, organization and exports** (capability; closed; hard: M001, Chat M001 and Chat M002). SQLite FTS5, deterministic initial titles with manual override, pin/folder/archive, bounded JSON export/import and draft preservation. See `plans/closure/persistence/002-status.md`. Consistent live backup and attachment export remain Local Ops/Attachments scope.
- **003 — SQLite connection and upgrade safety** (corrective; closed, 2026-12-20). Moves newer-schema refusal before any file-mutating pragma across initialize, backup, doctor and restore; makes every connection's pragmas explicit; adds bounded connection reuse; adds immutable-refusal, migration-atomicity and upgrade evidence. No migration; `SCHEMA_VERSION` stays 53. See [plan](../implementation/persistence/003-sqlite-connection-and-upgrade-safety.md) and [closure](../closure/persistence/003-status.md).

## User-visible exit / risks

Reload/restart retains chats; edit/retry alternatives remain navigable; search shows only local results and export can round-trip. Risks include SQLite FTS index repair, interrupted WAL backups, stream write amplification and schema migration irreversibility. Never use an unsafe file copy of a hot SQLite database as an accepted backup.
