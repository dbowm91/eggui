# In-chat UI Roadmap

Status: M001–M004 closed with known limits (2026-11-08). No further milestone in this subsystem is authorized. Closure records: [M001](../closure/ui/001-status.md), [M002](../closure/ui/002-status.md), [M003](../closure/ui/003-status.md), [M004](../closure/ui/004-status.md).

Refs: [`plans/000-long-term-specification.md`](../000-long-term-specification.md), [`plans/001-terminology-and-domain-model.md`](../001-terminology-and-domain-model.md), [`plans/002-long-term-roadmap.md`](../002-long-term-roadmap.md), [ADR-0010](../adrs/ADR-0010-in-chat-charts-widgets-and-plugins.md), [`architecture/in-chat-ui.md`](../../architecture/in-chat-ui.md).

## Purpose / owner

Own the in-chat presentation of model-authored charts and widgets, the bounded tabular data path behind them, and the MCP Apps host that renders plugin-provided UI. It does not own provider transport, the general tool loop, attachment storage internals, or a code-execution runtime.

## Non-regression properties

A chart or widget must never mark a run complete, change branch semantics, or hide a failed/interrupted state. The application-shell CSP and the "no model HTML in the app origin" rule stay intact. Plugin failure must not break ordinary chat. Export/import must not lose an answer because a widget or plugin is absent. No provider or plugin secret enters the browser, an export, a log, or a screenshot. The packaged binary still runs without Node, Python, or a remote asset.

## State / dependencies

| Milestone | Hard dependencies | Interface dependencies | Notes |
|---|---|---|---|
| M001 Chart surface | ADR-0010 accepted; Chat M005 closed; ADR-0003 accepted | Provider message building; Markdown rendering | Closed; migration 0012 (`model_ui`, default on) |
| M002 Native widget catalog | M001 closed | A2UI v1.0 schemas; design-system primitives | Closed; additive, no new event/part/API/DB |
| M003 Tabular data and snapshots | M001 closed; Attachments M001 closed | `provider_content`; attachment read route; export format | Closed; migration 0013 (`message_widget_snapshots`), export format 4 |
| M004 MCP Apps host | M001 closed; ADR-0010 accepted | Integration M002's bounded-loop pattern; Provider M003 (closed) | Closed; migration 0014 (`model_plugins`, default off), `widget_ready` event, `widget` part, second listener, export format 5 |

M002 and M003 were independent after M001. M004 reused the frozen segment boundary and did not reuse the M002 catalog for plugin HTML.

## Milestones

- **M001 — Chart surface** (capability; closed with known limits). A versioned `chart` fence, six core chart types rendered natively as SVG, per-conversation `model_ui`, a prompt fragment, a data-table alternative, CSP/bundle/a11y gates, and one additive column. See [`plans/implementation/ui/001-chart-surface.md`](../implementation/ui/001-chart-surface.md) and the [closure record](../closure/ui/001-status.md).
- **M002 — Native widget catalog** (capability; closed with known limits). A2UI v1.0 JSONL subset, `eggui.native/1` catalog (17 components), native Svelte rendering, data binding, confirmed actions, and segment-level failure. See [`plans/implementation/ui/002-native-widget-catalog.md`](../implementation/ui/002-native-widget-catalog.md) and the [closure record](../closure/ui/002-status.md).
- **M003 — Tabular data and snapshots** (capability; closed with known limits). A bounded attachment profile, a declarative transform spec, a pure-JS data worker, a snapshot table, and export fidelity for query-backed charts. See [`plans/implementation/ui/003-tabular-data-and-snapshots.md`](../implementation/ui/003-tabular-data-and-snapshots.md) and the [closure record](../closure/ui/003-status.md).
- **M004 — MCP Apps host** (capability; closed with known limits). Loopback plugin configuration, a server-owned hardened MCP client, namespaced tool advertisement, `widget_ready` event and `widget` part, a second-origin sandbox proxy, `AppBridge`, consent, and fixture/hostile coverage. See [`plans/implementation/ui/004-mcp-apps-host.md`](../implementation/ui/004-mcp-apps-host.md) and the [closure record](../closure/ui/004-status.md).

## User-visible exit / risks

The planned exits were delivered in Chromium with fixture evidence. A normal answer can include a readable, interactive chart with a data table in light/dark and at desktop/mobile widths. A small form, checklist, or table surface can be composed, filled, and sent back only after confirmation. A CSV attachment can be charted through a declarative query without sending its full text to the model, and the chart survives reload and export/import through its snapshot. A loopback MCP Apps plugin renders in the sandbox, cannot read the app origin or reach undeclared networks, and a denied tool call leaves chat usable.

Residual risks:

- **Model compliance is proven on the live provider for this line.** The restarted server passed a live bar-chart run, a live `data.query` chart run against a real CSV attachment, and a live plugin tool call that materialized a `widget` part on 2026-11-08. Automated fixture coverage remains the regression path; Firefox/Safari and the CPU-loop watchdog are the remaining limits.
- **Browser coverage is Chromium only.** Firefox and Safari were not run, including the per-widget `frame-src`/`srcdoc` gate and the sandbox proxy behavior.
- **Fullscreen focus.** Plugin fullscreen is a CSS overlay with dialog semantics and Escape handling but no complete focus trap.
- **A2UI `Chart` does not snapshot.** A query chart inside an A2UI surface computes locally but does not write `message_widget_snapshots`; the standalone chart segment does.
- **Charts and widgets render in every chat.** The former ephemeral incognito workspace was removed by [ADR-0011](../adrs/ADR-0011-incognito-means-memory-off.md); the per-conversation incognito (memory-off) switch does not change rendering.
- **Third-party plugin review.** Plugin widgets are arbitrary code. The first release is loopback-only, credential-free, and fixture-first; remote/stdio plugins need a new ADR.
- **Data fidelity.** A wrong transform can produce a wrong chart. The source label, query disclosure, and snapshot are present; a missing snapshot falls back to the attachment or a visible data-unavailable note.
- **Scope drift.** The catalog is closed and versioned; additions require a catalog revision.

## Out of scope

A public marketplace, remote or stdio plugin execution, OAuth, plugin credentials in v1, a general Python/JS runtime, a shell, filesystem access for widgets, arbitrary model HTML, model comparison, RAG, voice, or a CSP weakening. A plugin that needs any of these is a future track.
