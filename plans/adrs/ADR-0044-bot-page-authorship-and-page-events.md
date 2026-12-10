# ADR-0044 - Bot page authorship and page-event triggers

Status: **accepted** (2026-12-09), by owner direction ('accept ADR-0044. implement M006, M008, M009, and M010 from space-roadmap.md in full.'). It authorizes [Space M009](../implementation/space/009-page-events-and-bot-participation.md) and nothing else, and it amends two named statements in [ADR-0040](ADR-0040-space-pages-and-the-library-home.md): decision 8's exclusion of bot-authored pages outside refresh, and decision 7's implicit assumption that every automated write is a refresh. It does not authorize a bot to change a page's title or tree position beyond what M009 says.

Related: [ADR-0015](ADR-0015-owner-scheduled-tasks-and-notifications.md) (scheduled tasks), [ADR-0019](ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) (bots and wakes), [ADR-0024](ADR-0024-owner-tool-catalog.md) (the tool catalog), [ADR-0038](ADR-0038-progressive-tool-exposure.md) (discovery tiers).

## Context

The owner asked for living documents: a page a person or an agent can check off, which can carry project milestones, and whose interaction can tell an autonomous bot that something happened. The 2026-12-09 review (plans/research/2026-12-09-space-parity-review.md) established three facts that make this a decision rather than an implementation detail.

First, a bot wake already holds the page write tools. A wake's surface mask is CHAT union BOT (`crates/eggui-server/src/tools/catalog.rs:270-291`), all seven page entries are Discoverable, and `tool_search` is enabled on every surface (`catalog.rs:1692`). A bot can therefore discover `page_append` and write a page today, while ADR-0040 decision 8 says bot-authored pages outside refresh are explicitly not in the line. The capability exists ahead of its decision.

Second, that write is mislabelled. The page tool path hard-codes author kind agent with the run id (`crates/eggui-server/src/main.rs:4694`, `:4830`), and the store refuses a run id on any kind but agent (`crates/eggui-store/src/lib.rs:13065-13077`). The revision history cannot say a bot wrote it, so the review surface ADR-0040 relies on cannot attribute the one author it forbids.

Third, there is no event path at all. The trigger vocabularies are closed: `bot_wakes.trigger` allows seven values (`crates/eggui-store/migrations/0028_bot_wakes.sql:29-30`), `scheduled_task_runs.trigger` allows schedule, manual and catch_up, and notification kinds are task, failure and system. Adding an eighth wake trigger is a SQLite table rebuild. Nothing records that a page changed, so nothing can react to it.

A page is also untrusted data by decision (ADR-0040 decision 6): page text reaches a run as delimited data and never as an instruction. Any event design has to keep the rule - what to do when something happens - outside the page.

## Decision

1. **A bot wake may write a page head.** It uses the existing page write tools on its existing surface, under the existing per-call and per-run caps. A bot write is attributed `author_kind = bot`, `author_id = the bot id`, and `source_run_id = the run`. The store rule becomes: agent and bot revisions require a run id; owner and import revisions forbid one. This narrows ADR-0040 decision 8: bot authorship is allowed from a wake, and still not allowed from a refresh, a scheduled task, a delegated agent or an import.

2. **A refresh stays proposal-first.** M003's contract is unchanged: no scheduled run writes a head, a stale proposal is superseded and never rebased, and auto-apply keeps its bounds. A bot wake is not a refresh and must not be described as one in the UI.

3. **Page interactions are recorded as append-only events.** A bounded `page_events` row records the page, the kind (a checklist item checked or unchecked, the head written, a proposal decided), the actor, the run or owner action, the revision and, for a checklist item, a hash of the item text. Events are instance-local and are not exported, like sources and proposals.

4. **A watch names a page and a bot; the rule lives on the bot.** `page_watches(page_id, bot_id, enabled)` says only which bot hears about which page. What the bot should do is authored in that bot's instructions, which are owner text and already an instruction channel. Page text never supplies the rule, so a page cannot instruct a bot by being edited.

5. **A wake trigger value `page_event` is added, with bounds.** The dispatcher coalesces events per (bot, page) into one open wake, caps dispatches per bot per day, and writes one deduplicated notification instead of a wake when the bot is paused, inactive, out of budget or has no model binding. The daily token budget remains the cost authority; the dispatch cap is a storm rail, not a second budget.

6. **Checklists stay Markdown.** A checklist item is task-list syntax in the body and a toggle is a line-addressed, revision-checked write guarded by the item's text. No `page_tasks` table is added. An event that must name an item carries a hash of the item text and the revision it was read at; if a future feature needs a stable cross-revision item identity, that is a new decision. This paragraph records a choice [Space M008](../implementation/space/008-living-checklists.md) already makes: M008 is implemented under ADR-0040 and neither waited for nor depended on this ADR. What this ADR adds on top of it is decision 3's event for a toggle.

## Alternatives considered

- **Proposals for bot writes.** Consistent with refresh, and it makes every bot change reviewable before it lands. Rejected for checklists: a checked box awaiting approval is not a living document, and the owner asked for the bot to check things off. The revision history, the page change receipt and the undo path are the review surface instead.
- **Reuse the notification trigger for page events.** The cheapest path - `enqueue_bot_wake` already accepts a bounded reason and the brief prints it (`crates/eggui-server/src/bots/brief.rs:281`). Rejected as the permanent answer because a notification is a delivery mechanism, not an event, and the trigger vocabulary is read by the owner in the wake panel. Kept as the fallback if the `bot_wakes` rebuild proves unsafe in practice.
- **A separate page_tasks table with ids.** Better for stable references and due dates; rejected for now because it duplicates the body, needs a reconciliation rule when an agent rewrites a section, and the owner asked for checklists, not a task manager. Decision 6 keeps the door open.
- **Event rules stored on the page.** A block that says "when this is checked, do X" is an instruction channel by another name, and ADR-0040 decision 6 forbids it. Rejected.

## Consequences

Positive: the owner's living-document request is reachable with one additive migration plus a trigger rebuild; bot writes become attributable and reversible; every automated change keeps a review surface; events give the autonomous line a way to react to owner action without a new scheduler.

Negative: a bot can now change a document from a wake, so a badly instructed bot can churn a page. The caps, the revision history and the wake panel bound the damage but do not prevent it. The `bot_wakes` rebuild touches a table the wake supervisor reads on every tick, so it must be verified against a database carried over from schema 69. And event dispatch is a second reason a bot wakes, which the wake budget discussion must account for.

Risks: an event storm from a scripted owner action loop (bounded by coalescing and the dispatch cap); a bot writing to a page the owner is editing (bounded by the revision check and the change receipt); a stale watch on a deleted page (cascade or disable on archive).

## Compatibility and affected subsystems

One additive migration: `page_events`, `page_watches`, the `bot_wakes` rebuild for the new trigger value, and the store rule for bot attribution. The portable format stays 13: events, watches and attribution are instance-local, so an imported page carries no events and no watches. An older reader is unaffected because no existing column changes meaning.

Affected: Space (pages, revisions, events), Bots (wakes, briefs, budget accounting, panel), the tool catalog (surface widening for the page entries on BOT), and the web (page change receipt, checklist rendering, event and watch settings). Scheduled tasks are affected only through notifications, not through a new trigger.
