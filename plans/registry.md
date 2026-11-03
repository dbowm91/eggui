# EggUI Active Planning Registry

Status: all currently authorized implementation plans are closed with recorded verification evidence.

Canonical direction: [spec](000-long-term-specification.md) · [terms](001-terminology-and-domain-model.md) · [roadmap](002-long-term-roadmap.md) · [process](003-planning-process.md). Architecture: [ADR-0001](adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md).

## Subsystem roadmaps

| Subsystem | Roadmap | Current state |
|---|---|---|
| Foundation | [foundation](subsystems/foundation-roadmap.md) | M001 closed |
| Provider connectivity | [provider](subsystems/provider-roadmap.md) | M001 closed |
| Persistence | [persistence](subsystems/persistence-roadmap.md) | M001 and M002 closed |
| Chat UX | [chat](subsystems/chat-roadmap.md) | M001 and M002 closed |
| Attachments | [attachments](subsystems/attachments-roadmap.md) | M001 closed |
| Optional integration | [integration](subsystems/integration-roadmap.md) | M001 closed |
| Local operations | [local ops](subsystems/local-ops-roadmap.md) | M001 closed |

## Active implementation plans

None.

## Ready implementation plans

| Plan | Primary class | Dependencies satisfied / interfaces |
|---|---|---|
| None | — | All currently executable milestones are closed |

## Closed

| Plan | Closure evidence |
|---|---|
| [Foundation M001](implementation/foundation/001-rust-svelte-shell-and-http-qualification.md) | [closure record](closure/foundation/001-status.md) |
| [Provider M001](implementation/provider/001-model-discovery-and-streaming.md) | [closure record](closure/provider/001-status.md) |
| [Persistence M001](implementation/persistence/001-conversation-run-store-and-recovery.md) | [closure record](closure/persistence/001-status.md) |
| [Chat M001](implementation/chat/001-core-streaming-chat-interface.md) | [closure record](closure/chat/001-status.md) |
| [Chat M002](implementation/chat/002-rich-chat-branching-and-composer.md) | [closure record](closure/chat/002-status.md) |
| [Persistence M002](implementation/persistence/002-search-organization-and-data-portability.md) | [closure record](closure/persistence/002-status.md) |
| [Attachments M001](implementation/attachments/001-bounded-uploads-and-images.md) | [closure record](closure/attachments/001-status.md) |
| [Integration M001](implementation/integration/001-eggsearch-web-evidence.md) | [closure record](closure/integration/001-status.md) |
| [Local Ops M001](implementation/local-ops/001-local-install-and-backups.md) | [closure record](closure/local-ops/001-status.md) |

Future only (not executable without new planning): generic MCP tools, complex RAG, voice, multi-model comparison, remote/LAN auth.

**Handoff:** No active implementation plan remains. Linux x86_64, Linux aarch64 and macOS arm64 passed native release/package qualification in [workflow run 41692343329](https://github.com/dbowm91/eggui/actions/runs/41692343329). Windows remains unsupported and unclaimed.
