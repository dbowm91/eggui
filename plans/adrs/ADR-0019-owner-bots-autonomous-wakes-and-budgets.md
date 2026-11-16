# ADR-0019 — Owner bots: identity, autonomous wakes, token budgets and lifecycle

Status: accepted, 2026-11-13. Records the owner's direction for an always-on assistant ("bot") that owns a VM, remembers the user, and works on its own schedule under an explicit token budget.

Related: [ADR-0008](ADR-0008-owner-controlled-scoped-memory-and-incognito.md), [ADR-0015](ADR-0015-owner-scheduled-tasks-and-notifications.md), [ADR-0017](ADR-0017-local-coding-workspaces-and-codegg-delegation.md), [ADR-0018](ADR-0018-own-vm-runtime-helper.md), [ADR-0001](ADR-0001-local-first-rust-server-and-compiled-web-ui.md).

## Context

EggUI already has most of the pieces an always-on assistant needs, but no object that ties them together:

- The server is always on and runs durable background workers (memory extraction and maintenance, the task scheduler, library capture, coding maintenance).
- Runs are durable, event-sourced and cancellable, and scheduled tasks already start runs without a browser.
- Memory has global and project scopes, extraction, retrieval ranking and a maintenance pass that archives duplicates without deleting them.
- `conversation_summaries` holds a versioned, drift-guarded rolling summary per branch; it is used for retrieval but not for chat context.
- Coding gives each conversation a Linux VM through CodeGG over the embedding host protocol, with a one-second warm boot and per-workspace base clones.
- CodeGG inside the VM already has subagents (`task` with agent-run groups and budgets), asynchronous jobs, a persistent goal store, skills, MCP resources and transactional context compaction.

What is missing is an owner-facing agent: a named entity that owns a conversation, a workspace and a memory scope; that can be given standing work; that wakes itself; and that cannot run up an unbounded bill. The owner has asked for a "chief of staff" bot with the following product decisions:

- One bot is enough to handle many self-directed tasks; the owner may add, pause or remove another bot.
- The bot does not run until the owner engages it.
- It owns its own VM, has longitudinal memory, and may use the tools it needs, including delegating to subagents and authoring its own tools, MCP servers and skills over time.
- It should compact its context and "dream" in the background to reconcile memory.
- Its daily token budget defaults to **500,000,000 tokens** and is adjustable per bot; cost is the binding constraint, so budget is the primary control.
- When the budget is exhausted the bot pauses, its sidebar icon changes, and the owner can raise the budget or add a temporary increase for a day.
- With budget remaining the bot continues where it left off.
- Bots are first-class sidebar entries under "Show archive", with no collapsible section: an icon, a name and a notification indicator.
- Retired bots leave the sidebar and appear in Settings, where they can be re-enlisted or permanently deleted.

## Decision

1. **A bot is a first-class owner object.** It has a stable id, a name, an icon, a conversation, a coding workspace, a project-scoped memory, a lifecycle state and a token budget. It is created only by an explicit owner action and never runs before that. The owner may keep more than one; the store caps active (non-retired) bots at three so a runaway configuration cannot multiply the budget.

2. **One bot owns one conversation, one workspace and one memory scope.** The bot's memory is a hidden project folder (`folders.bot_id`), so the existing project scope, retrieval, consolidation and maintenance apply without a new memory scope or a `memories` table rebuild.

3. **A wake is an ordinary run.** The existing scheduler, run store, event stream, watchdog and cancellation are reused. A bot wake is a run in the bot's conversation with a bot-specific trigger and a bounded brief that states the bot's standing instructions, current open loops and the reason for the wake. No new execution engine, no daemon and no second scheduler are introduced. CodeGG remains the hands for VM work; EggUI remains the owner of identity, scheduling, memory, notifications and UI.

4. **Budget is a per-bot daily token allowance.** The metric is `input_tokens + output_tokens` from the run's terminal usage; cached tokens are recorded for display but not charged twice. The default is 500,000,000 tokens per local day. Each bot may set its own allowance. A temporary increase raises the allowance until the next local-day boundary; it is not a second permanent budget. Budget is checked before every model call in a bot run, so overshoot is bounded by one call.

5. **Exhaustion pauses; recovery resumes.** When the day's usage reaches the allowance the bot enters `budget_paused`, the wake loop stops starting work, and the sidebar icon changes. When a new day starts or a temporary increase is applied, a bot that was active before the pause returns to `active` and continues its standing work; the owner does not have to restart it.

6. **Lifecycle is explicit.** `active`, `paused` (owner), `budget_paused` (system) and `retired`. Retire is not delete: a retired bot keeps its conversation, workspace, memory and history, disappears from the sidebar, and is listed in a Bots subsection of Settings with "re-enlist" and "delete permanently". A paused or budget-paused bot cannot be started from the menu while it is out of budget; the Start action is disabled and explains why.

7. **The sidebar contract.** Bots render directly under the "Show archive" control after a divider, one row per bot, not collapsible, with an icon, the given name and a notification indicator. Paused and budget-paused bots change the icon's appearance (faded or recoloured) rather than adding a second row.

8. **The menu contract.** Each bot row has a `...` menu with: budget (opens the budget control), temporary increase (an inline token amount applied until the next local day), pause/start, and retire. Start is disabled when the bot is out of budget. The same actions exist in the Settings Bots subsection.

9. **Autonomy capabilities are not authorized here.** Tools that change EggUI settings, install MCP servers/plugins, or author skills visible to the assistant are a separate, security-sensitive decision and require a second ADR (ADR-0020) before any implementation plan is promoted.

10. **No always-on VM.** "Always on" means the bot wakes on demand; its VM follows the coding idle policy. The bot's standing work is durable in the store, not in a process.

## Consequences

- Schema: `bots` (schema 26), `bot_usage_days` (schema 27), `bot_wakes` (schema 28), a nullable `folders.bot_id`, and later a continuity column on `bots` for the dreaming pass (schema 29). The memory scope stays `project`.
- New routes: `/api/v1/bots` CRUD and lifecycle actions; the bot budget actions; the Settings Bots list.
- New tools available only inside bot runs: `set_bot_name` and `bot_schedule_wake`; `notify_owner` is extended from scheduled runs to bot runs.
- Scheduler: a new claim path for bot wakes, one in-flight wake per bot, a global cap and a watchdog, sharing the existing tick loop.
- Run dispatch: a bot-run mode that builds the bot brief, enforces the budget before each model call, and attributes usage on terminal.
- UI: sidebar bot rows, the `...` menu, the paused icon state, a Bots subsection in Settings, and an onboarding conversation.
- Documentation: the bots roadmap, four milestone plans, and registry entries.

## Affected subsystems

Bots (new), Chat and runs, Scheduled tasks, Memory, Coding, Settings and the web shell.

## Alternatives considered

- **CodeGG as the always-on brain (daemon in the VM).** It already has subagents, jobs, goals, skills and compaction, but it would need a new event/notification bridge into EggUI, its host mode is single-session and in-memory, and identity, memory and notifications would be duplicated. Rejected for M001–M004; revisit if subagent autonomy becomes the core product.
- **One permanent VM per bot.** Rejected: 2 GB held forever for a bot that may wake twice a day. Wakes are cheap (about one second on warm layers).
- **A new `bot` memory scope.** Rejected for now: the `memories` CHECK constraints would force a table rebuild. A hidden project folder gives the same isolation through the existing scope, retrieval and consolidation.
- **Budget in the provider layer (per connection).** Rejected: cost is a property of the bot, not the connection; several bots may share one connection and the owner wants per-bot control.
- **Billing by currency.** Rejected for the first pass: token counts are exact, local and provider-agnostic; a price table would drift and would need per-model maintenance.

## Compatibility

Additive. No existing table changes shape except nullable columns. Existing conversations, tasks and workspaces are unaffected. Bots exist only when the owner creates one; with no bots the sidebar and the scheduler behave exactly as before. The embedding host contract and the coding image are unchanged.

## Residual risks

- Runaway cost from a loop that wakes itself too often: mitigated by the budget, a minimum wake interval, a per-bot wake cap and the existing watchdog.
- Prompt injection from web content or tool output into a bot that may later gain settings/MCP powers: the capability ADR must define grants and confirmation.
- Memory poisoning: bot memory is project-scoped and consolidating, but a bad fact can persist; the dreaming pass must surface contradictions rather than silently overwrite.
- Long-lived context: summaries plus compaction must keep the brief bounded; a bot that runs for months must not degrade into an unbounded transcript.
- Multi-bot fairness: a global wake concurrency cap must not let one bot starve another; the claim order is oldest-due first.
