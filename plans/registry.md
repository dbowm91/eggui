# EggUI Active Planning Registry

Status: Memory M001–M003 are closed under ADR-0008 at implementation commit `293ec07`. Chat M003 through M005 are closed. Provider M003 and Integration M001–M006 are closed; Integration M006 is closed with known limits. Integration M007 is active under ADR-0007. Integration M008 exhaustive mode is not authorized. Provider M002 remains conditionally closed pending a live OpenCode Go smoke. Earlier milestones are closed.

Canonical direction: [spec](000-long-term-specification.md) · [terms](001-terminology-and-domain-model.md) · [roadmap](002-long-term-roadmap.md) · [process](003-planning-process.md). Architecture: [ADR-0001](adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0002](adrs/ADR-0002-narrow-eggsearch-tool-loop.md), [ADR-0003](adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md), [ADR-0004](adrs/ADR-0004-web-search-default-on.md), [ADR-0005](adrs/ADR-0005-expanded-search-budget-and-deep-research.md), [ADR-0006](adrs/ADR-0006-perspective-fanout-and-evidence-cards-for-deep-research.md), [ADR-0007](adrs/ADR-0007-academic-deep-research-pdf-reports.md), [ADR-0008](adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md).

## Subsystem roadmaps

| Subsystem | Roadmap | Current state |
|---|---|---|
| Foundation | [foundation](subsystems/foundation-roadmap.md) | M001 closed |
| Provider connectivity | [provider](subsystems/provider-roadmap.md) | M001 closed; M002 conditionally closed; M003 closed |
| Persistence | [persistence](subsystems/persistence-roadmap.md) | M001 and M002 closed |
| Chat UX | [chat](subsystems/chat-roadmap.md) | M001–M005 closed |
| Attachments | [attachments](subsystems/attachments-roadmap.md) | M001 closed |
| Optional integration | [integration](subsystems/integration-roadmap.md) | M001–M006 closed; M006 with known limits; M007 active |
| Memory and privacy | [memory](subsystems/memory-roadmap.md) | M001 ready; M002 and M003 blocked on M001 |
| Local operations | [local ops](subsystems/local-ops-roadmap.md) | M001 closed |
| Memory and privacy | [memory](subsystems/memory-roadmap.md) | M001–M003 closed; M004 not authorized |

## Active implementation plans

| Plan | Status |
|---|---|
| [Integration M007](implementation/integration/007-academic-deep-research-reports.md) | Active; implementation and verification complete; commit/closure pending. |

## Blocked implementation plans

| Plan | Blocked by |
|---|---|
| [Memory M002](implementation/memory/002-automatic-memory-and-project-policy.md) | Hard: Memory M001. |
| [Memory M003](implementation/memory/003-memory-off-and-incognito.md) | Hard: Memory M001. Interface: M002 extraction/summary skip contract. |

## Ready implementation plans

| Plan | Status |
|---|---|
| [Memory M001](implementation/memory/001-scoped-memory-foundation.md) | Ready; operational dependency on Integration M007 commit/closure to avoid overlapping store/server work. |

M008 exhaustive mode remains gated on the M006 closure limits. Memory M004/semantic retrieval is not authorized; M002 must produce lexical-retrieval evaluation evidence before any new ADR.

## Closed

| Plan | Closure evidence |
|---|---|
| [Memory M003](implementation/memory/003-memory-off-and-incognito.md) | [closure record](closure/memory/003-status.md) |
| [Memory M002](implementation/memory/002-automatic-memory-and-project-policy.md) | [closure record](closure/memory/002-status.md) |
| [Memory M001](implementation/memory/001-scoped-memory-foundation.md) | [closure record](closure/memory/001-status.md) |
| [Provider M003](implementation/provider/003-chat-completions-tool-calls.md) | [closure record](closure/provider/003-status.md) |
| [Chat M004](implementation/chat/004-conversation-instructions.md) | [closure record](closure/chat/004-status.md) |
| [Integration M006](implementation/integration/006-perspective-fanout-deep-research.md) | [closure record](closure/integration/006-status.md); closed with known limits |
| [Integration M005](implementation/integration/005-deep-research-and-tool-picker.md) | [closure record](closure/integration/005-status.md) |
| [Integration M004](implementation/integration/004-web-search-default-on.md) | [closure record](closure/integration/004-status.md) |
| [Integration M003](implementation/integration/003-ready-websearch-hardening.md) | [closure record](closure/integration/003-status.md) |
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

Future only (not executable without new planning): generic MCP tools, arbitrary search backends, complex document RAG, optional semantic/embedding or graph memory beyond the lexical Memory M001–M003 line, voice, multi-model comparison, remote/LAN auth. ADR-0002 authorizes the two model-callable Eggsearch functions; ADR-0004 makes model web search default-on with a global opt-out; ADR-0005 raises the finite standard budget and adds the explicit server-orchestrated deep-research profile; ADR-0006 replaces its single-call deep pass with bounded model-planned fanout and card-only context; ADR-0007 adds academic report prompts, a verification pass, and local PDF delivery; ADR-0008 authorizes owner-controlled global/project memory, bounded lexical retrieval, background extraction policy and a true ephemeral incognito boundary, but not external memory services or mandatory embeddings. The explicit M001 search panel remains.

**Handoff:** Memory M001–M003 are closed at `293ec07`; Memory M004/semantic retrieval requires a new ADR and evidence of a material lexical recall gap. Integration M006 is closed with known limits under ADR-0006; see `plans/closure/integration/006-status.md`. Integration M007 is active under ADR-0007 for academic PDF reports and verified delivery. Integration M008 exhaustive mode is not authorized until planner validity, full-preparation latency, and citation breadth improve. Integration M005 is committed at `a0699aa`; M006 implementation is committed at `449faf4`. Chat M005 is closed; no chat implementation plan is currently ready. Chat M004, Provider M003, and Integration M001–M006 are closed; see closure records above. Arbitrary MCP/search-backend interoperability requires a new plan and ADR. The live OpenCode Go smoke for Provider M002 is still outstanding and is recorded in `docs/local-operations.md`; it does not gate closed milestones and must not put a key in the repository. Linux x86_64, Linux aarch64 and macOS arm64 passed native release/package qualification in [workflow run 41692343329](https://github.com/dbowm91/eggui/actions/runs/41692343329). Windows remains unsupported and unclaimed.
