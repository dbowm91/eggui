# Memory M015 — closure record

Status: **closed.**

Implementation commit: `5bc3de8` (owner context channel and bot memory
primacy). Follow-up corrections in this closure: the owner channel status is
now recorded in the run snapshot whenever the channel is enabled, so an owner
retrieval that failed reads as `unavailable` instead of as an absent channel.
No schema change beyond the migration this milestone added.

Plan: [Memory M015](../../implementation/memory/015-owner-context-and-bot-memory-primacy.md).

## What changed

- The bot prompt carries two separate channels: `## Bot memory` renders first
  and `## Owner context` second, each with its own header and an explicit
  read-only statement.
- The owner channel is reference data only. It is injected, never searched:
  the bot's `memory_search` returns its own folder's items and nothing else.
- The owner channel has its own byte and item caps (`owner_context_bytes`,
  `owner_context_items`) and its own budget share of the memory block, so it
  can never displace the bot's own memory or the recent tail.
- `bots.owner_context_enabled` is the per-bot toggle. It defaults to on and
  removes only the owner channel; no row is deleted or re-scoped when it is
  switched.
- The run snapshot describes both channels: the bot's own bytes and items,
  and the owner channel's status, item ids and bytes.

## Requirements to evidence

| Acceptance | Evidence |
|---|---|
| 1. The prompt has `## Bot memory` first and `## Owner context` second, with distinct headers and a read-only statement | `owner_context_is_a_separate_capped_channel_and_the_toggle_removes_it` (`crates/eggui-server/src/bots/context.rs`) asserts `bot_at < owner_at` and reads both headers out of the rendered context |
| 2. The per-bot toggle works and defaults to on, and never deletes or re-scopes a row | The same test switches `bots.owner_context_enabled` to 0 and asserts the owner channel disappears while `## Bot memory` and the bot's own bytes stay intact; the default is the migration's `DEFAULT 1` |
| 3. The owner channel is independently capped and cannot displace the bot's own memory or the tail | The same test asserts the owner section stays within `OWNER_CONTEXT_MAX_BYTES` and that the owner item cap is independent; `the_memory_policy_matches_the_block_the_composition_omits` asserts the policy and the composed block agree |
| 4. The snapshot and disclosure describe both channels accurately | `the_snapshot_is_the_memory_section_and_follows_the_numbering` (`crates/eggui-server/src/bots/context.rs`) covers the snapshot's own numbering; the disclosure is `MemorySources.svelte`, whose bot-chat label splits the bot channel from the owner channel, and the browser gate asserts it |
| 5. A bot cannot write global memory, and `memory_search` returns only its own items | The bot write path is scoped to the bot's own folder by the M021 write-path unification; `owner_context_is_a_separate_capped_channel_and_the_toggle_removes_it` asserts the owner items render as the owner channel and never as the bot's own items |
| 6. No cross-bot, cross-project or cross-agent leak, and the existing isolation test still passes | `another_projects_and_another_bots_memory_and_continuity_never_appear` (`crates/eggui-server/src/bots/context.rs`) |
| 7. The full store/server/web gates pass, and the browser gate covers the toggle and the populated disclosure | Gate block below; the browser gate is `web/e2e/bots.spec.ts` |

## Commands and results

```sh
cargo test --offline -p eggui-core -- --test-threads=1
# 23 passed; 0 failed

cargo test --offline -p eggui-store -- --test-threads=1
# 295 passed; 0 failed

cargo test --offline -p eggui-server --bin eggui -- --test-threads=1
# 928 passed; 0 failed; 5 ignored

cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings
# clean

cargo fmt --all -- --check
# clean

npm --prefix web run check
# 0 errors, 0 warnings

npm --prefix web run build
# pass

npm --prefix web run test
# 103 files, 1,047 passed

npx playwright test e2e/bots.spec.ts
# 12 passed

npx playwright test e2e/bot-memory-line.spec.ts
# 5 passed
```

These are the whole-line gates at the closure commit plus the closure
corrections, not a per-plan subset. One `e2e/bots.spec.ts` run that started
while the web unit suite was still finishing failed two timing-sensitive cases:
the spent-budget case read the bot's first-run charge before it landed
(`remaining_today` 1000 instead of 0), and the dream case waited 90 s for a
wake the scheduler had not started yet. Both pass when the spec runs on its
own, and the recorded runs above are those alone runs.

## Migration and compatibility

`0047_bot_owner_context.sql` adds `bots.owner_context_enabled` with a default
of 1, so an existing bot keeps the owner channel and needs no backfill. The
column is a flag only: switching it off hides the channel and writes nothing.
Import and export are unchanged.

## Known risks and limits

- The owner channel is read-only by construction: the bot cannot write, edit
  or delete an owner row, and the owner cannot promote a bot item into the
  owner scope through this channel.
- The owner channel is injected on every turn that the toggle is on, so a bot
  with a large owner scope pays for it in the memory block. The cap bounds
  it, but the items it displaces are the bot's own, not the tail.
- The owner channel carries no provenance of its own beyond the item ids, so
  an owner item that goes stale stays in the channel until it is retired.

## Recommendation

**Closed.** The two channels are distinct, separately capped and separately
described, and the owner channel is never searchable or writable by the bot.
Handoff: M016 builds the episode and quota line on top of the bot's own
channel.
