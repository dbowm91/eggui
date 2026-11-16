# Bots M013 — closure record

Status: **closed.**

Implementation work is in the working tree; **no commit was made** during this
line of work. Schema moved 35 → **36**. No retrieval, ranking, budget or dream
cadence change.

Plan: [Bots M013](../../implementation/bots/013-dream-memory-proposals.md).

## Implementation scope

- Migration `0036_memory_proposals.sql` adds the `memory_proposals` queue: the
  action (`supersede|merge|promote`), the optional target with `ON DELETE SET
  NULL`, the candidate fields, the verbatim `evidence_quote`, the message it
  resolved to, its `evidence_role`, the rationale, `requires_owner`, a status
  (`pending|applied|rejected|expired`), the content hash and the resolution
  columns. A partial unique index makes a repeated candidate coalesce while it is
  pending; the folder and bot foreign keys cascade.
- `Store::create_memory_proposal` validates the action, the target's presence
  (required for the two replacing actions, forbidden for `promote`), the
  candidate bounds and the 50-pending cap, then coalesces or inserts.
  `list_memory_proposals`, `memory_proposal`, `pending_memory_proposal_count`,
  `apply_memory_proposal`, `reject_memory_proposal` and `expire_memory_proposals`
  complete the queue.
- `apply_memory_proposal` is one immediate transaction: the proposal must be
  pending, a protected target needs `confirm_protected`, the target must still be
  an active memory in the bot's folder, the new row is inserted with origin
  `inferred`, the target is superseded with a validity end and `superseded_by`
  (`contradicted` for a supersession, `duplicate` for a merge) and the proposal is
  marked applied. **No statement in the path deletes or rewrites a memory.**
  Assistant-derived evidence cannot displace owner evidence even with
  confirmation.
- `crates/eggui-server/src/memory_quote.rs` holds the one quote rule —
  `transcript_segments`, `normalize_quote`, `quote_is_verbatim`, `resolve_quote`
  and the taint-aware `Transcript` — shared by extraction and the new tool. The
  brief exclusion (Memory M009) lives there, so a proposal cannot quote one.
- `memory_propose` is advertised only in bot runs (`ToolAvailability`), with a
  closed argument shape and a four-per-run cap. The handler resolves the quote
  against the run's own branch, applies the same taint rule as extraction (an
  assistant-only tainted quote is refused), checks the target is an active memory
  in this bot's hidden folder, flags a protected target and creates a pending row.
  The result states that nothing was written.
- Dream and wake wording: the dream now says "propose the supersession with
  `memory_propose` … Do not claim you changed memory", and the wake closing rule
  gains one bounded sentence about proposing a durable fact.
- Owner routes: `GET /api/v1/bots/{id}/memory-proposals?status=…` (which expires
  stale proposals first and enriches each row with its target's current title,
  content and status), `POST …/{proposal_id}/apply` with optional
  `{confirm_protected:true}`, and `POST …/{proposal_id}/reject` with an optional
  note. Apply re-resolves the stored quote against the current branch, so a
  deleted or edited message fails as `quote_unresolved`.
- The bot maintenance pass expires proposals whose target vanished, and the Memory
  panel gained a `BotMemoryProposals` section with a status filter, the candidate,
  the target it replaces, the quote and evidence role, the rationale, a protected
  badge and Apply/Reject. Applying a protected target asks through the shared
  confirmation dialog.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| Applying supersedes without deleting and keeps both rows | `tests::applying_a_proposal_supersedes_the_target_without_deleting_it` |
| A repeated candidate coalesces | same test |
| Applying twice is refused | same test (`proposal_resolved`) |
| A protected target needs confirmation; reject changes nothing | `tests::a_protected_target_needs_confirmation_and_reject_touches_no_memory` |
| A promotion inserts one row; a deleted target expires | `tests::a_promotion_inserts_one_row_and_a_deleted_target_expires_the_proposal` |
| The queue is capped and cascades with the bot | `tests::pending_proposals_are_capped_and_cascade_with_the_bot` |
| Schema 36 upgrades a populated schema-35 database | `tests::memory_proposal_schema_36_upgrades_a_populated_schema_35_database` |
| The tool is bot-only and refuses an invented, brief or foreign quote | `tests::memory_propose_is_bot_only_and_refuses_a_brief_quote_or_a_foreign_target` |
| The tool queues a pending proposal and the owner applies it | `tests::memory_propose_queues_a_pending_proposal_and_the_owner_applies_it` |
| The routes list, refuse an unconfirmed apply, apply and reject | `tests::the_memory_proposal_routes_apply_and_reject_with_confirmation` |
| The dream brief proposes instead of claiming a write | `bots::brief::tests::a_dream_brief_instructs_reconciliation_and_continuity_without_inventing_facts` |
| The panel shows the queue, the quote, the protected badge, apply, reject and the filter | `bot-memory-proposals.test.ts` (8 tests) |
| The browser shows the proposal, the unchanged memory, the confirmation and the applied filter | `bots.spec.ts` "a dream proposes a memory change that the owner applies or rejects"; screenshots `19-bot-memory-proposal.png`, `20-bot-proposal-applied.png` |

## Security matrix

| Attempt | Result |
|---|---|
| Quote a sentence nobody said | refused: "That quote is not in this conversation" |
| Quote a `[bot-wake-brief]` planted token | refused: the brief is not in the transcript (Memory M009) |
| Quote the bot's own assistant turn | refused: the taint rule marks it, and an assistant-only quote never grounds a proposal |
| Target another bot's memory | refused: "belongs to another project or another bot" |
| Target global memory | refused by the same scope check (`scope != project`) |
| Apply a protected target without confirmation | `409 proposal_needs_confirmation`, nothing written |
| Apply a resolved proposal | `409 proposal_resolved` |
| Apply after the target was deleted | `409 proposal_target_missing`; the maintenance pass marks it `expired` |
| Apply after the quoted message was edited or deleted | `409 quote_unresolved` (the route re-resolves the quote) |
| Auto-apply by a model, wake, dream or background job | no such path exists; only the owner route calls `apply_memory_proposal` |

## Browser evidence

`bots.spec.ts` creates a bot, seeds one project memory, sends an owner sentence
that the fixture provider will quote, and dreams. The dream writes a continuity
note and then calls `memory_propose` with a `supersede` for that memory. The test
asserts the pending proposal shows the candidate, the target it would replace, the
quote and the protected badge; that the target is still `active` and there is
still one memory; that applying asks "Replace a protected memory?"; that after
confirming the target is `superseded` and a new `active` row exists; and that the
Applied filter shows the resolved proposal.

The gate ran on ports 4283–4286 because an unrelated SSH tunnel holds 4173 and a
pre-existing dev server holds 4275/4276. The fixture provider gained a
`memory_propose` round on the second dream tool call and reads the target id from
a `[target=<uuid>]` marker in the owner's sentence.

## Migration impact

Schema 35 → 36. The upgrade test builds a populated schema-35 database with one
bot, its hidden folder and one memory, opens it, and asserts `user_version = 36`,
`integrity_check` passes, `memory_proposals` and its pending dedupe index exist,
the existing memory survives and the queue starts empty. A downgrade is refused by
the existing version check.

## Commands executed

```text
cargo fmt --all -- --check                                      -> clean
cargo clippy --workspace --all-targets -- -D warnings           -> clean
cargo test --workspace --all-targets -- --test-threads=1
  -> 920 passed, 0 failed (14 core, 27 integrations, 684 server, 195 store)
npm --prefix web run check                                      -> 0 errors, 0 warnings
npm --prefix web run test                                       -> 69 files, 844 tests passed
npm --prefix web run build                                      -> success (pre-existing chunk warning)
cargo build -p eggui-server --features test-fixtures            -> success
cd web && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 \
  EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 \
  npx playwright test e2e/bots.spec.ts -g "dream proposes a memory change"
  -> 1 passed (14.9s), chromium, one worker
```

## Divergences from the plan

- The plan's schema does not carry `evidence_role`; the table does, because the
  panel shows whether a proposal rests on owner or assistant evidence and because
  apply needs the role the quote resolved to.
- `merge` records `superseded_reason='duplicate'` rather than the plan's single
  `contradicted`. Both are existing vocabulary; a merge is a duplicate, not a
  contradiction.
- The proposal handler applies the extraction taint rule (an assistant-only
  tainted quote is refused), which the plan's invariant list does not spell out.
  It follows from Memory M009's "a wake's prose is not evidence" and is the only
  way the rule is enforced for proposals.
- The plan asked for the quote helpers to move to a shared module "or make them
  `pub(crate)`"; they moved, together with `transcript_segments` and the
  `Transcript` wrapper, into `memory_quote.rs`.
- `apply` re-resolves the quote on the route rather than in the store, because the
  store has no transcript. The store still re-checks the target's status and scope
  inside the apply transaction.
- The plan's browser gate mentions the memory manager's Superseded filter; the
  gate asserts the superseded row through the memories API instead, because the
  manager's filter is a separate surface already covered by the Memory line.
- The panel is a sibling component inside the Memory panel rather than inline
  markup; the panel's open state loads both the note and the queue.

## Known risks

- Proposals are local review state and are not in the portable export, so an
  export/import loses pending proposals. This is recorded in `architecture/memory.md`.
- The owner must review them; a proposal is never applied automatically, so a bot
  that proposes well still needs the owner to act.
- The dream can be wrong about what is worth proposing. The quote and scope checks
  prove the sentence exists and the target is in scope; they do not prove the
  proposal is a good idea.
- The quote must resolve to a message in the run's own branch, so a dream cannot
  propose a fact it learned from a memory alone. That is deliberate — a memory is
  not evidence for a new memory — but it limits what a dream can propose.
- `expire_memory_proposals` runs on the five-minute pass and on the list route. A
  proposal whose target was deleted between those points still lists as pending
  until one of them runs; applying it fails closed.
- The pending cap is per bot, not per day. A bot that proposes fifty times in one
  dream keeps the queue full until the owner resolves some.
- The e2e harness still shows a spurious "EggUI could not connect to the
  provider." toast during bot gates; it appears with no failed run and is a
  fixture artifact, not a milestone defect.
