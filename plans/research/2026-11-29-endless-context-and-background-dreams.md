# Endless context and background dreams: what actually blocks a bot

Research note, 2026-11-29. Not a plan and not an ADR. **No product code was changed.**
Baseline: `feat/reconcile-agent-web-memory-20261122` at `4451755`, schema 54.

Implementation status (2026-11-29): [ADR-0032](../adrs/ADR-0032-autonomous-context-continuity-and-background-dreams.md)
is accepted and the four follow-up plans are implemented at schema 56; see
[Bots M015](../closure/bots/015-status.md), [M016](../closure/bots/016-status.md),
[M017](../closure/bots/017-status.md) and [Chat M010](../closure/chat/010-status.md).
The findings below describe the pre-implementation baseline.

Evidence: source inspection of this checkout plus **read-only** queries against the
live data directory (`~/.local/share/eggui/eggui.sqlite3`) while the locally built
server was running. No provider call, browser run or benchmark was made for this note.

---

## 0. Verdict

| Belief | What the code and data actually show | Judgement |
|---|---|---|
| "The bot is over its context budget." | The composer compares stored user/assistant bytes with a fixed 900 KiB and reports `bytes / 4` = 230,400 "tokens". | **A fixed app heuristic, not a model window.** |
| "The bot cannot generate." | The alert is advisory. The send button does not consult it, and the server skips the byte check for bot conversations. | **Owner turns are not blocked by this error.** Ordinary chats and lead/subagent runs are. |
| "Compaction keeps the bot going." | `bots/compaction.rs` installs a ≤4 KiB deterministic digest at a 200-message / 96 KiB threshold. Messages are never removed. | **It summarizes, but cannot bound the branch, the load or the gauge.** |
| "Dreams run in the background." | A dream is a bot wake; its brief and its assistant answer are stored as messages in the bot's chat branch. | **The dream's answer is a normal chat message.** |
| "A failed dream retries." | Only a completed dream advances `last_dream_at_ms`; a failed dream's trigger stays true. | **No backoff: 338 failures at a five-minute cadence in the live data.** |
| "Every agent level is endless." | Leads and subagents receive their own stored branch history through the non-bot path. | **A real 900 KiB wall with `context_too_large`.** |

---

## 1. Live evidence

Read-only queries against the running server's database:

| Conversation | Messages | Stored content | Owner turns | Bot turns | Wake briefs |
|---|---:|---:|---:|---:|---:|
| twentyracoons `8b14f656` | 349 | 1,904,598 B | 2 | 6 | 341 |
| sweatpants `a2634c05` | 50 | 249,513 B | 24 | 26 | 9 |

- Dream wakes: **344** total, **338 failed**, 6 completed. Every failure is
  `invalid_connection` ("Check the connection URL and settings.").
  Failed attempts are spaced five minutes apart (03:01, 03:06, 03:11, … on 22 Nov).
- Compaction state for `8b14f656`: version **18**, summary **789 B**,
  watermark `64a7683f`, last updated **2026-11-22 03:06**.
- After the current build started, one dream completed at **2026-11-29 21:21:10**
  and the branch grew by **2 messages** — the wake brief plus the dream's answer.
- The bot is `active` with a valid model key, so the historical connection
  failures are not the current state; the bloat they produced remains.

The branch is 1.9 MB, and **341 of its 349 messages are server-authored wake
briefs** that the chat hides. The owner wrote two turns.

---

## 2. The two provider-context paths

### 2.1 Bot owner turns are already bounded

`bot_owner_messages_for_provider` states and implements the M008 design:
"the stored branch is never sent as history. One composed block carries the
summary, the bounded tail, the continuity note and memory; the owner's current
message is the final user message."
(`crates/eggui-server/src/main.rs:7408-7495`.)

The composed block is capped at **96 KiB for chat and 68 KiB for wakes**
(`crates/eggui-server/src/bots/context.rs:22-24, 134-135`). A bot owner turn
therefore sends a bounded prompt no matter how large the stored branch is.

### 2.2 Ordinary chats, leads and subagents send the branch

`branch_messages_for_provider` iterates every stored user/assistant message and
appends it to the provider list (`crates/eggui-server/src/main.rs:7499-7627`).
There is no summary substitution for an ordinary-chat prefix. Leads and
subagents use this same path for their own conversation branch, in addition to
their constructed agent context (`crates/eggui-server/src/agents.rs:2189-2357`).

The server guards that path: if the assembled message list exceeds
`MAX_CHAT_CONTEXT_BYTES = 900 * 1024` (`main.rs:91`), a **non-bot** run fails
with `context_too_large` and "This branch exceeds the 900 KiB context budget"
(`main.rs:15414-15431`, `context_exceeds_budget` at `main.rs:16755-16759`).
There is no truncation and no HTTP rejection at run creation; the run is
accepted, then fails.

### 2.3 Wakes write their brief into the branch

A wake brief is stored as the `user` message of the wake run. The chat hides it
by marker: `isWakeBrief` / `visibleMessages` filter the first line
`[bot-wake-brief]` (`web/src/lib/wake-brief.ts:21-33`,
`crates/eggui-server/src/bots/brief.rs:32`). The model still reads it as its
instructions, and the branch still stores it.

### 2.4 Two gates, two numbers, neither a model window

| Gate | Measure | Where | Effect |
|---|---|---|---|
| Client composer | JSON of stored user+assistant messages, UTF-8 bytes; `ceil(bytes/4)` tokens; fixed 900 KiB | `web/src/lib/app-state.svelte.ts:726-748`, `Composer.svelte:334-336` | Shows the 230,400 warning; **does not disable send** (`canSend` omits context, `app-state.svelte.ts:749-755`) |
| Server | Serialized `ChatMessage` list, 900 KiB | `main.rs:91, 15414`, `16755` | Fails **non-bot** runs with `context_too_large` |

There is no per-model context-window data in the client or provider model DTOs
(`crates/eggui-core/src/client_api_dtos.rs:75-89`,
`crates/eggui-integrations/src/openai.rs:224-239`). The same 900 KiB budget
applies to every model.

---

## 3. Why the bot shows 230,400 and why it is not the provider's limit

`contextLimitBytes` is hard-coded to `900 * 1024`; `contextTokenLimit` is
`ceil(bytes / 4)` = **230,400**. The client counts every stored `user` and
`assistant` message, including the 341 hidden wake briefs. With 1.9 MB of stored
text it reports roughly 476k "tokens".

The prompt a bot turn actually sends is the composed block (≤96 KiB), the
instructions, the current owner message and the few preambles. The 230,400
figure is therefore an **accounting artifact of counting text the run never
sends**. It is also a bytes/4 heuristic, not a tokenizer, and it excludes
system prompts, tool definitions, attachments and server-added memory.

Because the send button ignores it and the server skips the check for bots, the
warning does not stop a bot turn today. It is still wrong, alarming, and it
hides the places where the same accounting *is* enforced: ordinary
conversations and every lead/subagent run.

---

## 4. Compaction today

- Bot-only. `compaction::run` iterates `list_bots()` and compacts each active
  bot's conversation (`crates/eggui-server/src/bots/compaction.rs:61-70`).
  Nothing compacts an ordinary conversation or a lead/subagent branch.
- Thresholds: more than **200 messages** or **96 KiB** since the installed
  watermark (`compaction.rs:14-18, 122-130`).
- Output: a **deterministic digest**, explicitly "never pretends to be a model
  summary": it carries up to 2 KiB of the previous summary and appends bounded
  recent lines, capped at **4 KiB** (`compaction.rs:22-26, 136-186`).
- It installs a watermark (`through_message_id`) through the store's drift
  guard and never rewrites or deletes a message (`compaction.rs:79-118`).
- The bot composition consumes that summary and a bounded tail
  (`bots/context.rs:336-363, 413-425`). The memory worker can also write a
  per-branch summary with a watermark (`memory_worker.rs:688-710, 852-900`),
  but ordinary history assembly does not use it.
- Consequence: compaction **cannot reduce the stored branch** (1.9 MB), the
  per-turn load of the branch, or the client gauge. It only changes the text the
  bot's composed block includes.

---

## 5. Dreams and wakes in the owner's chat

- Triggers: the daily dream hour, a newer compaction summary, or twelve
  completed wakes; at most one dream per hour
  (`crates/eggui-server/src/bots/dream.rs:19, 44-83`).
- Only a **completed** dream advances `last_dream_at_ms`. The doc comment says
  so explicitly: "A dream that actually ran and failed is still retried, because
  its trigger stays true until a dream completes" (`dream.rs:112-120`). A failed
  run therefore retries on every maintenance pass, forever. The live data shows
  338 `invalid_connection` failures at a five-minute cadence.
- Each wake stores its brief as a `user` message in the bot's branch. The chat
  hides the brief by marker, but the run's **assistant answer is a normal chat
  message**. A completed dream therefore adds one hidden brief and one visible
  answer to the owner's window. The newest dream added exactly those two.
- There is no dream-specific transcript, branch or table. Wakes, dreams, owner
  turns and bot replies share one branch (`messages.conversation_id`).

---

## 6. What the product behaviour requires

### 6.1 One effective-context measure, used by client and server

The composer must not gate on stored text. It needs the bytes the run will
actually send:

- **Bot conversations:** the composed block size (server-known, ≤96 KiB) plus
  the draft, preambles and current message. The bot path already computes this.
- **Ordinary chats and agents:** the same assembled `ChatMessage` list the
  server checks, or the same computation exposed by the server.
- **Minimum interim fix:** mirror `isWakeBrief` in `contextBytes`, so hidden
  briefs stop counting, and skip the warning for bot conversations.
- The gauge should read "effective context" and explain that earlier turns are
  summarized, not "shorten or edit this branch".

### 6.2 A background transcript, separate from the owner's chat

Dream and wake turns need a home that is not the owner's chat branch:

- a dedicated bot branch/kind for background runs, or
- a wake/background message table that the chat never loads, or
- at minimum a message `kind`/run link so the timeline, the composer count and
  the context loaders can all exclude background turns.

The owner's window should contain owner turns and the bot's answers to them.
Dream output belongs in the bot's activity/wake/proposal surface, where the
oversight panels already live.

### 6.3 A failure policy for dreams

- Back off after a failed dream (for example 5 m, 15 m, 1 h, 6 h), instead of
  retrying every pass.
- Stop after a bounded number of consecutive failures, pause dreams, and tell
  the owner once — do not spend the wake cap or grow the branch on each attempt.
- Do not write a brief or an assistant message when the run cannot start
  (invalid connection, no model binding, no allowance). The current comment
  already treats "could not start" differently from "ran and failed"; extend
  that to store nothing for the former and back off for the latter.
- Optionally cap dreams per bot per day.

### 6.4 A closed prefix, not only a summary

A summary alone cannot bound storage, load time or the gauge. Once a summary's
watermark is installed, the covered messages should become a **closed prefix**:
retained for audit/export/search, excluded from ordinary branch loads, from the
chat timeline and from effective-context accounting. This is a schema change
(an archive flag or an archive table) and must preserve "never delete owner
messages".

### 6.5 A summary that preserves commitments

The current 4 KiB digest is deterministic and safe, but it is not a
chief-of-staff handoff. The summary that survives a closed prefix must carry
open commitments, decisions, owners, dates and unresolved questions. Options:
model-assisted summarization over the closed segment with a bounded prompt and
strict output cap (with the deterministic digest as fallback), or a structured
extraction that reuses memory/continuity. The summary must be reproducible for
tests.

### 6.6 Agent-level continuation

Leads and subagents send their own branch history through the non-bot 900 KiB
path. Two changes are needed:

- **Subagents:** they are single-assignment and already receive a constructed
  context. Do not also send their branch history; compose their context and let
  the report/handoff carry the result.
- **Leads:** they persist across wakes. Send the constructed agent context plus
  a rolling lead summary and a bounded tail, not the full branch. Add a
  compaction/handoff step at wake or task boundaries.
- Handoffs are already bounded (reports 32 KiB, summaries/answers 16,000 chars,
  `crates/eggui-store/src/agents.rs:1024-1055, 1228-1250`); the parent brief
  should carry the latest reports, not the whole chain.

### 6.7 Observability

Surface, separately from the chat: effective context per run, last compaction
(version, watermark, bytes), background wake/dream outcomes, and dream failure
state. Most of these already exist in the bot panels; they need the effective
measure and the background separation.

---

## 7. Options considered

| Decision | Option A | Option B | Option C |
|---|---|---|---|
| Gate accounting | Exclude hidden wake briefs only (smallest) | Server-reported effective context per conversation (accurate) | Per-model context windows from provider metadata (largest; metadata is not present today) |
| Dream storage | Separate background branch | Archive table for background messages | Message `kind` + filtering everywhere |
| Summary generation | Keep the deterministic digest | Model-assisted summary with a strict cap | Hybrid: deterministic base plus optional model enrichment |
| Closed prefix | Archive flag on `messages` | Separate archive table | New branch per segment |

Recommendation: **B for the gate, A for dream storage first (with C as the
small interim filter), hybrid for summaries, archive flag for the prefix.**
Server-reported effective context is the only option that cannot drift from what
the run sends. A separate background branch is the cleanest isolation and
reuses the existing branch machinery.

---

## 8. Candidate plans (not authorized)

1. **P1 — Unblock and separate (small additive schema 55 for dream failure
   state).** Effective-context accounting for
   bot conversations; exclude wake briefs from the interim client count; move
   dream/wake turns out of the chat timeline; add dream backoff, a
   consecutive-failure pause and one owner notice; stop writing a brief when a
   wake cannot start. Acceptance: the 1.9 MB bot conversation shows effective
   usage under 100 KiB and sends; a completed dream adds no chat message; a
   failed connection produces bounded attempts.
2. **P2 — Closed-prefix compaction (schema).** Archive the covered prefix,
   bound the branch loader, keep the summary as the handoff, and make compaction
   trigger on effective context as well as message count. Acceptance: a bot
   branch can exceed 5 MB while per-turn load time and prompt size stay bounded;
   archived turns remain searchable and exportable.
3. **P3 — Agent continuity.** Stop sending branch history to subagents; give
   leads a rolling summary + tail; add a compaction/handoff step at wake or task
   boundaries. Acceptance: a long lead task chain never fails with
   `context_too_large`, and each handoff carries the open commitments.
4. **P4 — Human conversation continuity.** Apply summary-plus-tail assembly and
   a compact affordance to ordinary chats, with the same archive semantics.
   Acceptance: an ordinary conversation can continue past 900 KiB of stored
   text without losing its earlier commitments.

A new **ADR-0032 (autonomous context continuity and background dream
isolation)** should authorize: automatic background compaction, an archived
prefix that is retained but not loaded, effective-context accounting, a
background wake/dream transcript, and dream failure backoff. It must state that
owner messages are never deleted or rewritten.

---

## 9. Non-goals and risks

- No deletion or silent rewriting of owner messages; no loss of export/search.
- No unbounded provider context: the provider prompt stays capped.
- Model-assisted summaries add cost and latency; they must be bounded,
  reproducible and fail back to the deterministic digest.
- Dream backoff must not silently stop the bot's memory maintenance; the owner
  needs one clear notice.
- The cursor/gauge must not be "fixed" by raising 900 KiB; that only moves the
  wall.
- Archived-prefix semantics affect portable export and branch editing; both
  need explicit tests.

---

## 10. What was not verified

- A bot owner turn at the current 1.9 MB branch was not exercised end to end;
  the code path skips the budget check, but this note did not send one.
- The agent builder's exact behaviour at its 16 KiB cap was not exercised.
- Provider model context windows are not present in the app's model schema, so
  per-model fit was not measured.
- The cost and latency of model-assisted summarization were not benchmarked.
