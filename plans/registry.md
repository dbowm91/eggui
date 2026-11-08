# EggUI Active Planning Registry

Status: Chat M003 through M005 are closed. Provider M003 and Integration M002 are closed. Provider M002 remains conditionally closed pending a live OpenCode Go smoke. Earlier milestones are closed. ADR-0004 is accepted; In-chat UI M001 is ready and M002–M004 are blocked on it.

Canonical direction: [spec](000-long-term-specification.md) · [terms](001-terminology-and-domain-model.md) · [roadmap](002-long-term-roadmap.md) · [process](003-planning-process.md). Architecture: [ADR-0001](adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0002](adrs/ADR-0002-narrow-eggsearch-tool-loop.md), [ADR-0003](adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md), [ADR-0004](adrs/ADR-0004-in-chat-charts-widgets-and-plugins.md).

## Subsystem roadmaps

| Subsystem | Roadmap | Current state |
|---|---|---|
| Foundation | [foundation](subsystems/foundation-roadmap.md) | M001 closed |
| Provider connectivity | [provider](subsystems/provider-roadmap.md) | M001 closed; M002 conditionally closed; M003 closed |
| Persistence | [persistence](subsystems/persistence-roadmap.md) | M001 and M002 closed |
| Chat UX | [chat](subsystems/chat-roadmap.md) | M001–M005 closed |
| Attachments | [attachments](subsystems/attachments-roadmap.md) | M001 closed |
| Optional integration | [integration](subsystems/integration-roadmap.md) | M001 closed; M002 closed |
| In-chat UI | [in-chat UI](subsystems/in-chat-ui-roadmap.md) | M001 ready; M002–M004 blocked on M001 |
| Local operations | [local ops](subsystems/local-ops-roadmap.md) | M001 closed |

## Active implementation plans

None.

## Blocked implementation plans

| Plan | Blocker |
|---|---|
| [In-chat UI M002](implementation/ui/002-native-widget-catalog.md) | In-chat UI M001 must close and freeze the segment/chart contract |
| [In-chat UI M003](implementation/ui/003-tabular-data-and-snapshots.md) | In-chat UI M001 must close and freeze the chart descriptor |
| [In-chat UI M004](implementation/ui/004-mcp-apps-host.md) | In-chat UI M001 must close; ADR-0004 is accepted |

## Ready implementation plans

| Plan | Primary class | Notes |
|---|---|---|
| [In-chat UI M001](implementation/ui/001-chart-surface.md) | capability | Chart fence, native renderer, `model_ui`, a11y; no new runtime |

## Closed

| Plan | Closure evidence |
|---|---|
| [Provider M003](implementation/provider/003-chat-completions-tool-calls.md) | [closure record](closure/provider/003-status.md) |
| [Chat M004](implementation/chat/004-conversation-instructions.md) | [closure record](closure/chat/004-status.md) |
| [Integration M002](implementation/integration/002-model-invoked-eggsearch.md) | [closure record](closure/integration/002-status.md) |
| [Foundation M001](implementation/foundation/001-rust-svelte-shell-and-http-qualification.md) | [closure record](closure/foundation/001-status.md) |
| [Provider M001](implementation/provider/001-model-discovery-and-streaming.md) | [closure record](closure/provider/001-status.md) |
| [Persistence M001](implementation/persistence/001-conversation-run-store-and-recovery.md) | [closure record](closure/persistence/001-status.md) |
| [Chat M001](implementation/chat/001-core-streaming-chat-interface.md) | [closure record](closure/chat/001-status.md) |
| [Chat M002](implementation/chat/002-rich-chat-branching-and-composer.md) | [closure record](closure/chat/002-status.md) |
| [Persistence M002](implementation/persistence/002-search-organization-and-data-portability.md) | [closure record](closure/persistence/002-status.md) |
| [Attachments M001](implementation/attachments/001-bounded-uploads-and-images.md) | [closure record](closure/attachments/001-status.md) |
| [Integration M001](implementation/integration/001-eggsearch-web-evidence.md) | [closure record](closure/integration/001-status.md) |
| [Local Ops M001](implementation/local-ops/001-local-install-and-backups.md) | [closure record](closure/local-ops/001-status.md) |
| [Provider M002](implementation/provider/002-opencode-go-chat-completions.md) | [closure record](closure/provider/002-status.md) — conditionally closed; live Go smoke not run |
| [Chat M005](implementation/chat/005-modern-workspace-overhaul.md) | [closure record](closure/chat/005-status.md) |
| [Chat M003](implementation/chat/003-chat-first-workspace.md) | [closure record](closure/chat/003-status.md) |

Future only (not executable without new planning): remote or stdio MCP plugins, a general code-execution provider, complex RAG, voice, multi-model comparison, remote/LAN auth. ADR-0002 authorizes only the two-function Eggsearch loop in Integration M002. The explicit M001 search panel remains. ADR-0004 authorizes the loopback in-chat chart/widget/MCP Apps surface; In-chat UI M001 is ready and the later milestones are blocked on it.

**Handoff:** In-chat UI M001 is the only ready implementation plan. Chat M005 is closed; no other chat implementation plan is ready. Chat M004, Provider M003, and Integration M002 are closed; see closure records above. The live OpenCode Go smoke for Provider M002 is still outstanding and is recorded in `docs/local-operations.md`; it does not gate closed milestones and must not put a key in the repository. Linux x86_64, Linux aarch64 and macOS arm64 passed native release/package qualification in [workflow run 41692343329](https://github.com/dbowm91/eggui/actions/runs/41692343329). Windows remains unsupported and unclaimed.
