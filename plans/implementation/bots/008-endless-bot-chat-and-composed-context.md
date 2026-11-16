# Bots M008 — The endless bot chat: composed context for owner turns and a context inspector

Status: **closed**, 2026-11-14 — see [the closure record](../../closure/bots/008-status.md). Corrective pass for the owner-chat context limit recorded in
[the M004 closure record](../../closure/bots/004-status.md) and for the product
model the owner stated on 2026-11-14: a bot's chat is one long, never-ending
conversation, and the owner may see the context the bot is given.

Repository baseline: `1ddadd3` with the uncommitted Bots M001–M004 working tree
(schemas 26–29). Preserve all of it; this plan is additive.

Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md). Applicable ADRs:
[ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md),
[ADR-0012](../../adrs/ADR-0012-project-identity-and-project-instructions.md),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md). Process:
[planning process](../../003-planning-process.md) §5.

Primary class: capability, with a correctness fix for context bounds.

## 1. Objective

Make the bot's conversation behave as one continuous thread from the owner's
point of view while the model sees a composed, bounded working set: the installed
summary, a recent tail, the continuity note and the relevant memory. The owner
can inspect what the bot is given, without that context appearing as chat
messages. The 900 KiB hard guard stays as a backstop but is no longer the
mechanism that keeps a bot chat usable.

## 2. Readiness and dependencies

HARD: Bots M004 closed (`build_bot_context`, the wake brief seam, compaction).

INTERFACE: `bots/context.rs:31–40` (`BOT_CONTEXT_MAX_BYTES` 68 KiB,
`SUMMARY_MAX_BYTES` 8 KiB, `TAIL_MAX_BYTES` 40 KiB, `CONTINUITY_MAX_BYTES`
8 KiB, `MEMORY_MAX_BYTES` 12 KiB); `bots/brief.rs` `brief_context`;
`main.rs:77` `MAX_CHAT_CONTEXT_BYTES` (900 KiB), `:5729`
`branch_messages_for_provider`, `:12661` `context_exceeds_budget`;
`conversation_summaries` keyed `(conversation_id, branch_id)`;
`web/src/lib/app-state.svelte.ts:703` `recentConversations` (excludes any
conversation with a `folder_id`); `SidebarContent.svelte` `.sidebar-primary`
"New chat"; `web/src/lib/components/bots/*` for the bot surfaces.

SOFT: M009 changes the dream trigger, not the context builder. M007 adds the
unmetered count to the same Settings block.

OPERATIONAL: a fixture provider that captures the exact request body; a seeded
500-turn bot conversation; a browser for the inspector panel.

## 3. Inspected current-state evidence

- A bot run's provider context is composed only for autonomous wakes
  (`bots/context.rs` via `bots/brief.rs`). An owner turn in the same bot
  conversation still goes through `branch_messages_for_provider`
  (`main.rs:5729`) under the 900 KiB guard (`:77`, `:12661`), so a months-long
  bot chat grows until the guard rejects it.
- Context rot is measured, not anecdotal: recall degrades as input length grows
  across frontier models, and effective context is well below advertised windows
  ([Anthropic](https://www.anthropic.com/research/effective-context-engineering-for-ai-agents),
  [mechanistic review](https://www.tmls.nyc/research/context-rot-mechanistic)).
  A 900 KiB prompt is far past the useful range even when it is accepted.
- `build_bot_context` already composes summary → tail → continuity → memory with
  per-section caps and `[truncated]` markers, and `conversation_summaries` is per
  `(conversation_id, branch_id)`, so a composed owner turn can use the selected
  branch's summary without a schema change.
- The bot conversation is linked to its hidden folder at creation, and
  `recentConversations` excludes any conversation with a `folder_id`
  (`app-state.svelte.ts:703`), so the bot chat already stays out of Recents and
  out of Projects. The M001 closure record's note that it "still appears in the
  normal Recent list" is wrong and is corrected by this plan.
- The bot conversation is an ordinary conversation in the store: it can be
  edited, regenerated and branched. Summaries follow the branch; the continuity
  note is per bot. Nothing today shows the owner what context was assembled.

## 4. Invariants and non-goals

Invariants: a bot's provider context is always summary + bounded tail +
continuity + memory, never the full branch, for both owner turns and wakes; the
composed context is hard-capped and every cut is marked; the 900 KiB guard
remains as a backstop and must never be reached by a bot run; a bot has exactly
one conversation and the UI never offers to start a second one for that bot; the
bot chat is never reset or cleared from the bot surfaces; the inspector shows
only the owner's own data, computed from the same builder the run uses; memory
`off` and incognito rules are respected exactly as today; no other bot's or
project's memory appears.

Non-goals: a second conversation per bot; a manual "clear context" action; a
vector store or embeddings; storing full prompts; per-run prompt archives;
changing the chat model or the branch model; a new memory scope; changing
`conversation_summaries`.

## 5. Expected changes

Server:

- `bots/context.rs` gains an interactive profile: `build_bot_context` takes a
  profile (`wake` or `chat`). `chat` uses a larger tail (80 messages / 64 KiB)
  and the same summary, continuity and memory caps, with an overall 96 KiB
  context budget. `wake` keeps today's 68 KiB composition inside the 96 KiB
  brief; the chat profile is not a brief and has no identity/trigger section.
- The owner-turn path in `dispatch_run` composes the context for a bot
  conversation instead of calling `branch_messages_for_provider`. The current
  user message is appended after the composed block, exactly as the wake brief is
  the sole user content today. Ordinary chats are untouched.
- `GET /api/v1/bots/{id}/context-preview?branch_id=` returns the composed context
  for the next turn as structured sections: `{section, bytes, cap_bytes,
  truncated, detail}` plus `summary_version`, `continuity_version`,
  `memory_items` (id, title, kind), `tail_messages`, `total_bytes`,
  `context_profile`. It calls the same builder; it stores nothing.
- `BotRecord` is unchanged except for no new field (the preview is its own
  route).

Web:

- A read-only "Context" panel in the bot conversation (a disclosure in the
  header area, next to Details) showing each section with its byte count against
  its cap, the truncation markers, the summary and continuity versions, the tail
  message count and the memory item titles. It states plainly that this is what
  the bot is given, not a message.
- The bot surfaces never render a "new chat" or "clear" action for the bot's
  conversation. The global New chat button keeps working for ordinary chats.
- The Settings Memory panel links to the same preview.

## 6. Ordered work packages

- WP1 — Context profiles in `build_bot_context`; chat caps; tests for both.
- WP2 — Owner-turn composition in `dispatch_run` for bot conversations; the
  hard guard stays behind it.
- WP3 — `context-preview` route and payload; no storage.
- WP4 — Context panel in the bot conversation; read-only, accessible.
- WP5 — Regression tests for Recents/Projects exclusion and the single-thread
  rule; correct the M001 closure note.
- WP6 — Docs and closure evidence.

## 7. Crash, cancel, error and concurrency semantics

Context assembly is read-only and never blocks on compaction: it reads the
installed summary and the tail. A preview request during a compaction sees the
previous summary, which is correct. A branch switch changes which summary is
used on the next turn; the preview takes the same `branch_id`. A failed preview
degrades to the panel's error state and never blocks a send. A composed owner
turn that would exceed the chat budget is truncated with markers, never rejected;
the 900 KiB guard remains the last resort for non-bot chats only.

## 8. Migration and compatibility

No schema change. The owner-turn path changes for bot conversations only; every
other chat keeps `branch_messages_for_provider`. The preview route is additive.
A bot conversation created before this plan composes immediately because its
summary, continuity and memory already exist or are empty.

## 9. Focused tests

- An owner turn in a bot conversation sends the composed sections, not the full
  branch (captured request body), with the chat profile caps.
- A 500-turn bot conversation produces a bounded context and a stable summary
  version; the composed bytes stay under the chat budget.
- A wake still uses the wake profile and the same builder.
- The preview payload matches the composed context section for section.
- A branch switch uses the selected branch's summary.
- Memory `off` and incognito omit the memory section; another bot's memory never
  appears.
- The bot conversation is absent from Recents and Projects; the bot surfaces
  offer no second conversation.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`npm --prefix web run check`; `npm --prefix web run test`; `npm --prefix web run
build`; a browser gate that opens the Context panel on a seeded bot chat and
captures it. Restart evidence: the installed summary and continuity survive and
the composed context is identical after a restart.

## 11. Documentation

`architecture/bots.md` gains the two context profiles, the endless-chat rule and
the inspector; `plans/001-terminology-and-domain-model.md` gains **bot chat**;
the M001 closure record's Recents note is corrected; the roadmap and registry are
updated.

## 12. Acceptance criteria

A bot chat never sends the full branch; the owner sees one continuous
conversation with no reset affordance; a 500-turn chat stays bounded and usable;
the Context panel shows exactly what the next run will send, with caps and
versions; wakes keep their profile; memory rules are unchanged; the 900 KiB guard
is unreachable for bot runs.

## 13. Stop conditions

Stop for a bot run that still sends the full branch, a context that can exceed
its cap, a preview that diverges from the run's context, a second conversation
for one bot, a reset or clear affordance in the bot lane, or cross-bot or cross-project memory leakage.

## 14. Closure and handoff

Closure requires `plans/closure/bots/008-status.md` with the requirements-to-
evidence matrix, exact commands, a long-run measurement (500 turns), browser
evidence for the Context panel, restart evidence, and known risks. Then update
the roadmap and registry and inspect M009 for readiness.
