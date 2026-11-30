# Known limits after context continuity: what each fix needs

Research note, 2026-11-30. Not a plan and not an ADR. **No product code was
changed.** Baseline: `feat/reconcile-agent-web-memory-20261122` at `546f1d4`,
schema 56.

Scope: the limits recorded in the Bots M015–M017 and Chat M010 closure records
and the implementation handoff. Evidence is source inspection of this checkout
plus **read-only** queries against the live data directory
(`~/.local/share/eggui/eggui.sqlite3`, schema 54). No provider call, migration
or browser run was made for this note.

---

## 0. The limits and what class of work each needs

| # | Limit | Class | What it needs | Size |
|---|---|---|---|---|
| 1 | Model-assisted summary handoff deferred | Capability | Metered, bounded maintenance call using the existing ledger source | M |
| 2 | Export keeps every message but loses the summary and the archive flag | Protocol | Portable format 11 carrying summaries and archive state together; ADR-0028 amendment | M–L |
| 3 | The 5 MB bound is structural, not measured | Test-only | A 5 MB compaction/assembly fixture with a timing comparison | S |
| 4 | The live database has not been migrated | Operational | Backup, migrate a copy, verify the first pass, then upgrade the real one | S |
| 5 | The keep-tail counts hidden wake briefs | Corrective | Keep the newest visible messages live, not the newest rows | S |
| 6 | One message between 900 KiB and 1 MiB can block an ordinary chat forever | Corrective | Align the write limit with the assembly budget and give an explicit escape | S |
| 7 | A subagent has no rolling summary | None | Record why no change is needed | XS |
| 8 | A non-contiguous archive would cut the live read | Test-only | Keep the single writer and prove the invariant | XS |

Items 5, 6 and 3 are cheap enough to land together as one corrective pass before
the live migration. Item 1 is independent. Item 2 is the only protocol change.

---

## 1. A metered, model-assisted summary handoff

Plan: [Bots M019](../implementation/bots/019-metered-model-assisted-summary.md).

### Why it was deferred

The handoff must use the bot's own connection and consume the bot's budget, but
compaction runs in the maintenance pass with no run to key a charge on. Shipping
an unmetered call would let a background loop spend outside the daily budget.

### What already exists

- `BotWorkSource::Maintenance` is already a first-class ledger source
  (`crates/eggui-store/src/lib.rs:1362-1380`), and migration 0034 encodes it in
  the `bot_usage_calls` check. The schema anticipated this feature.
- The ledger primary key is `(run_id, work_source, call_index)` and `run_id` is
  a plain `TEXT NOT NULL` with **no foreign key** to `runs`
  (`crates/eggui-store/migrations/0034_bot_work_source.sql:20-33`). A
  deterministic synthetic run id is therefore valid without a schema change.
- `Store::charge_bot_call` (`lib.rs:5502`) inserts with `INSERT OR IGNORE` and
  folds every work source into `bot_usage_days`, so the daily budget already
  counts a maintenance charge.
- `crates/eggui-server/src/memory_worker.rs:943-990` is the precedent: a
  background extraction call charges `BotWorkSource::Extraction` with the job's
  run id, a per-attempt `call_index`, the local day, and provider-reported
  counters, and is fail-open on a lost charge.
- `crates/eggui-server/src/bounded_generation.rs:90` already runs one non-tool
  provider request with cancellation, timeout and a character cap, and returns
  `input_tokens`/`output_tokens`.

### What must be built

1. **A charge key.** Use `run_id = "summary:{bot_id}:{branch_id}:{watermark}"`
   and `call_index = 1`. It is deterministic per compaction episode, so a retry
   of the same summary cannot double-charge. A new watermark is a new episode.
2. **Gates before the call.** Resolve the bot's binding; require
   `state.providers.connection(...)`; require a positive
   `bot_budget(...).remaining_today` and no pause/incident. Otherwise fall back
   to the deterministic digest without a provider call.
3. **A run-less bounded call.** `bounded_generation::generate` currently takes a
   `RunRecord` for logging and for `stream_chat(run.id, conversation_id)`. Add an
   entry point that takes the two ids instead (or a small `BoundedCall` struct).
   Do not persist a fake run row.
4. **Bounds.** Input = the previous summary (≤4 KiB) plus the closed segment
   truncated to a fixed budget (suggest 48 KiB of text); output cap 4 KiB;
   timeout 15–20 s; no tools; temperature 0. The call is best-effort and never
   blocks the prefix archive.
5. **Validation and fallback.** The candidate must pass the existing byte cap and
   the drift guard (`apply_conversation_summary_archiving` refuses a summary that
   drops known tokens). On provider failure, timeout, oversized output, drift
   refusal or empty text, install the deterministic digest. Store the installed
   text once per watermark; never regenerate it on a later pass.
6. **Metering semantics.** Charge every provider request that reports usage,
   including a response later rejected by validation; a provider that reports
   nothing becomes an explicit `none` charge. A crash between the response and
   the charge loses the charge, the same bounded loss M007 accepted.
7. **Display.** `bot_memory_work` sums only `work_source='extraction'`
   (`lib.rs:5656,5682`), so summary tokens would be invisible as memory work.
   Either extend the aggregate to include `maintenance`, or add a separate
   maintenance counter; the daily budget total is already correct.
8. **Tests.** A fixture backend that returns a summary with usage; one that
   returns a drifting summary (fallback, still charged); an exhausted budget (no
   call, deterministic digest); a missing connection (no call); and an idempotent
   replay of the same watermark (one charge).

### Risk

The only real risk is spending on summaries that are immediately refused. The
input bound, the once-per-watermark key and the budget gate cap it. ADR-0032
already authorizes a bounded, reproducible model summary with the deterministic
digest as fallback, so no new ADR is needed.

---

## 2. Export must carry the summary and the archive state together

Plan: [Local Ops M002](../implementation/local-ops/002-portable-format-11-summaries-and-archive.md),
blocked on [ADR-0033](../adrs/ADR-0033-portable-export-format-11.md) acceptance.

### The gap is larger than the flag

- `ExportData` (`lib.rs:2376-2412`) carries conversations, branches, messages,
  runs, events, folders, memories, widgets, bots, agents, tasks and memory
  hierarchy. It carries **no `conversation_summaries` section at all**.
- Messages travel as `MessageRecord`, which has no archive field.
- `format_version` is chosen by content tier (`lib.rs:10022-10039`), and import
  accepts `1..=10` (`lib.rs:16854`). The import message insert writes seven
  columns and never sets `archived_at_ms` (`lib.rs:10163`).

Today a compacted conversation exports as all of its messages and imports as a
whole, un-compacted conversation: lossless, but the summary is silently dropped.
Adding only `archived_at_ms` to the bundle would be worse: the imported branch
would hide a prefix that has no summary to replace it, so the provider prompt
would lose those turns. **The flag and the summary must travel together or
neither.**

### What must be built

1. **Format 11.** Add a `conversation_summaries` section (conversation id, branch
   id, through message id, summary, version, updated_at, previous summary and
   timestamp, rejected count) and a way to carry `archived_at_ms`. Prefer a
   parallel `archived_messages` list of `(message_id, archived_at_ms)` over
   changing the shared `MessageRecord`, which is also the live API DTO.
2. **Tier selection.** Export format 11 when any summary or archived message
   exists; keep lower tiers otherwise. Accept `1..=11` on import and branch on
   `>= 11`.
3. **Import order.** Insert conversations, branches and messages, then map the
   summary's conversation/branch/through ids through the existing id maps and
   insert the summary; then set `archived_at_ms` for the mapped message ids. Do
   it in the existing transaction. If the watermark message is missing or the
   summary is invalid, import the conversation without either, so no prefix is
   hidden.
4. **Old bundles.** A 1–10 bundle imports every message live and has no summary,
   exactly as today. Document that this is lossless but un-compacted.
5. **Tests.** Export a compacted bot conversation and an ordinary one, import
   into a fresh store, and assert live/archived counts, summary version and
   watermark, and that assembly sends the summary plus the live tail. Assert a
   format-10 bundle still imports whole. Assert the checksum validates with the
   new fields.
6. **ADR.** The portable format is a durable protocol decision. ADR-0028 must be
   amended (or superseded) to define format 11, the "summary and flag travel
   together" invariant, and the older-bundle behaviour.

### Size

Medium to large: a portable schema addition, import ordering, checksum/format
tests, and an ADR amendment. It is the only item here that changes a durable
external format.

---

## 3. Make the 5 MB bound measured, not structural

### What is already true

The live read walks from the branch tip and stops at the first archived ancestor
(`lib.rs`, `get_conversation_branch_mode`), and compaction keeps the newest eight
rows live (`crates/eggui-server/src/bots/compaction.rs:24`). The bound is
therefore structural: at most the live tail plus one archived row is walked.
The existing fixture is 2.7 MB (`a_compacted_ordinary_conversation_assembles_a_bounded_prompt`).

### What is missing

1. A 5 MB fixture that seeds a compacted prefix, then asserts: live rows = the
   keep-tail; assembled provider bytes < 900 KiB; at most eight full bodies;
   `GET /context` reports the same measure; and the live read time does not grow
   with the prefix (compare 2 MB and 5 MB within a small factor).
2. A note that `conversation_message_counts` is an index-only scan proportional
   to the branch size because it returns the archived count. At 5 MB that is
   trivial; at tens of MB it would justify a materialized counter. Do not add
   one yet.

This is test-only. If the 5 MB test shows a real cost, that becomes a
corrective.

---

## 4. Migrating the live database

### What the first pass will do

Read-only queries against the live schema-54 database:

| Bot | Messages | Stored bytes | Branch |
|---|---:|---:|---|
| twentyracoons | 349 | 1,904,598 | selected |
| sweatpants | 50 | 249,513 | selected |

Both branches exceed the 96 KiB threshold, so the first maintenance pass under
schema 56 was expected to compact each: eight rows stay live and the rest are
archived (341 and 42 by these counts).

**This prediction did not hold on the live data, and the reason matters.** Under
schema 54 a summary was a hint with no archive behind it, and each compaction
advanced the summary watermark to the branch tip. The two bot branches therefore
already carried a watermark near the tip (`twentyracoons` v18, `sweatpants` v1),
so only 12 messages each sit after the watermark and the 96 KiB / 200-message
threshold is not crossed. **No prefix was archived: all 351 and 50 messages stay
live.** Nothing is lost and the provider prompt is still bounded, because assembly
consumes the installed summary plus the tail after the watermark rather than the
whole branch. What does not happen is the visible effect: the first chat open
shows no summarized marker and no archived transcript, because nothing was
closed. `twentyracoons` is mostly wake briefs and dream answers — only 9 of its
351 rows are visible turns — so Bots M018's visible keep-tail will keep those
owner turns live when a compaction does eventually fire.

The dream storm also stops: the scheduler's new pre-check skips a binding whose
connection is missing from the catalog, and a provider-side
`invalid_connection` now backs off 5 m / 15 m / 1 h / 6 h and pauses after five
attempts with one notice. A provider that still rejects the profile at call time
is therefore retried at most five times, not 338.

### What is needed operationally

1. Stop the server, then create a backup through the existing route
   (`crates/eggui-server/src/local_ops.rs:74`, `local_ops::backup`), which also
   scrubs security state.
2. Copy the SQLite file to a temporary data directory and run the new binary
   against the copy first. Verify schema 56, the live/archived counts, the
   summary version and watermark, and the wake/notice rows.
3. Build the web before the server (the UI is embedded at compile time), then
   upgrade the real data directory.
4. Rollback is **backup restore**: an older binary refuses a schema-56 database
   (`version > SCHEMA_VERSION`). There is no downgrade path.
5. Expect the first chat open to show a summarized marker and fewer live
   messages; the archived transcript holds the rest.

No code change is required for the migration itself. Limit 5 is the one
behavioural decision worth taking before upgrading.

### What happened on 2026-11-30

The upgrade was executed with the `f7f939d` binary, following the steps above.

1. The server was stopped (SIGTERM, clean exit) and two backups were taken into
   `~/.local/share/eggui/backups/`: a byte-exact SQLite copy
   `eggui-20261130-052708-pre-schema56.sqlite3` (SHA-256 verified identical to
   the source) and the CLI archive `eggui-20261130-052708-pre-schema56.tar.gz`
   (manifest plus 18 attachments plus the database).
2. The web build was produced first, because the UI is embedded at compile time,
   and then the server binary was rebuilt.
3. The migration was rehearsed on a COPY of the live database in an isolated data
   directory: schema 54 → 56, the `messages_branch_live` index created, and all
   694 messages, 146 conversations, 148 branches, 7 summaries, 522 runs, 3 bots
   and 28 memories preserved. That copy also served the first maintenance pass,
   which is where the no-archive outcome above was observed.
4. The real data directory was then upgraded by starting the new binary on it:
   schema 56, `eggui doctor` green on every check, and the same row counts.
5. The live dev server was left running on `127.0.0.1:4173` (widget sandbox on
   4174) as PID 96988.

Verified on the live server after the upgrade: `/api/v1/healthz` returns 200; the
UI renders with the bot row, the real chat list and a connected composer; the
conversation context route reports `max_message_bytes: 262144`; the export is
format 11 carrying all 7 summaries; and a merge import of that live format-11
bundle into a store with the attachment object store took the imported summaries
to 14 with every watermark still mapping to a message on its own branch.

Two behaviours worth recording. The import guard is real: importing the live
bundle into a store without the attachment object store is refused with
"Import references local attachments that are not present." And rollback remains
restore-only, because an older binary refuses a schema-56 database.

---

## 5. The keep-tail should count visible messages, not hidden briefs

### Why it matters now

`compact_branch` keeps the newest `COMPACTION_KEEP_TAIL_MESSAGES = 8` rows live
(`compaction.rs:24,168-171`), regardless of whether they are owner/assistant
turns or hidden `[bot-wake-brief]` rows. The live data shows why this is wrong
for a historical bot branch: the newest rows of `twentyracoons` alternate dream
answers and wake briefs, so keeping eight rows can keep mostly hidden text and
archive the owner's own turns. The chat then shows a marker and a nearly empty
timeline even though the owner had real turns.

### What is needed

1. Compute the watermark over **visible** messages: the newest eight
   owner/assistant rows that are not `[bot-wake-brief]`. Archive everything up to
   that watermark, including the briefs in between.
2. Keep the summary digest unchanged: it already skips briefs
   (`is_wake_brief`). Only the keep-tail boundary moves.
3. A test with a branch whose newest rows are briefs: after compaction the live
   branch still contains the newest owner/assistant turns, the owner's turns are
   not archived while a visible turn remains, and the briefs before the
   watermark are archived.
4. Decide whether the archived transcript should hide briefs by default with a
   toggle; today it lists them as messages.

Small and contained; the only ambiguous part is the exact "visible" definition
(owner/assistant excluding briefs is the current product rule).

---

## 6. A single message can still exceed the assembly budget

### The inconsistency

`begin_run` accepts up to 1 MiB of user content
(`crates/eggui-store/src/lib.rs:12100`), while a non-bot run fails as soon as the
assembled prompt exceeds 900 KiB (`crates/eggui-server/src/main.rs:92`). A
message between 900 KiB and 1 MiB is therefore storeable but unsendable. Because
compaction always keeps the newest eight rows live, such a message in the tail is
never archived, so the conversation can stay blocked indefinitely.

### What is needed

1. Align the write limit with the assembly budget minus the preamble reserve
   (for example 512 KiB per message), with a typed error the composer can show
   before sending.
2. Or, when one live message plus preambles exceeds the budget, fail with a
   specific error that offers the real escape: start a new branch from the
   current tail, or attach the content as a file. "Edit or shorten this branch"
   is wrong because owner messages are immutable.
3. A test that a 950 KiB message cannot permanently block a conversation: it is
   either refused at admission or the run reports the explicit escape.

This is a Chat corrective, independent of the four closed plans.

---

## 7. A subagent has no rolling summary

A subagent's own branch is never sent to a provider: `agent_branch_messages`
returns the constructed context and the current brief only, and the branch
remains audit material. A summary would therefore buy no prompt headroom. If a
subagent ever becomes long-lived and the owner wants continuity in its own
transcript, the lead contract can be reused; until then this is a documented
non-goal, not a defect.

---

## 8. The non-contiguous archive invariant — superseded

`Store::archive_prefix` is the only writer and walks backwards from the summary
watermark, so it can only close a prefix. The live read relies on that. What is
missing is a test: `archive_branch_through` with a watermark that is not on the
branch is refused, and a branch with a live row after an archived row is never
produced by the API. No product change is needed.

**Corrected 2026-11-30.** This section was written before the live migration,
and it understates the problem: a test was not what was missing. The watermark
was moved by two writers that never archive, so on the migrated live database
every one of the 7 summary rows claims coverage over messages that are not
archived (392 messages, 0 archived), and the compaction that would close them
never runs, because its measurement window is the tail *after* the watermark and
the memory worker has pushed that watermark to the branch tip. A product change
is needed: one writer owns the boundary, and the maintenance pass closes an
already-covered prefix independently of the tail threshold. See
[ADR-0034](../adrs/ADR-0034-summary-watermark-owns-the-archive-boundary.md)
(proposed, not accepted),
[Bots M020](../implementation/bots/020-archive-boundary-ownership-and-repair.md)
(blocked on that ADR) and the
[research note](2026-11-30-summary-watermark-archive-boundary-defect.md).

---

## 9. Recommended order

1. **Bots M018 — visible boundary and admission.** Closed at implementation commit `f7f939d`; see [its closure record](../closure/bots/018-status.md). The keep-tail counts up to eight visible owner/assistant messages under a 64 KiB visible-text budget, admission refuses messages over 256 KiB, and an over-cap non-bot dispatch gets one forced prefix close and reassembly — the measured fixture shrank an assembled prompt from 2,324,075 to 7,478 bytes. The 2/5 MiB fixture is now MEASURED: each prefix retains 8 live tail bodies, assembles to 4,890 and 4,898 bytes, and the median live read is 2.243 ms and 2.443 ms, so the live read does not grow with the archived prefix. These are test-fixture measurements, not live-database measurements. The all-brief case is explicitly a no-op until a visible turn exists, so do not claim that a branch containing only briefs advances its marker.
2. **Bots M019 — metered summary handoff.** Closed at implementation commit `f7f939d`; see [its closure record](../closure/bots/019-status.md). The implementation is present and uses the existing maintenance ledger source without a schema change; the deterministic digest remains the fallback.
3. **Local Ops M002 — portable format 11.** Closed at implementation commit `f7f939d`; see [its closure record](../closure/local-ops/002-status.md). The implementation is present under [ADR-0033](../adrs/ADR-0033-portable-export-format-11.md): summaries and archived-message timestamps are carried in format 11 and validated on import.
4. **Operational upgrade: DONE.** Limit 4 was executed on 2026-11-30 with the `f7f939d` binary — documented backup, copy migration on an isolated copy, first-pass verification, then the live upgrade. The live database is now schema 56 and the dev server runs the new build. Section 4 records what happened, including the corrected expectation about archiving.

## 10. Explicit non-goals

- No deletion or rewriting of owner messages.
- No new scheduler or second server process.
- No model context-window table; the caps stay server-owned byte budgets.
- No schema change for the metered summary; the ledger already supports it.
- No eager model summaries for ordinary chats; that remains opt-in, metered and
  a later decision.