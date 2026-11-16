# Bots M012 — closure record

Status: **closed.**

Implementation work is in the working tree; **no commit was made** during this
line of work. Schema moved 34 → **35**. No retrieval-weight, budget or dream
cadence change.

Plan: [Bots M012](../../implementation/bots/012-continuity-durability-and-wake-recall.md).

## Implementation scope

- Migration `0035_bot_continuity_history.sql` adds `previous_continuity`,
  `previous_continuity_at_ms` and `continuity_refusals` to `bots`. Additive:
  existing bots read `NULL`, `NULL`, `0`, so the first write after the upgrade has
  nothing to shrink from.
- `Store::set_bot_continuity(id, text, allow_shrink)` is one immediate
  transaction. It reads the current note, applies the shrink guard, and otherwise
  rotates `continuity` into `previous_continuity` with the row's previous
  `updated_at_ms`, writes the new text and increments `continuity_version`.
  SQLite evaluates every right-hand side against the pre-update row, so the text
  and its timestamp rotate together.
- The guard refuses when the current note is at least
  `BOT_CONTINUITY_SHRINK_FLOOR_BYTES` (512) and the new note is smaller than half
  of it, unless `allow_shrink` is true. A refusal changes neither text, increments
  `continuity_refusals`, and returns `continuity_shrink_refused
  previous_bytes=… proposed_bytes=…`. The 8 KiB cap still refuses an oversized
  note before any write.
- `BotMemoryState` and `GET /api/v1/bots/{id}/continuity` carry
  `previous_continuity`, `previous_continuity_at_ms` and `continuity_refusals`.
- The `set_bot_continuity` tool gains `allow_shrink` (boolean, default false) and
  reports the new version, the new size and the size of the note it replaced. The
  dream instructions explain the guard and when to set `allow_shrink=true`.
- `bots::context::WakeRecall { trigger, reason }` and
  `bots::context::ContextInputs { pending_message_id, recall, outcomes }` replace
  the builder's loose optional arguments. `memory_query` appends
  `<trigger>: <reason>` (500 characters) after the owner's text and recent turns
  and before the continuity excerpt; the 2,000-byte query cap still holds.
- The composition order is `summary`, `continuity`, `outcomes`, `tail`, `memory`
  for both profiles. The `outcomes` section exists only when the bot has a
  terminal wake, is capped at 2 KiB, and reports its line count in the section
  detail.
- `brief::outcome_lines` selects up to eight terminal wakes
  (`completed|failed|cancelled|skipped`), newest first, one line each:
  `- <local time> · <trigger> · <state> · <productive|idle> · <error code|ok> · <reason> · tools: …`.
  `BotWakeRecord` gains `productive`; tool labels come from one batch query over
  `run_events` `tool_activity` events, deduplicated and capped at three per run.
  A reason is flattened to one line so it cannot forge a second entry. Open wakes
  remain in "Open loops".
- `start_wake` now reads the last twelve wakes so eight terminal outcomes plus the
  open ones fit in one query.
- `GET /api/v1/bots/{id}/context-preview` accepts `profile=chat|wake`, `reason`
  (2,000 characters, truncated with a marker) and `pending_message_id` (chat
  only). An unknown profile is `400 invalid_profile`. The wake profile loads the
  terminal wakes and renders the outcomes section.
- Web: the Context panel gains an "Owner turn" / "Wake" switch and a reason field;
  `BotContextSectionName` gains `outcomes`; `BotMemoryPanel` gains a collapsed
  "Previous note · <time>" disclosure and the refusal count.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| A rewrite keeps the note it replaced | `tests::continuity_keeps_one_previous_note_and_refuses_a_collapse` |
| A collapse is refused by default and allowed explicitly | same test (`previous_bytes=1000 proposed_bytes=300`, then accepted with `allow_shrink`) |
| A note below the 512-byte floor may shrink freely | same test (400 → 200 bytes accepted) |
| The 8 KiB cap still refuses | same test, and the extended tool test |
| The refusal is typed and carries both sizes | `tests::set_bot_continuity_refuses_outside_a_bot_run_and_oversized_text_and_touches_one_bot` |
| The accepted result reports the version and the previous size | same test (`version 4`, `was 1000 bytes`, `is kept`) |
| The 3-call continuity budget is unchanged | same test (`budget is exhausted`) |
| Schema 35 upgrades a populated schema-34 database | `tests::bot_continuity_schema_35_upgrades_a_populated_schema_34_database` |
| A wake's reason steers retrieval and the query stays bounded | `bots::context::tests::a_wake_reason_steers_retrieval_and_stays_bounded` |
| The outcomes section sits between continuity and the tail | `bots::context::tests::the_outcomes_section_sits_between_continuity_and_the_tail` |
| Terminal wakes render one bounded line each, open wakes never do | `bots::brief::tests::terminal_wakes_render_as_bounded_outcome_lines` |
| At most eight outcomes render | `bots::brief::tests::eight_outcomes_render_and_a_ninth_is_dropped` |
| Tool labels are distinct and capped at three per run | `tests::wake_tool_labels_are_distinct_and_capped_per_run` |
| The preview shows the wake profile and matches the pending message | `tests::the_context_preview_shows_the_wake_profile_and_matches_the_pending_message` |
| The panel switches profiles and renders the composition order | `context-panel.test.ts` "switches to the wake profile, which carries the outcomes section" |
| The panel keeps the previous note and counts refusals | `bot-memory-panel.test.ts` "keeps the previous note behind a disclosure and counts refused rewrites", "hides the previous note and the refusal count when there is nothing to show" |
| The browser shows the history, the refusal and the wake order | `bots.spec.ts` "a continuity rewrite keeps the previous note and refuses a collapse"; screenshots `17-bot-continuity-history.png`, `18-bot-wake-outcomes.png` |

## Retrieval probe (reason-bearing wake)

`a_wake_reason_steers_retrieval_and_stays_bounded` seeds two project memories in
the bot's folder — a disk fact (`/var` fills with core dumps) and a deploy fact
(the release train) — with an owner tail of "morning check". Composing a wake with
`WakeRecall { trigger: "timer", reason: "disk full on /var" }` injects
`DISK-FACT` and does **not** inject `DEPLOY-FACT`. The same test feeds a
500-character-bounded reason through `memory_query` and asserts the prompt stays
within the 2,000-byte cap; a 10,000-character reason truncates to exactly 500
characters.

## Browser evidence

`bots.spec.ts` drives the fixture provider through a fixed dream-note sequence
(two notes over the 512-byte floor, then a collapse) and asserts:

- after the first dream: version 1, no previous-note disclosure;
- after the second: version 2, the disclosure carries the first note;
- after the third: `continuity_refusals = 1`, `continuity_version` still 2, the
  current note is not the collapsing text, and the panel shows "refused by the
  shrink guard";
- the Context panel's Wake profile renders `summary, continuity, outcomes, tail,
  memory` with "3 terminal wakes after the continuity note, up to 8 / 2 KiB".

The gate ran on ports 4283–4286 because an unrelated SSH tunnel holds 4173 and a
pre-existing dev server holds 4275/4276. The mock provider gained
`/__test/reset-dreams` so the note sequence is deterministic within the test.

## Migration impact

Schema 34 → 35. The upgrade test builds a populated schema-34 database with one
bot carrying a legacy note at version 4, opens it, and asserts `user_version = 35`,
`integrity_check` passes, the note and version survive, the three new columns read
`NULL`/`NULL`/`0`, and the first write after the upgrade rotates the legacy note
into `previous_continuity` without a refusal. A downgrade is refused by the
existing version check.

## Commands executed

```text
cargo fmt --all -- --check                                      -> clean
cargo clippy --workspace --all-targets -- -D warnings           -> clean
cargo test --workspace --all-targets -- --test-threads=1
  -> 912 passed, 0 failed (14 core, 27 integrations, 681 server, 190 store)
npm --prefix web run check                                      -> 0 errors, 0 warnings
npm --prefix web run test                                       -> 68 files, 836 tests passed
npm --prefix web run build                                      -> success (pre-existing chunk warning)
cargo build -p eggui-server --features test-fixtures            -> success
cd web && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 \
  EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 \
  npx playwright test e2e/bots.spec.ts -g "continuity rewrite keeps the previous note"
  -> 1 passed (44.7s), chromium, one worker
```

## Divergences from the plan

- `build_bot_context` gained one `ContextInputs` value instead of a separate
  `recall: Option<&WakeRecall>` parameter plus an outcomes slice. One struct keeps
  the builder at six arguments and makes the wake path's inputs explicit.
- `BriefContext` does not carry `recent_outcomes`: the lines are rendered into the
  composed context, which is what the provider and the inspector read, and an
  unread field is dead weight. `outcome_lines` is the tested unit and the brief
  test asserts the composed section.
- The outcomes section is omitted entirely when the bot has no terminal wake, as
  the plan's compatibility section requires; the order test therefore asserts the
  five-section shape only when outcomes exist, and the existing four-section
  assertions were updated to `summary, continuity, tail, memory`.
- The Context panel gained an "Owner turn" / "Wake" switch and a reason field. The
  plan's browser gate requires the wake composition to be visible in the panel,
  which needs a profile control; §5.4 did not spell one out.
- Six migration tests had pinned `assert_eq!(SCHEMA_VERSION, 34)`. The pin was
  redundant with the `version == SCHEMA_VERSION` assertion on the line above, so
  it was removed rather than bumped again; it had already forced a second pass in
  Memory M009.

## Known risks

- The shrink guard is a size heuristic, not a semantic diff. A rewrite that keeps
  the byte count while dropping every goal is accepted; a deliberate prune that
  halves the note is refused until the model sets `allow_shrink`. That is why the
  previous note is kept and shown.
- `previous_continuity_at_ms` records the bot row's `updated_at_ms` before the
  write, which any bot update bumps. It is a good approximation of when the
  previous note was written, not a dedicated column.
- Tool labels are server-written display strings, not tool names. They are
  bounded and deduplicated, but a future label change is a display change, not a
  protocol change.
- The outcomes section is built from the last twelve wakes. A bot that settles
  more than eight wakes between two reads shows only the newest eight; older
  outcomes are simply absent, never truncated mid-line.
- There is no restore action. Copying the previous note back is a normal edit,
  which the panel's hint states.
- The e2e harness still shows a spurious "EggUI could not connect to the
  provider." toast during bot gates. The database has no failed run or event, and
  the toast also appears in the Memory M009 gate, so it is a fixture artifact and
  is not attributed to this milestone.
