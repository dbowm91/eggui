# EggUI Active Planning Registry

Status: planning bootstrap. Target repo `dbowm91/eggui` was **empty before planning** (2026-11-03); no implementation or tests exist. No milestone is closed. This registry is status authority; update together with implementation and closure records.

Canonical direction: [spec](000-long-term-specification.md) · [terms](001-terminology-and-domain-model.md) · [roadmap](002-long-term-roadmap.md) · [process](003-planning-process.md). Architecture: [ADR-0001](adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md).

## Subsystem roadmaps

| Subsystem | Roadmap | Current state |
|---|---|---|
| Foundation | [foundation](subsystems/foundation-roadmap.md) | M001 ready |
| Provider connectivity | [provider](subsystems/provider-roadmap.md) | M001 blocked |
| Persistence | [persistence](subsystems/persistence-roadmap.md) | M001 blocked; M002 blocked |
| Chat UX | [chat](subsystems/chat-roadmap.md) | M001/M002 blocked |
| Attachments | [attachments](subsystems/attachments-roadmap.md) | M001 blocked |
| Optional integration | [integration](subsystems/integration-roadmap.md) | M001 blocked |
| Local operations | [local ops](subsystems/local-ops-roadmap.md) | M001 blocked |

## Dependency-ready implementation plans

| Plan | Class | Dependencies |
|---|---|---|
| [Foundation M001](implementation/foundation/001-rust-svelte-shell-and-http-qualification.md) | Infrastructure | None; empty repo bootstrap |

## Blocked plans and specific blockers

| Plan | Primary class | Dependency classification / blocker |
|---|---|---|
| [Provider M001](implementation/provider/001-model-discovery-and-streaming.md) | Capability | **Hard:** Foundation M001; **interface:** Persistence M001 event DTO |
| [Persistence M001](implementation/persistence/001-conversation-run-store-and-recovery.md) | Infrastructure | **Hard:** Foundation M001 |
| [Chat M001](implementation/chat/001-core-streaming-chat-interface.md) | Capability | **Hard:** Foundation, Provider and Persistence M001 |
| [Chat M002](implementation/chat/002-rich-chat-branching-and-composer.md) | Capability | **Hard:** Chat M001 and Persistence M001 |
| [Persistence M002](implementation/persistence/002-search-organization-and-data-portability.md) | Capability | **Hard:** Persistence M001 and Chat M001 |
| [Attachments M001](implementation/attachments/001-bounded-uploads-and-images.md) | Capability | **Hard:** Chat M001 and Persistence M001; **interface:** Provider M001 |
| [Integration M001](implementation/integration/001-eggsearch-web-evidence.md) | Capability | **Hard:** Chat M001 and Provider M001; **interface:** Persistence M001 |
| [Local Ops M001](implementation/local-ops/001-local-install-and-backups.md) | Capability | **Hard:** Foundation M001, Persistence M001 and Chat M001 |

## Active, closing, closed and future

Active: none. Closing: none. Closed: none. Future only (not executable without new planning): generic MCP tools, complex RAG, voice, multi-model comparison, remote/LAN auth.

**Handoff:** implement Foundation M001 first. A plan may be prototyped before its hard deps close, but MUST NOT be marked ready or shipped until the dependency and verification gates are satisfied. Every closure must add a `closure/<subsystem>/NNN-status.md` record and promote newly unblocked plans here.
