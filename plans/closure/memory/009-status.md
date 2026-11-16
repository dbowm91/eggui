# Memory M009 — closure record

Status: **closed.**

Implementation work is in the working tree; **no commit was made** during this
line of work. Schema moved 33 → **34**. `MEMORY_RETRIEVAL_VERSION = 4` and the
ranking weights are unchanged; this milestone changes the evidence boundary, the
snapshot's owner and the ledger, not scoring.

Plan: [Memory M009](../../implementation/memory/009-bot-memory-evidence-boundary.md).

## Implementation scope

- Migration `0034_bot_work_source.sql` rebuilds `bot_usage_calls` with
  `work_source TEXT NOT NULL DEFAULT 'run' CHECK(work_source IN
  ('run','extraction','maintenance'))` and primary key
  `(run_id, work_source, call_index)`. Every existing row becomes `run`; the day
  aggregate `bot_usage_days` and the `usage_source` (provider/none) column are
  unchanged. Indexes `bot_usage_calls_bot_day` and
  `bot_usage_calls_bot_source` are recreated, and `bot_usage_calls_bot_work`
  answers the per-work-source breakdown.
- `bots::brief::is_wake_brief` is the one predicate for server-authored text.
  The context tail (`bots::context::recent_tail`), compaction
  (`bots::compaction`) and the extraction worker (`memory_worker`) all use it.
- `memory_worker::transcript_segments` excludes a brief **before** assigning a
  role, returns the count of excluded messages, and the job diagnostics carry
  `rejected_server`. No `server` evidence role and no memory-table migration.
- Wake taint: `run_job` asks `bot_wake_for_run(job.run_id)`; when the run is a
  wake, every assistant segment is tainted (`tainted = existing || wake_run`),
  so a wake's clean prose can no longer be stored as assistant evidence.
- `bots::context::memory_block` now builds the `MemorySnapshot` from the same
  `MemoryScore` list it renders: `status`, `policy`, `scope='project'`,
  `inherited_global`, `retrieval_version`, `item_ids`, `items`, `scores`,
  `weights`, `components`, `rendered_bytes`, `rendered`,
  `conversation_summary_version`. `render_memory` returns the sources, scores and
  components it actually included, so the snapshot cannot drift from the block.
- `ComposedBotContext.memory_snapshot` carries it; `brief::build_bot_brief`
  returns `(brief, snapshot)`; `wakes::record_wake_memory_snapshot` persists it
  after `begin_run` and before dispatch; `bot_owner_messages_for_provider`
  persists it before returning the provider messages. Both are fail-open.
- `bots::context::bot_memory_policy` is the single policy (global pause, the
  conversation's memory flag, the folder mode) behind both the composed block
  and the `memory_search` tool gate. `bot_composes_memory` in `dispatch_run`
  skips `memory::prepare` for exactly the two bot-composition shapes; a
  scheduled task inside a bot conversation keeps the ordinary prepared path and
  deep research stays memory-free.
- `cited_memory_item_ids` / `memory_citation_positions` in `eggui-store` map
  `[mem:n]` to the snapshot's **numbered** sources (a `summary:` source is never
  numbered). `use_count` increments only for cited ids when at least one
  resolves, and for every injected id when none does; `last_used_at_ms` records
  exposure either way.
- Extraction accounting: `complete` returns the provider's `Usage` counters;
  `charge_extraction` charges `(run_id, 'extraction', attempt)` once per attempt,
  records a no-usage response as `usage_source='none'` with zero tokens, charges
  nothing for a non-bot conversation, and notifies the workspace on a new charge
  so the budget panel refreshes.
- Budget surface: `BotRecord` gains `memory_work_tokens_today` and
  `memory_work_calls_today`, filled by `Store::bot_memory_work` /
  `bot_memory_work_by_bot` at the HTTP boundary; `BotBudgetEditor.svelte` shows
  "Memory work: N tokens across M calls today. Already included above." only
  when the bot has memory work.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| A brief is never a transcript segment, quote, contradiction or supersession | `memory_worker::tests::a_wake_brief_is_never_a_transcript_segment_or_evidence` |
| A wake's clean assistant prose is tainted and cannot supersede | `memory_worker::tests::a_clean_wake_assistant_turn_is_tainted_and_cannot_supersede` |
| The snapshot is the memory section, numbered in order | `bots::context::tests::the_snapshot_is_the_memory_section_and_follows_the_numbering` |
| `memory_search` eligibility follows the bot policy | `bots::context::tests::the_memory_policy_matches_the_block_the_composition_omits` |
| Paused, incognito and `off` omit memory and record the status | `bots::context::tests::off_incognito_and_the_global_pause_omit_memory_from_the_chat_profile` |
| A wake persists the composition's snapshot before dispatch | `bots::wakes::tests::a_wake_persists_the_composition_snapshot_as_the_run_record` |
| An owner turn persists the composition's snapshot, and the disclosure follows it | `tests::the_context_preview_matches_the_owner_turn_and_stores_nothing` |
| `prepare` is skipped only for the bot-composition shapes | `tests::the_bot_composition_rule_keeps_scheduled_and_deep_runs_on_the_prepared_path` |
| Citations resolve positionally and ignore noise | `tests::memory_citations_resolve_positionally_and_ignore_noise` |
| Only cited items are reinforced; exposure is recorded for all | `tests::a_citing_answer_reinforces_only_the_items_it_cites` |
| The legacy all-injected increment still holds without a citation | `tests::memory_snapshot_backs_assistant_sources_and_usage_without_entering_fts` |
| One extraction call charges once; a retry charges once per attempt | `memory_worker::tests::a_bot_extraction_charges_once_per_attempt_and_shows_as_memory_work` |
| A response without usage is recorded and counted as unmetered | `memory_worker::tests::a_bot_extraction_without_usage_is_recorded_as_unmetered` |
| An ordinary chat's extraction charges no bot ledger | `memory_worker::tests::an_ordinary_chat_extraction_charges_no_bot_ledger` |
| The schema-34 rebuild preserves every row and the day totals | `tests::bot_work_source_schema_34_upgrades_a_populated_schema_33_ledger` |
| The budget panel shows the memory-work share and hides it at zero | `bots-settings.test.ts` "shows memory work tokens beside today's usage", "hides memory work at zero and when the server omits it" |
| The browser shows the disclosure, the inspector and the charge | `bots.spec.ts` "a bot discloses the memory its prompt carried and charges its memory work"; screenshots `15-bot-memory-disclosure.png`, `16-bot-memory-work-budget.png` |

## Planted-token transcript test

`a_wake_brief_is_never_a_transcript_segment_or_evidence` stores a brief whose
`Reason:` line carries `ZQX-BRIEF-TOKEN the portal migration lands in March`,
links the run to a wake row, and offers an extraction candidate quoting that
token verbatim. Assertions, all passing:

```text
job diagnostics -> rejected_server=1 rejected_ungrounded=1
stored memories -> 0
transcript text -> does not contain ZQX-BRIEF-TOKEN
```

The rejection is `ungrounded`, not a downgrade: the brief is not in the
transcript, so `quote_is_verbatim` and `resolve_quote` cannot resolve it.

## Snapshot equality

`the_context_preview_matches_the_owner_turn_and_stores_nothing` compares the
persisted `runs.memory_snapshot_json` with a fresh composition of the same run
and asserts equal `status`, `policy`, `scope`, `item_ids`, `items`, `rendered`
and `rendered_bytes`, that `scope='project'`, that `item_ids` equals the
numbered sources in order, and that the persisted `rendered` appears verbatim
inside the provider context. `recency` differs in the last digits between two
compositions taken at different instants, so the score inputs are not compared
byte for byte; everything the provider and the disclosure read is identical.

`the_snapshot_is_the_memory_section_and_follows_the_numbering` asserts
`snapshot.rendered == the "## Memory" section body`, `rendered_bytes ==
rendered.len()`, that `items` and `item_ids` agree, that `memory_items` (the
inspector) equals `item_ids`, that `scores` and `components` align one-to-one
with `items`, and that item `n` is labelled `[mem:n]`.

## Ledger reconciliation (browser fixture, one bot day)

After one owner turn and one extraction attempt, read from the e2e database:

```text
work_source  calls  input_tokens  output_tokens  unmetered
extraction   1      1200          80             0
run          1      1200          80             0

day 2026-11-16  input 2400  output 160  model_calls 2
```

The two charges sum exactly to the day aggregate, and the aggregate equals the
provider-reported usage of the two calls. The Settings row rendered
`Today: 2,560 used of 500,000,000 allowed · 499,997,440 remaining.` beside
`Memory work: 1,280 tokens across 1 call today. Already included above.`

## Migration impact

Schema 33 → 34. The upgrade test builds a populated schema-33 ledger (two
charges, one day aggregate), opens it, and asserts: `user_version = 34`,
`integrity_check` passes, both rows survive with their counters and
`usage_source`, both become `work_source='run'`, the day totals and the
unmetered count are unchanged, a pre-M009 bot reports no memory work, and the
new key accepts an `extraction` charge at `(run-1, 1)` while the existing `run`
charge at the same index is still refused. A downgrade is refused by the
existing version check.

## Commands executed

```text
cargo fmt --all -- --check                                      -> clean
cargo clippy --workspace --all-targets -- -D warnings           -> clean
cargo test --workspace --all-targets -- --test-threads=1
  -> 904 passed, 0 failed (14 core, 27 integrations, 676 server, 187 store)
npm --prefix web run check                                      -> 0 errors, 0 warnings
npm --prefix web run test                                       -> 68 files, 833 tests passed
npm --prefix web run build                                      -> success (pre-existing chunk warning)
cargo build -p eggui-server --features test-fixtures            -> success
cd web && EGGUI_E2E_PORT=4283 EGGUI_MOCK_PROVIDER_PORT=4284 \
  EGGUI_WIDGET_PORT=4285 EGGUI_FIXTURE_PLUGIN_PORT=4286 \
  npx playwright test e2e/bots.spec.ts -g "discloses the memory"
  -> 1 passed (1.6m), chromium, one worker
```

The e2e gate uses ports 4283–4286 because an unrelated SSH tunnel holds 4173
and a pre-existing dev server holds 4275/4276.

## Documentation

`architecture/memory.md` gains the `use_count` citation meaning, a "Bot runs
(M009)" section (server-authored exclusion, wake taint, authoritative snapshot,
extraction accounting) and the `memory_work_*` fields. `architecture/bots.md`
gains the schema-34 `work_source` ledger, the budget-panel line and the
brief/snapshot note. `plans/001-terminology-and-domain-model.md` is unchanged:
"server-authored text" is not a UI term, and the only new owner-visible string is
"Memory work", which the budget panel already explains in place.

## Divergences from the plan

- The policy helper is `bots::context::bot_memory_policy`, returning a
  `BotMemoryPolicy` with `eligible()`, rather than a bare `bot_memory_eligible`.
  One read feeds both the composition and the `memory_search` gate.
- Citation resolution lives in `eggui-store` beside the disclosure and maps
  `[mem:n]` to the snapshot's **numbered** sources (skipping `summary` sources).
  The plan's literal `item_ids[n-1]` mapping would have been wrong whenever a
  conversation or project summary was included, because summary sources precede
  the items in `item_ids` while the `[mem:n]` numbering covers items only.
- The plan asked for a test double asserting zero retrievals for a bot run. The
  skip is instead a pure function (`bot_composes_memory`) with a truth-table
  test, plus the snapshot assertions above; no retrieval-counting double exists.
- `memory_worker::spawn` gained the workspace notifier. Without it a memory
  charge moved the ledger but never refreshed the sidebar or the budget panel,
  so the browser gate could not observe the charge without a manual reload.

## Known risks

- Citation parsing is a heuristic scan for `[mem:` + digits + `]`. A model that
  writes `[mem: 2]`, renumbers, or cites an item not in the snapshot is not
  counted; malformed tokens are ignored rather than reinforced. When at least
  one token resolves, the others are not reinforced at all.
- A provider that reports no usage makes the extraction charge zero and
  unmetered. `usage_today` then understates real spend for that bot, exactly as
  it already does for a run call.
- The extraction charge is written after the provider call and before parsing. A
  crash in that window loses one charge and logs `extraction_charge_lost`, the
  same bounded loss M007 accepted between a terminal event and its charge.
- A coalesced job overwrites `run_id`, so a retry after coalescing is charged
  under the newest run id. Each attempt is still charged exactly once, but the
  ledger attributes the retry to the newer run.
- The brief exclusion is marker-based. An owner who types `[bot-wake-brief]` as
  the first line of a message has that message excluded from extraction. This is
  the pre-existing tail and compaction behaviour extended to extraction, not a
  new tradeoff.
- The contradiction window is not inspected by a test of its own; it is built
  from `Transcript::tail()`, so the exclusion that keeps the brief out of the
  transcript also keeps it out of the window. The test asserts the transcript,
  not the window contents.
- The e2e harness shows a spurious "EggUI could not connect to the provider."
  toast during the gate. The database has one completed run and no failed event,
  and the toast predates the extraction charge, so it is a fixture artifact and
  not attributed to this milestone.
