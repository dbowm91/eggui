# Bots M014 — Continuity drift guard

Status: **ready**. No schema. Repository baseline `fd9f245`, schema 46.
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
Applicable decisions: [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md), [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md).
Related closed work: [Bots M012](012-continuity-durability-and-wake-recall.md), [Bots M013](013-dream-memory-proposals.md), [Memory M008](../memory/008-consolidation-and-summary-drift.md).
Primary class: quality.

## 1. Objective

Stop a dream from replacing a continuity note with a same-sized note that drops the names, years, and identifiers the bot is supposed to keep. The size guard already refuses a collapse to under half. It does not refuse a rewrite that keeps the byte count and loses the facts. Reuse the summary drift rule. Do not let the model disable it.

## 2. Readiness and dependencies

HARD: Bots M012 and Memory M008 closed. `set_bot_continuity` already rotates `previous_continuity`, increments `continuity_version`, and refuses a shrink below half when the installed note is at least the floor and `allow_shrink` is false (`crates/eggui-store/src/lib.rs`, `set_bot_continuity`).

INTERFACE: the distinctive-token rule in the summary drift guard (capitalised words, four-digit years, alphanumeric identifiers of four or more characters). The dream brief in `crates/eggui-server/src/bots/brief.rs`.

SOFT: Memory M011. Episode text is that plan's job. This plan does not change episode writers.

OPERATIONAL: none.

## 3. Inspected current-state evidence

- `set_bot_continuity` rejects a note over 8,192 bytes, rotates the previous note in the same statement, and refuses a proposed note whose length times two is still below the installed length when the installed note is at least the shrink floor and `allow_shrink` is false. A refusal increments `continuity_refusals` and leaves the installed note.
- The dream brief tells the model about that size rule and about `allow_shrink=true`. A same-length rewrite that drops every proper noun is not refused.
- Summary drift already rejects a replacement that drops two or more distinctive tokens present in both the previous summary and an active memory in the same scope. Continuity does not use that rule.
- Dreams still cannot write memory. They propose, and the owner applies. This plan does not add an auto-apply path.
- Quarantine review already has an owner route and a console loader. No new review surface is required.

## 4. Invariants and non-goals

Invariants:

- The installed note remains when a drift check refuses. `previous_continuity` is not rotated on a refusal.
- The model tool cannot pass a flag that skips the distinctive-token check. If `allow_shrink` exists on the tool schema, it continues to mean only the size exception, and only the owner HTTP surface may set it. Confirm the schema during implementation; do not add a model-facing bypass.
- A refusal does not fail the dream wake. The dream records the refusal and keeps the previous note, as a rejected summary update already does.
- No memory row is written by the continuity check.
- The 8 KiB cap and the size shrink guard stay.

Non-goals:

- A model call to judge the note.
- Rewriting episode bodies. Memory M011 owns that.
- Auto-applying proposals, or promoting quarantine.
- A second continuity field for "failures". The note itself must keep the identifiers; the dream brief may tell the model to keep open loops and repeated failures, but the enforceable check is the token guard, not a prompt.
- Changing dream cadence, the token cap, or the lease.

## 5. Expected changes

Store: `set_bot_continuity` applies the M008 distinctive-token check against the installed note and the bot folder's active memories before the size check. Two or more dropped tokens refuse, increment `continuity_refusals`, and return the existing shrink-refused style of error with a distinct code `continuity_drift_refused`. No rotation.

Server: the dream brief states that a rewrite which drops names, years, or identifiers already in the note will be refused, and that `allow_shrink` does not override that refusal. The tool handler passes `allow_shrink=false` unless the caller is the owner HTTP route.

No migration. `continuity_refusals` already exists.

## 6. Ordered work packages

1. Store check and tests, including "same length, dropped tokens" and "tokens not present in an active memory are not protected."
2. Tool and owner-route split for `allow_shrink`. The model path cannot skip the token check.
3. Dream brief text. No new tool.
4. Docs and closure.

## 7. Crash, cancel, error and concurrency semantics

The check and the refusal counter commit in the existing immediate transaction. A crash leaves the installed note. Two dreams cannot rotate the note between the check and the write because the transaction holds the row. A refused dream still settles; `last_dream_at_ms` follows the existing dream-completion rule and is not cleared by a continuity refusal.

## 8. Migration and compatibility

No migration. Existing notes are not rewritten. An owner edit through the HTTP route may set `allow_shrink` for the size rule only. Import of a continuity note does not run the drift check; import already replaces the row as a restore.

## 9. Focused tests

- A 1,000-byte note that drops two identifiers present in the note and in an active bot-folder memory is refused, and the installed text is unchanged.
- A rewrite that keeps those tokens and shrinks by less than half is accepted.
- A model tool call with `allow_shrink=true` still receives `continuity_drift_refused`.
- An owner HTTP call may shrink under the size rule and still cannot drop the protected tokens unless a separate owner confirmation is added. Do not add that confirmation in this plan; the owner route also keeps the token guard.
- A dream whose continuity update is refused still completes and does not write a memory row.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-store -- --test-threads=1
cargo test --offline -p eggui-server -- --test-threads=1
```

No web change is required. If the continuity panel already shows `continuity_refusals`, a unit test that the count increments is enough. Do not add a panel for this plan.

## 11. Documentation

`architecture/bots.md` states that continuity has both the size shrink guard and the distinctive-token guard, and that the model cannot bypass either. `architecture/memory.md` is unchanged except a cross-reference if it mentions continuity.

## 12. Acceptance criteria

1. A same-sized rewrite that drops two protected tokens is refused and does not rotate `previous_continuity`.
2. The model cannot disable the token guard.
3. No memory write, no schema change, no dream auto-apply.
4. The size guard still refuses a collapse below half.

## 13. Stop conditions

Stop if the token rule needs a new table, a model call, or an exception the dream tool can set. Stop if enforcement would require parsing the note as instructions. The note remains reference text.

## 14. Closure and handoff

Closure record: `plans/closure/bots/014-status.md`. Memory M011 remains the plan for episode content. This plan does not make embeddings more or less authorized.
