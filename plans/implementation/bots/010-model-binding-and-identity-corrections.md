# Bots M010 — Bot identity and lifecycle corrections: an explicit model binding, one live profile note, and a single delete path

Status: **closed**, 2026-11-14 — see [the closure record](../../closure/bots/010-status.md). Corrective pass for three small items in the inventory: the
implicit model binding recorded in [the M003 closure record](../../closure/bots/003-status.md),
the appending profile memory recorded in [the M001 closure record](../../closure/bots/001-status.md),
and the generic-delete path recorded in the same record.

Repository baseline: `1ddadd3` with the uncommitted Bots M001–M004 working tree
(schemas 26–29). Preserve all of it; this plan is additive.

Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md). Applicable ADRs:
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md). Process:
[planning process](../../003-planning-process.md) §5.

Primary class: correctness and product clarity.

## 1. Objective

Make the bot's model binding visible and changeable by the owner instead of an
invisible side effect of the first message; keep exactly one live profile note
per bot when it is renamed; and make the bot delete route the only path that
removes a bot, so a generic conversation delete can never leave workspace files
behind.

## 2. Readiness and dependencies

HARD: Bots M001 closed (bots table, lifecycle routes) and Bots M003 closed (the
model binding is written by the first owner run and read by wakes).

INTERFACE: `bots.model_connection_id`/`model_id` (schema 28) and the owner-run
write path in `main.rs`; `bots/mod.rs:207–255` PATCH fields; `set_bot_name`
(`crates/eggui-store/src/lib.rs:4102` region, the profile insert around
`:4195–4235`); `DELETE /api/v1/conversations/{id}` and the M002
`bot_conversation_locked` guard pattern; `bots::delete` (workspace stop and file
removal); `web/src/lib/components/bots/BotsSettings.svelte` and the model picker
used by the composer.

SOFT: M008's Context panel lives in the same Settings block; M007's unmetered
count is additive.

OPERATIONAL: two provider connections with distinct models; a bot with a bound
model and one without; a live coding workspace for the delete test.

## 3. Inspected current-state evidence

- The bot stores its model pair and a wake reuses it, but the only way to set it
  is to send an owner message in the bot conversation (`main.rs` owner-run write
  path). `BotRecord` does not expose the pair and no route accepts it, so an
  owner cannot see which model a wake will use or change it without chatting.
- `set_bot_name` inserts a new `kind='profile'` memory every time it succeeds
  (`lib.rs:4195–4235`); the previous note stays `active`. The M001 closure
  records this and bounds it to three calls per run, but a rename loop still
  accumulates contradictory "this bot's name is …" facts.
- Deleting the bot's conversation through `DELETE /api/v1/conversations/{id}`
  cascades the bot row and the hidden folder but does not stop the coding
  workspace or remove its files; the bot delete route is the only path that
  does. The M001 closure records this, and the M002 plan added
  `bot_conversation_locked` for folder moves and folder deletes but not for
  conversation deletion.
- The web Settings Bots block already renders the budget editor, the wake panel
  and the memory panel; a model row fits the same pattern.

## 4. Invariants and non-goals

Invariants: a bot has at most one live profile note; a rename supersedes the
previous note with `valid_to_ms` and `superseded_by`, never deletes it; the model
pair is either both set or both null; only an existing provider connection can be
bound; a wake still refuses with `no_model` when nothing is bound; the generic
conversation delete refuses a bot conversation (`bot_conversation_locked`); the
bot delete route remains the only path that stops the workspace and removes its
files; no secrets are exposed (a connection id and a model id are not secrets).

Non-goals: per-wake model overrides; model fallback chains; changing the
provider connection itself from the bot surface; deleting profile notes;
multi-model routing; changing the wake brief.

## 5. Expected changes

Server:

- `BotRecord` gains `model_connection_id` and `model_id` (nullable).
- `PATCH /api/v1/bots/{id}` accepts the pair. Validation: both present or both
  absent (`invalid_model_binding`), the connection must exist
  (`connection_not_found`), the model id is 1–200 characters
  (`invalid_model_binding`). The route does not require the model to appear in a
  live discovery list, so an offline owner can still pin a known id.
- `DELETE /api/v1/conversations/{id}` refuses a bot conversation with 409
  `bot_conversation_locked` and a plain sentence pointing at the bot delete
  action. The bot delete route keeps calling the store directly and is
  unaffected.
- `set_bot_name` supersedes: inside the existing transaction, the live profile
  note for the bot folder (`kind='profile'`, `status='active'`, title
  `Bot name`) is updated with `status='superseded'`, `valid_to_ms=now` and
  `superseded_by=<new id>` before the new note is inserted.

Web:

- The Settings Bots row gains a "Model" line: the bound connection and model, or
  "No model bound yet — send the bot a message or choose one here." A picker
  reuses the composer's connection/model discovery; Save PATCHes the pair.
- The bot chat header's Details shows the same binding read-only.
- The delete confirmation for a bot conversation is unreachable because the bot
  surfaces do not offer it; the API guard is the backstop.

## 6. Ordered work packages

- WP1 — `BotRecord` fields and the PATCH validation.
- WP2 — The conversation-delete guard.
- WP3 — Profile-note supersession in `set_bot_name`.
- WP4 — Settings model row and picker; Details read-only line.
- WP5 — Tests and docs.

## 7. Crash, cancel, error and concurrency semantics

A PATCH that changes the pair is last-write-wins and takes effect on the next
wake. A wake claimed concurrently with a binding change uses the pair read at
claim time; that is correct and needs no lock. A rename that supersedes and then
fails leaves the transaction rolled back, so the previous note stays live. A
conversation delete refused by the guard changes nothing. The bot delete route
still retires first and leaves the bot retired if the workspace stop fails.

## 8. Migration and compatibility

No schema change: both model columns exist since schema 28 and the memory
supersession fields exist since schema 17. `BotRecord` grows two fields; the web
type treats them as optional. Existing bots keep their binding and simply start
showing it. A bot with no binding keeps the `no_model` wake skip.

## 9. Focused tests

- PATCH sets and clears the pair; a half pair is refused; an unknown connection
  is refused; the wake uses the new pair; a cleared pair skips with `no_model`.
- Rename twice: exactly one live profile note, the older one superseded with
  `valid_to_ms` and `superseded_by`, both rows retained.
- `DELETE /api/v1/conversations/{id}` refuses a bot conversation with
  `bot_conversation_locked` and still deletes an ordinary chat.
- The bot delete route removes the workspace directory and the rows.
- The Settings row renders the bound pair and the empty state; Save round-trips.

## 10. Broad tests and verification commands

`cargo fmt --all -- --check`; `cargo clippy --workspace --all-targets -- -D
warnings`; `cargo test --workspace --all-targets -- --test-threads=1`;
`npm --prefix web run check`; `npm --prefix web run test`; `npm --prefix web run
build`; the bots browser gate for the model row. Restart evidence: the binding
survives and the next wake uses it.

## 11. Documentation

`architecture/bots.md` gains the explicit binding rule and the single-delete-path
rule; the M001 and M003 closure records gain correction notes; the roadmap and
registry are updated.

## 12. Acceptance criteria

The owner can see and change the model a wake will use; a bot with no binding
still refuses to wake; a rename leaves one live profile note and a superseded
history; deleting a bot conversation through the generic route is refused, and
the bot delete route removes the workspace files; no secret appears in any
payload.

## 13. Stop conditions

Stop for a model binding that can be half-set, a wake that runs on an unbound
model, two live profile notes, a generic delete that removes rows without the
workspace, or a connection credential crossing the frontend boundary.

## 14. Closure and handoff

Closure requires `plans/closure/bots/010-status.md` with the requirements-to-
evidence matrix, exact commands, a browser capture of the model row, restart
evidence for the binding, and known risks. Then update the roadmap and registry
and close the corrective line.
