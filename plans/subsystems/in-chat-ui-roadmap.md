# In-chat UI Roadmap

Status: M001–M007 closed with known limits (2026-11-09). M005–M007 close the owner-requested implementation review at implementation commit `859fe47`. M008 (widget failure legibility) is **closed** (2026-12-06) with a closure record and a Chromium browser gate; it changed no schema, no server contract and no event, part or route. Closure records: [M001](../closure/ui/001-status.md), [M002](../closure/ui/002-status.md), [M003](../closure/ui/003-status.md), [M004](../closure/ui/004-status.md), [M005](../closure/ui/005-status.md), [M006](../closure/ui/006-status.md), [M007](../closure/ui/007-status.md), [M008](../closure/ui/008-status.md).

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
| M005 Widget surface polish | M001–M004 closed; ADR-0010, ADR-0003 | Chart/widget/plugin renderers; sandbox resource payload | Closed; no schema/API/export/CSP change |
| M006 Widget host lifecycle | M004 closed | Sandbox sessions; `AppBridge`; plugin discovery | Closed; soft after M005 (shared components) |
| M007 Widget data and feedback | M003 and M004 closed | `provider_content`; snapshot table; data worker | Closed; soft after M005/M006 |
| M008 Widget failure legibility | M002 closed | `parseA2UI`/`A2UIResult`; `WidgetSurface.svelte`; `WidgetErrorCard.svelte` | Closed; the card names the cause and bounds what it prints, with a 4 KiB repair draft; no schema, no server change, no new event/part/route |

M002 and M003 were independent after M001. M004 reused the frozen segment boundary and did not reuse the M002 catalog for plugin HTML.

M005–M007 were one review-driven hardening line, not a new capability line. M005 is presentation-only and landed first; M006 and M007 touched the same render path and snapshot plumbing and landed in that order. All three are closed at implementation commit `859fe47`.

## Milestones

- **M001 — Chart surface** (capability; closed with known limits). A versioned `chart` fence, six core chart types rendered natively as SVG, per-conversation `model_ui`, a prompt fragment, a data-table alternative, CSP/bundle/a11y gates, and one additive column. See [`plans/implementation/ui/001-chart-surface.md`](../implementation/ui/001-chart-surface.md) and the [closure record](../closure/ui/001-status.md).
- **M002 — Native widget catalog** (capability; closed with known limits). A2UI v1.0 JSONL subset, `eggui.native/1` catalog (17 components), native Svelte rendering, data binding, confirmed actions, and segment-level failure. See [`plans/implementation/ui/002-native-widget-catalog.md`](../implementation/ui/002-native-widget-catalog.md) and the [closure record](../closure/ui/002-status.md).
- **M003 — Tabular data and snapshots** (capability; closed with known limits). A bounded attachment profile, a declarative transform spec, a pure-JS data worker, a snapshot table, and export fidelity for query-backed charts. See [`plans/implementation/ui/003-tabular-data-and-snapshots.md`](../implementation/ui/003-tabular-data-and-snapshots.md) and the [closure record](../closure/ui/003-status.md).
- **M004 — MCP Apps host** (capability; closed with known limits). Loopback plugin configuration, a server-owned hardened MCP client, namespaced tool advertisement, `widget_ready` event and `widget` part, a second-origin sandbox proxy, `AppBridge`, consent, and fixture/hostile coverage. See [`plans/implementation/ui/004-mcp-apps-host.md`](../implementation/ui/004-mcp-apps-host.md) and the [closure record](../closure/ui/004-status.md).
- **M005 — Widget surface polish** (polish; closed with known limits). One chart action surface; pattern-consistent legends and pie slices; a theme-aware base style so an unstyled plugin widget is legible; touched-state validation; compact plugin chrome with `prefers_border` and a declared domain; dialog-correct fullscreen; conflict-preserving native surface updates; numeric table formatting and lazy full tables. No schema, event, part, route, CSP, or provider-context change. See [`plans/implementation/ui/005-widget-surface-polish.md`](../implementation/ui/005-widget-surface-polish.md) and its [closure record](../closure/ui/005-status.md).
- **M006 — Widget host lifecycle and trust** (correctness; closed with known limits). Lazy mounting and a bounded mounted set; a raised session budget with typed busy/retry; resource-cache TTL and invalidation; a shared client HTML cache; a closed-by-plugin state; one mount per widget per run; tool-annotation consent with once/chat scope; link throttling; widget logging and session/cache tracing; tool-declared resources that are not in `resources/list`; an explicit localhost-only message. No schema, event, part, route, CSP, or export change. See [`plans/implementation/ui/006-widget-host-lifecycle.md`](../implementation/ui/006-widget-host-lifecycle.md) and its [closure record](../closure/ui/006-status.md).
- **M007 — Widget data and model feedback** (capability / context correctness; closed with known limits). A bounded computed-chart summary in the next provider request; A2UI `Chart` snapshots; worker parse caching and in-flight deduplication; snapshot-write retry; "Ask about this" draft insertion for failures; a catalog/prompt parity test. No schema or export bump. See [`plans/implementation/ui/007-widget-data-feedback.md`](../implementation/ui/007-widget-data-feedback.md) and its [closure record](../closure/ui/007-status.md).
- **M008 — Widget failure legibility** (correctness / legibility; closed). A cause-first error message built from the recorded parse error instead of a description of the empty result; honest wording for a genuinely empty surface; a bounded "Ask the model to fix this widget" draft that carries the failing payload; and a fixture replay of the stored failing payload. No schema, no server change, no new event, part or route. See [`plans/implementation/ui/008-widget-failure-legibility.md`](../implementation/ui/008-widget-failure-legibility.md) and the [closure record](../closure/ui/008-status.md).

## User-visible exit / risks

The planned exits were delivered in Chromium with fixture evidence. A normal answer can include a readable, interactive chart with a data table in light/dark and at desktop/mobile widths. A small form, checklist, or table surface can be composed, filled, and sent back only after confirmation. A CSV attachment can be charted through a declarative query without sending its full text to the model, and the chart survives reload and export/import through its snapshot. A loopback MCP Apps plugin renders in the sandbox, cannot read the app origin or reach undeclared networks, and a denied tool call leaves chat usable.

Residual risks:

- **Model compliance is proven on the live provider for this line.** The restarted server passed a live bar-chart run, a live `data.query` chart run against a real CSV attachment, and a live plugin tool call that materialized a `widget` part on 2026-11-08. Automated fixture coverage remains the regression path; Firefox/Safari and the CPU-loop watchdog are the remaining limits.
- **Browser coverage is Chromium only.** Firefox and Safari were not run, including the per-widget `frame-src`/`srcdoc` gate and the sandbox proxy behavior.
- **Fullscreen focus.** Plugin fullscreen is a CSS overlay with dialog semantics and Escape handling but no complete focus trap.
- **A2UI `Chart` snapshots reuse the chart id shape.** A query chart inside an A2UI surface writes `message_widget_snapshots` under a `chart-` id derived from the `ui` fence index, surface id, and component id; the client hash is stored verbatim for that path while the chart-in-message and branch-attachment checks still apply.
- **Long conversations are bounded on both sides.** The client mounts at most 24 plugin widgets and lazy-mounts widgets and query charts near the viewport; the server allows 64 concurrent sandbox sessions and returns a retryable busy state instead of failing silently.
- **Charts and widgets render in every chat.** The former ephemeral incognito workspace was removed by [ADR-0011](../adrs/ADR-0011-incognito-means-memory-off.md); the per-conversation incognito (memory-off) switch does not change rendering.
- **Third-party plugin review.** Plugin widgets are arbitrary code. The first release is loopback-only, credential-free, and fixture-first; remote/stdio plugins need a new ADR.
- **Data fidelity.** A wrong transform can produce a wrong chart. The source label, query disclosure, and snapshot are present; a missing snapshot falls back to the attachment or a visible data-unavailable note.
- **Scope drift.** The catalog is closed and versioned; additions require a catalog revision.
- **Failure legibility was closed by M008.** A widget whose JSONL has one bad line now names the failing line first ("Widget line 2 is not valid JSON."), keeps the surface-level symptom as secondary text, bounds what it prints (three errors, 1 KiB) because the producer bounds neither, and offers an "Ask the model to fix this widget" action that fills the composer with a 4 KiB draft and sends nothing. The residual limit is that the card still names only the first three errors; the raw JSONL in the disclosure holds the rest.
- **Presentation limits are narrowed, not eliminated.** M005–M007 fixed the review findings: an unstyled plugin widget is legible in both themes, a chart has one copy action, pie slices carry a pattern channel, sessions cannot silently exhaust, and the model receives a bounded computed-data summary. Firefox/Safari evidence and a CPU-loop watchdog remain out of scope, so Chromium remains the required browser.

## Out of scope

A public marketplace, remote or stdio plugin execution, OAuth, plugin credentials in v1, a general Python/JS runtime, a shell, filesystem access for widgets, arbitrary model HTML, model comparison, RAG, voice, or a CSP weakening. A plugin that needs any of these is a future track. `ui/update-model-context` remains rejected in v1; accepting it is a model-context capability that requires a new ADR and is not part of M005–M007.
