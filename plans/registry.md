# EggUI Active Planning Registry

Status: Memory M001–M003 are closed under ADR-0008 at implementation commit `293ec07`; ADR-0011 supersedes the ephemeral-incognito half, so Incognito is the per-conversation memory-off state on a saved chat and the separate ephemeral workspace and its five API routes are removed (2026-11-08). Chat M003 through M005 are closed. Provider M003 and Integration M001–M006 are closed; Integration M006 is closed with known limits. Integration M007 is closed with known limits at implementation commit `c3fd708` under ADR-0007; see its closure record. ADR-0009 authorizes Integration M009–M011, which are closed and recorded in their closure records. Integration M008 exhaustive mode remains gated and is not authorized. Provider M002 remains conditionally closed pending a live OpenCode Go smoke. ADR-0010 is accepted; In-chat UI M001–M004 are closed with known limits and recorded in their closure records; live chart, query-chart, native-widget, and plugin-tool/widget smokes passed on 2026-11-08. In-chat UI M005–M007 are closed with known limits at implementation commit `859fe47` (2026-11-09), closing the owner-requested implementation review. [ADR-0012](adrs/ADR-0012-project-identity-and-project-instructions.md) is accepted for project identity and project instructions; Chat M006 and Chat M007 are closed at implementation commit `41deeb3`, and Chat M008 — the owner-requested sidebar density and project home changes — is closed at `ea69ca1`; all three are recorded in their closure records. Earlier milestones are closed.

Canonical direction: [spec](000-long-term-specification.md) · [terms](001-terminology-and-domain-model.md) · [roadmap](002-long-term-roadmap.md) · [process](003-planning-process.md). Architecture: [ADR-0001](adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0002](adrs/ADR-0002-narrow-eggsearch-tool-loop.md), [ADR-0003](adrs/ADR-0003-frontend-design-system-and-accessible-primitives.md), [ADR-0004](adrs/ADR-0004-web-search-default-on.md), [ADR-0005](adrs/ADR-0005-expanded-search-budget-and-deep-research.md), [ADR-0006](adrs/ADR-0006-perspective-fanout-and-evidence-cards-for-deep-research.md), [ADR-0007](adrs/ADR-0007-academic-deep-research-pdf-reports.md), [ADR-0008](adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md), [ADR-0009](adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md), [ADR-0010](adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md), [ADR-0011](adrs/ADR-0011-incognito-means-memory-off.md), [ADR-0012](adrs/ADR-0012-project-identity-and-project-instructions.md).

## Subsystem roadmaps

| Subsystem | Roadmap | Current state |
|---|---|---|
| Foundation | [foundation](subsystems/foundation-roadmap.md) | M001 closed |
| Provider connectivity | [provider](subsystems/provider-roadmap.md) | M001 closed; M002 conditionally closed; M003 closed |
| Persistence | [persistence](subsystems/persistence-roadmap.md) | M001 and M002 closed |
| Chat UX | [chat](subsystems/chat-roadmap.md) | M001–M008 closed; M006/M007 at `41deeb3`, M008 at `ea69ca1` |
| Attachments | [attachments](subsystems/attachments-roadmap.md) | M001 closed |
| Optional integration | [integration](subsystems/integration-roadmap.md) | M001–M011 closed; M006 and M007 with known limits; M008 gated |
| In-chat UI | [in-chat UI](subsystems/in-chat-ui-roadmap.md) | M001–M007 closed; M005–M007 at `859fe47`; live chart/query/widget/plugin smokes passed |
| Local operations | [local ops](subsystems/local-ops-roadmap.md) | M001 closed |
| Memory and privacy | [memory](subsystems/memory-roadmap.md) | M001–M003 closed; M004 not authorized |

## Active implementation plans

None.

## Blocked implementation plans

None.

Integration M008 exhaustive mode remains gated on the In-chat UI M006 closure limits; it is not an implementation plan.

## Ready implementation plans

None.

Memory M004/semantic retrieval is not authorized; M002 must produce lexical-retrieval evaluation evidence before any new ADR.

## Closed

| Plan | Closure evidence |
|---|---|
| [Chat M008](implementation/chat/008-sidebar-density-and-project-home.md) | [closure record](closure/chat/008-status.md); closed at `ea69ca1` |
| [Chat M007](implementation/chat/007-projects-as-first-class-workspaces.md) | [closure record](closure/chat/007-status.md); closed at `41deeb3` |
| [Chat M006](implementation/chat/006-sidebar-navigation-shell.md) | [closure record](closure/chat/006-status.md); closed at `41deeb3` |
| [In-chat UI M007](implementation/ui/007-widget-data-feedback.md) | [closure record](closure/ui/007-status.md); closed with known limits at `859fe47` |
| [In-chat UI M006](implementation/ui/006-widget-host-lifecycle.md) | [closure record](closure/ui/006-status.md); closed with known limits at `859fe47` |
| [In-chat UI M005](implementation/ui/005-widget-surface-polish.md) | [closure record](closure/ui/005-status.md); closed with known limits at `859fe47` |
| [In-chat UI M004](implementation/ui/004-mcp-apps-host.md) | [closure record](closure/ui/004-status.md); closed with known limits |
| [In-chat UI M003](implementation/ui/003-tabular-data-and-snapshots.md) | [closure record](closure/ui/003-status.md); closed with known limits |
| [In-chat UI M002](implementation/ui/002-native-widget-catalog.md) | [closure record](closure/ui/002-status.md); closed with known limits |
| [In-chat UI M001](implementation/ui/001-chart-surface.md) | [closure record](closure/ui/001-status.md); closed with known limits |
| [Integration M011](implementation/integration/011-parallel-thorough-research-and-controls.md) | [closure record](closure/integration/011-status.md); closed with known limits |
| [Integration M010](implementation/integration/010-web-search-subagent-and-evidence-bundles.md) | [closure record](closure/integration/010-status.md); closed with known limits |
| [Integration M009](implementation/integration/009-adaptive-web-search-budgets.md) | [closure record](closure/integration/009-status.md); closed with known limits |
| [Integration M007](implementation/integration/007-academic-deep-research-reports.md) | [closure record](closure/integration/007-status.md); closed with known limits |
| [Memory M003](implementation/memory/003-memory-off-and-incognito.md) | [closure record](closure/memory/003-status.md); the saved-chat memory-off half shipped, the ephemeral-incognito half was superseded by [ADR-0011](adrs/ADR-0011-incognito-means-memory-off.md) |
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

Future only (not executable without new planning): remote or stdio MCP plugins, a general code-execution provider, arbitrary search backends, complex document RAG, optional semantic/embedding or graph memory beyond the lexical Memory M001–M003 line, voice, multi-model comparison, chat-level icons, per-project model/tool defaults, project sharing, conversation-list pagination, remote/LAN auth. ADR-0002 originally authorized two model-callable Eggsearch functions; ADR-0004 makes model web search default-on with a global opt-out; ADR-0005 adds the explicit server-orchestrated deep-research profile; ADR-0006 replaces its single-call deep pass with bounded model-planned fanout and card-only context; ADR-0007 adds academic report prompts, a verification pass, and local PDF delivery; ADR-0008 authorizes owner-controlled global/project memory, bounded lexical retrieval, background extraction policy and a per-conversation memory-off control, but not external memory services or mandatory embeddings; ADR-0011 supersedes ADR-0008's ephemeral-incognito half, so Incognito now names that per-conversation memory-off state and no zero-trace chat mode exists; ADR-0012 authorizes project identity (pin, icon, color) and project instructions with a per-run snapshot, schema 15, and export format 6, but not chat-level icons, per-project model/tool defaults, project sharing, project attachments, or automatic instruction rewriting. ADR-0009 amends ADR-0002 for regular web search with three provider-facing functions (`web_search`, `web_fetch`, `research`), adaptive Standard/Thorough budgets, deterministic package/code/reference resolvers, filtered evidence, and a bounded search worker. The M009–M011 line is delivered: adaptive budgets, filtered results, the worker and evidence bundles, and parallel Thorough research with Settings controls. ADR-0009 does not authorize generic MCP, arbitrary tools, repository cloning, code execution, local workspace access, or deep-research changes. ADR-0010 authorizes the loopback in-chat chart/widget/MCP Apps surface; In-chat UI M001–M007 are delivered; live chart, query-chart, native-widget, and plugin-tool/widget smokes passed on the restarted server. It does not authorize a marketplace, remote/stdio plugins, OAuth, or general code execution. The explicit M001 search panel remains.

**Handoff:** Chat M006 and Chat M007 are closed at `41deeb3` under ADR-0012, and Chat M008 is closed at `ea69ca1`; see `plans/closure/chat/006-status.md`, `007-status.md`, and `008-status.md`. No implementation plan is ready. In-chat UI M005–M007 are closed with known limits at implementation commit `859fe47`. Chat M005 and In-chat UI M001–M007 are closed; live chart, query-chart, native-widget, and plugin-tool/widget smokes passed on 2026-11-08; Firefox/Safari and the CPU-loop watchdog remain the limits. Memory M001–M003 are closed at `293ec07`; [ADR-0011](adrs/ADR-0011-incognito-means-memory-off.md) supersedes the ephemeral-incognito half, and Memory M004/semantic retrieval requires a new ADR and evidence of a material lexical recall gap. Integration M006 is closed with known limits under ADR-0006; see `plans/closure/integration/006-status.md`. Integration M007 is closed with known limits at `c3fd708` under ADR-0007 for academic PDF reports, verified delivery, and ten live PDF smokes; see `plans/closure/integration/007-status.md`. Integration M009–M011 are closed under ADR-0009 for adaptive Standard/Thorough budgets, deterministic filtering and resolvers, a bounded `research` worker with evidence bundles, and parallel per-aspect workers with Settings controls; see `plans/closure/integration/009-status.md`, `010-status.md`, and `011-status.md`. Live verification passed after restart: the server reported schema 14 (after the In-chat UI migration), the new settings keys, and a live `review our cargo-cleanme github project` run that resolved `dbowm91/cargo-cleanme` from crates.io, escalated to Thorough, ran four parallel workers, and completed with four cited bundles and visible gaps. Integration M008 exhaustive mode is not authorized until planner validity, full-preparation latency, and citation breadth improve. Integration M005 is committed at `a0699aa`; M006 implementation is committed at `449faf4`. Chat M004, Provider M003, and Integration M001–M007 are closed; see closure records above. Arbitrary MCP/search-backend interoperability requires a new plan and ADR. Chat M006 and Chat M007 are closed; no implementation plan is ready. ADR-0012 settles project identity and project instructions, not chat icons, per-project defaults, sharing, or pagination. The live OpenCode Go smoke for Provider M002 is still outstanding and is recorded in `docs/local-operations.md`; it does not gate closed milestones and must not put a key in the repository. Linux x86_64, Linux aarch64 and macOS arm64 passed native release/package qualification in [workflow run 41692343329](https://github.com/dbowm91/eggui/actions/runs/41692343329). Windows remains unsupported and unclaimed.
