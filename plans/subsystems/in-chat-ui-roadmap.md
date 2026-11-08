# In-chat UI Roadmap

Status: M001 ready. M002–M004 blocked by M001. No implementation has started.
Refs: [`plans/000-long-term-specification.md`](../000-long-term-specification.md), [`plans/001-terminology-and-domain-model.md`](../001-terminology-and-domain-model.md), [`plans/002-long-term-roadmap.md`](../002-long-term-roadmap.md), [ADR-0004](../adrs/ADR-0004-in-chat-charts-widgets-and-plugins.md), [`architecture/in-chat-ui.md`](../../architecture/in-chat-ui.md).

## Purpose / owner

Own the in-chat presentation of model-authored charts and widgets, the bounded tabular data path behind them, and the MCP Apps host that renders plugin-provided UI. It does not own provider transport, the general tool loop, attachment storage internals, or a code-execution runtime.

## Non-regression properties

A chart or widget must never mark a run complete, change branch semantics, or hide a failed/interrupted state. The application-shell CSP and the "no model HTML in the app origin" rule stay intact. Plugin failure must not break ordinary chat. Export/import must not lose an answer because a widget or plugin is absent. No provider or plugin secret enters the browser, an export, a log, or a screenshot. The packaged binary still runs without Node, Python, or a remote asset.

## State / dependencies

| Milestone | Hard dependencies | Interface dependencies | Notes |
|---|---|---|---|
| M001 Chart surface | ADR-0004 accepted; Chat M005 closed; ADR-0003 accepted | Provider message building; Markdown rendering | No storage migration beyond one conversation flag |
| M002 Native widget catalog | M001 closed | A2UI v1.0 schemas; design-system primitives | Additive; no new event/part |
| M003 Tabular data and snapshots | M001 closed; Attachments M001 closed | `provider_content`; attachment read route; export format | One new table; export-format bump |
| M004 MCP Apps host | M001 closed; ADR-0004 accepted | Integration M002's bounded-loop pattern; Provider M003 (closed) | New listener, event, part, export bump |

M002 and M003 are independent after M001. M004 can proceed in parallel with M002/M003 after M001, but it must not reuse a partial renderer contract; freeze the widget descriptor in M001's closure.

## Milestones

- **M001 — Chart surface** (capability; ready). A versioned `chart` fence, six core chart types rendered natively, per-conversation `model_ui`, a prompt fragment, a data-table alternative, CSP/bundle/a11y gates, and no storage change beyond one additive column. See [`plans/implementation/ui/001-chart-surface.md`](../implementation/ui/001-chart-surface.md).
- **M002 — Native widget catalog** (capability; blocked). A2UI v1.0 JSONL subset, `eggui.native/1` catalog, native Svelte rendering, data binding, confirmed actions, and segment-level failure. See [`plans/implementation/ui/002-native-widget-catalog.md`](../implementation/ui/002-native-widget-catalog.md).
- **M003 — Tabular data and snapshots** (capability; blocked). A bounded attachment profile, a declarative transform spec, a pure-JS data worker, a snapshot table, and export fidelity for query-backed charts. See [`plans/implementation/ui/003-tabular-data-and-snapshots.md`](../implementation/ui/003-tabular-data-and-snapshots.md).
- **M004 — MCP Apps host** (capability; blocked). Loopback plugin configuration, a server-owned MCP client, namespaced tool advertisement, `widget_ready` event and `widget` part, a second-origin sandbox proxy, `AppBridge`, consent, and a test-only fixture before third-party plugins. See [`plans/implementation/ui/004-mcp-apps-host.md`](../implementation/ui/004-mcp-apps-host.md).

## User-visible exit / risks

M001 exits when a normal answer can include a readable, interactive chart with a data table, in light/dark, desktop/mobile, with no CSP console error and no chart-specific crash path. M002 exits when a small form/checklist/table surface can be composed, filled, and sent back only after confirmation. M003 exits when a CSV attachment can be charted without sending its full text to the model, and the chart survives export/import. M004 exits when a loopback MCP Apps plugin renders in the sandbox, cannot read the app origin or reach undeclared networks, and a denied tool call leaves chat usable.

Principal risks:

- **Model compliance:** the default chat model may emit malformed JSON or ignore the fence instruction. M001 must prove the format on the target provider before M002 builds on it.
- **CSP/bundle gate:** LayerChart or ECharts may inject styles or exceed the bundle budget. The fallback is hand-written SVG for the core types, not a CSP exception.
- **Data fidelity:** charts from attachments can drift from the source if the transform is wrong. Snapshots and a visible "data source" label are required; silent recomputation is not.
- **Plugin review:** third-party widgets are arbitrary code. The first release is loopback-only and fixture-first; remote/stdio plugins need a new ADR.
- **Scope drift:** a component catalog can grow into a UI framework. The catalog is closed and versioned; additions require a catalog revision.

## Out of scope

A public marketplace, remote or stdio plugin execution, OAuth, a general Python/JS runtime, a shell, filesystem access for widgets, arbitrary model HTML, model comparison, RAG, voice, or a CSP weakening. A plugin that needs any of these is a future track.
