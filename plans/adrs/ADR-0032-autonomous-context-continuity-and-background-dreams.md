# ADR-0032 — Autonomous context continuity and background dream isolation

Status: **accepted**, 2026-11-29. Accepted by owner direction on 2026-11-29; it
authorizes Bots M015–M017 and Chat M010. It does **not** authorize deleting or
rewriting an owner message, an unbounded provider prompt, a new scheduler, or a
model-level memory write.

Related: [ADR-0019](ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) (bots),
[ADR-0025](ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md) (agent
hierarchy), [ADR-0027](ADR-0027-agent-memory-retention-and-autonomous-writes.md)
(agent memory and retention), [ADR-0029](ADR-0029-local-frontend-client-contract.md)
(the client contract), [ADR-0031](ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md)
(long-running bot memory). Research:
[2026-11-29 endless context and background dreams](../research/2026-11-29-endless-context-and-background-dreams.md).

## Context

An autonomous bot is meant to be a chief of staff with an effectively unlimited
conversation. Three properties of the current tree work against that:

1. The composer measures stored user and assistant text against a fixed 900 KiB
   byte budget and reports it as 230,400 "tokens" (`bytes / 4`). It counts
   server-authored wake briefs that the chat hides and that the bot's provider
   path never sends. The alert is advisory, but it is wrong, and the same
   accounting is a real wall for ordinary conversations, leads and subagents.
2. Bot wake and dream turns are stored in the owner's chat branch. A dream's
   brief is hidden by marker, but its assistant answer is a normal chat message.
   The live bot branch holds 349 messages and 1.9 MB, of which 341 are wake
   briefs and only two are owner turns.
3. Compaction installs a bounded deterministic digest and never removes a
   message. It cannot bound storage, per-turn branch loading, or the gauge.

Dreams also retry without backoff: only a completed dream advances
`last_dream_at_ms`, so a failed dream retries on every maintenance pass. The live
data shows 338 `invalid_connection` failures at a five-minute cadence.

## Decision

Accept all six of the following, or reject the ADR. They are one decision because
each depends on the others.

1. **Context accounting is effective, not stored.** The owner-visible context
   measure is the bytes the run will actually send: the composed block for a bot,
   the assembled provider messages for every other run. It is computed by the
   server and exposed through the client contract. A fixed app-wide byte budget
   does not masquerade as a model context window. If a real model window is added
   later, it is metadata on the model, not a second hard-coded constant.

2. **Background turns are not owner chat.** Wake and dream turns write to a
   background transcript that the owner's chat timeline, branch loaders and
   effective-context accounting do not include. The owner's window contains owner
   turns and the bot's answers to them. Background outcomes remain visible in the
   bot's oversight surfaces.

3. **Compaction may close a prefix, never delete it.** Messages covered by an
   installed summary may be marked archived. Archived messages are retained,
   exportable and searchable, but ordinary branch loads, the chat timeline and
   accounting exclude them. No message is deleted or rewritten. The owner can
   inspect the archived transcript.

4. **A closed prefix needs a commitment-preserving summary.** The handoff text
   must carry open commitments, decisions, owners, dates and unresolved
   questions, not only a bounded line digest. A model-assisted summary is
   permitted for this purpose when bounded, reproducible and paired with the
   deterministic digest as fallback.

5. **A background failure backs off.** A dream that cannot start (invalid
   connection, no model binding, no allowance) writes no transcript message and
   does not spend the wake cap. A dream that ran and failed backs off
   geometrically, pauses after a bounded number of consecutive failures, and
   notifies the owner once. Retrying forever every five minutes is not allowed.

6. **Agents compose; they do not concatenate.** A subagent receives its
   constructed context only. A lead receives constructed context plus a rolling
   summary and a bounded tail. No lead or subagent run sends an unbounded stored
   branch, and a handoff carries commitments rather than a transcript.

## Alternatives considered

- **Raise the 900 KiB budget.** Rejected: it moves the wall, does not fix the
  accounting mismatch, and still lets one branch grow without bound.
- **Delete summarized messages.** Rejected: owner data is never deleted, and
  export/search/audit must survive.
- **Keep the summary in place and only filter the UI.** Rejected as the whole
  answer: storage and per-turn load still grow, and the live branch is already
  1.9 MB. Filtering is acceptable only as an interim step in Bots M015.
- **Per-model context windows from provider metadata.** Not available in the
  current model DTOs, and insufficient alone: a correct window does not bound a
  stored branch or a background transcript.
- **A new scheduler or a second server process for background turns.** Rejected:
  the existing scheduler, wake queue and maintenance pass already own this work.

## Consequences

- Two additive schema changes: durable dream failure state on `bots` (Bots
  M015) and an archived-prefix marker with its index (Bots M016). No message is
  removed; existing branches keep working.
- The client contract gains an effective-context measure and a compaction state.
  The composer stops warning on stored bytes.
- Wake and dream writes move to a background transcript. Existing wake messages
  in an owner branch stay where they are; they are covered by the prefix archive
  when compaction next runs, or remain visible until then.
- The dream scheduler gains durable failure state and backoff. A paused dream
  state is owner-visible and needs one notice.
- Leads and subagents stop sending branch history. The agent brief, memory and
  handoff carry continuity.
- Cost: model-assisted summaries consume tokens. They are bounded, use the bot's
  own connection, and fail back to the deterministic digest.

## Compatibility

- Existing databases migrate additively; the archived flag defaults to null, so
  no branch changes shape until a compaction pass archives a prefix.
- Portable export includes archived messages, with the flag, so a round trip
  preserves the distinction or records that the target format cannot express it.
- The client contract is versioned through the generated schema; a client that
  does not know the new field keeps the old stored-bytes measure only if it
  chooses to, and the server remains authoritative.

## Affected subsystems

Bots (M015–M017), Chat (M010), the client contract, memory compaction, and the
autonomy agent hierarchy. No change to provider transport or authentication.
