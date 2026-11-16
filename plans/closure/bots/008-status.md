# Bots M008 — The endless bot chat and composed context: closure record

Status: **closed**, 2026-11-14. A bot's conversation is one continuous thread:
both the owner's turns and the autonomous wakes are sent through the same
composition function, the owner's current message is the only user content after
the composed block, and a read-only Context panel plus the preview route show
exactly the sections, caps, versions and memory items the next turn will use. No
schema change.

Plan: [008-endless-bot-chat-and-composed-context](../../implementation/bots/008-endless-bot-chat-and-composed-context.md).
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
ADRs: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md),
[ADR-0012](../../adrs/ADR-0012-project-identity-and-project-instructions.md),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md).

## What changed

| Area | Change |
|---|---|
| Context builder | One structured builder with two profiles: `wake` (68 KiB overall, tail 40 messages / 40 KiB, inside the 96 KiB brief) and `chat` (96 KiB overall, tail 80 messages / 64 KiB), with summary 8 KiB, continuity 8 KiB and memory 12 KiB in both. |
| Builder result | The builder returns the rendered text and per-section metadata (name, bytes, cap, truncated, detail), so the preview and the run cannot diverge. |
| Owner turns | In a bot conversation the composed block is sent as a system message, after the conversation instructions, and the owner's current message is the final user message. Ordinary chats keep `branch_messages_for_provider`; the 900 KiB guard now applies to non-bot chats only. |
| Preview route | `GET /api/v1/bots/{id}/context-preview?branch_id=` returns `{bot_id, context_profile: "chat", total_bytes, budget_bytes, sections: [{section, bytes, cap_bytes, truncated, detail}], summary_version, continuity_version, memory_items: [{id, title, kind}], tail_messages}`; unknown bot is 404 `bot_not_found`; it stores nothing. |
| Web | A read-only Context panel ("Read-only. This is the context the bot is given for its next turn — not a message…"), a "Bot context" toggle only for bot conversations, Details shows the model binding read-only, the Memory panel links to the preview, and the bot lane offers no new-chat/clear/reset/delete affordance. |
| Storage | No schema change; the preview writes no message, prompt archive or run. |

## Evidence

### Final line gates

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace --all-targets -- --test-threads=1` | 840 passed: core 14, integrations 27, server 631, store 168 |
| `npm --prefix web run check` | 0 errors, 0 warnings |
| `npm --prefix web run test` | 813 passed (67 files) |
| `npm --prefix web run build` | built |
| `npm --prefix web run test:e2e -- bots.spec.ts` | 8 passed (4 existing M001–M004 + 4 new), screenshots 10–13 |

These are the corrective line's final totals at M010's closure; the M008-specific
coverage is the test set named below.

### Tests added

Server (`crates/eggui-server/src/bots/context.rs` and `main.rs`):
`the_chat_profile_tails_eighty_messages_while_the_wake_profile_tails_forty`,
`an_owner_turn_sends_the_composed_chat_context_not_the_full_branch` (captured
provider body on a branch larger than 900 KiB), `a_wake_is_one_composed_message`,
`a_five_hundred_turn_bot_chat_stays_bounded_and_keeps_its_summary_version`,
`the_preview_built_before_a_send_matches_the_run_that_excludes_the_pending_message`,
`the_context_preview_matches_the_owner_turn_and_stores_nothing`,
`a_branch_switch_uses_the_selected_branch_summary`,
`off_incognito_and_the_global_pause_omit_memory_from_the_chat_profile`,
`another_projects_and_another_bots_memory_and_continuity_never_appear` and
`the_installed_summary_continuity_and_composition_survive_a_restart`.
Web (`context-panel.test.ts`): the section/bytes/cap/truncation render, the empty
memory section, the error state, the bot-only toggle and its absence in an
ordinary chat, and the read-only Details binding.

### Browser gates

`the bot chat shows the context it is given and offers no reset` binds a model,
opens the "Bot context" toggle in the bot conversation, and asserts the panel
states it is not a message and shows the summary and continuity versions, the
tail message count and all four sections with their hint lines; it then opens an
ordinary chat and asserts the toggle does not exist there.
Screenshot: `screenshots/11-bot-context-panel.png`.

## Requirements to evidence

| Acceptance criterion (§12) | Evidence |
|---|---|
| A bot chat never sends the full branch. | `an_owner_turn_sends_the_composed_chat_context_not_the_full_branch` captures the provider body for a branch over 900 KiB and asserts the composed, bounded payload; `a_wake_is_one_composed_message` covers the wake entry point. |
| The owner sees one continuous conversation with no reset affordance. | The bot lane renders no new-chat/clear/reset/delete affordance; `context-panel.test.ts` asserts the Context toggle is bot-only, and the browser gate asserts the panel and the absence of the toggle outside a bot chat. The existing `app-state.sidebar.test.ts` test `keeps project chats out of the unfiled recents list` proves a folder-scoped chat never enters Recents; the bot conversation always carries its hidden folder, and the browser gate confirms the bot surfaces offer no second conversation. |
| A 500-turn chat stays bounded and usable. | `a_five_hundred_turn_bot_chat_stays_bounded_and_keeps_its_summary_version`: composed bytes stay under the chat budget with a stable summary version. |
| The Context panel shows exactly what the next run will send, with caps and versions. | `the_preview_built_before_a_send_matches_the_run_that_excludes_the_pending_message` and `the_context_preview_matches_the_owner_turn_and_stores_nothing` compare preview and run section for section; the panel test renders bytes against caps, truncation and versions. |
| Wakes keep their profile. | `the_chat_profile_tails_eighty_messages_while_the_wake_profile_tails_forty` and `a_wake_is_one_composed_message`; the wake brief still holds 68 KiB inside 96 KiB. |
| Memory rules are unchanged. | `off_incognito_and_the_global_pause_omit_memory_from_the_chat_profile`, `another_projects_and_another_bots_memory_and_continuity_never_appear` and `a_branch_switch_uses_the_selected_branch_summary`. |
| The 900 KiB guard is unreachable for bot runs. | The composed chat budget is 96 KiB; the >900 KiB branch test shows the bot run sends the composed block well under the guard, and the guard remains on `branch_messages_for_provider` for ordinary chats only. |

## Known limits and deviations

- Scheduled task runs keep their own instruction contract and are excluded from
  bot-owner composition, even in a bot conversation.
- Section `bytes` measure the rendered section body, while `total_bytes` also
  includes the section headings, so the parts sum to slightly less than the
  total.
- A preview requested during a compaction sees the previous summary. That is the
  installed summary at the moment of the request and is correct by design.
- The chat profile has no identity or trigger section; those remain part of the
  wake brief alone.
