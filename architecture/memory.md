# Scoped memory

Memory M001 adds durable, owner-controlled reference notes with two scopes:
**global** and **project**; M002 adds asynchronous extraction, derived summaries,
project memory modes and a read-only memory-search tool; M003 adds the
per-conversation incognito switch, which turns memory off for a saved chat;
M005 adds weighted retrieval ranking and segmented prompt-budget allocation.
Global memory has no folder and is visible only to global chats. Project memory
belongs to one project (stored as a `folder`) and is visible only to chats in
that project. A project chat never reads global memory in M001, and no chat can
cross into another project.

Memory is reference data, never an instruction channel. It cannot grant tools,
credentials, or permission to ignore the current user request, conversation
instructions, or untrusted-data boundaries. The owner can inspect, edit, pin,
delete, and clear every item.

## Storage

Migration `0009_scoped_memory.sql` adds:

- `memories`: scope, optional folder, kind, title, content, retrieval keys,
  confidence, importance, sensitivity, pin, origin, status, validity interval,
  supersession reference, provenance (source conversation/message/run, label,
  excerpt), timestamps, and use counters. A check constraint enforces
  global-with-null-folder and project-with-folder; the folder foreign key
  cascades.
- `memory_entities`: normalized entity keys plus display text, cascaded with the
  memory row.
- `memory_fts`: FTS5 over title, content, retrieval keys and entities. Triggers
  keep it synchronized; `rebuild_memory_index` rebuilds it from canonical rows.
  Migration `0016_evidence_grounded_writes.sql` recreates it with
  `tokenize='porter unicode61'`; memory content is assumed English.
- `folders.memory_mode` is `inherit_global` for every project created through
  `POST /api/v1/folders`; the column default remains `project_only` so projects
  that predate this behaviour keep their isolation. Reserved modes are
  `project_only`, `inherit_global` and `off`.
- `conversations.memory_enabled` default `1`.
- `runs.memory_snapshot_json`, bounded to 64 KiB.
- `app_settings.memory_enabled` default `1` for the global pause.
- Migration `0010_memory_extraction.sql` adds derived `conversation_summaries`
  (4 KiB), `project_summaries` (6 KiB), durable `memory_jobs`, the
  `memory_auto_capture` (on) and `memory_sensitive_auto_capture` (off) settings,
  the owner-edit lock and an `inferred` memory origin. It rebuilds the canonical
  memory table without losing rows, entities or FTS entries.
- Migration `0016_evidence_grounded_writes.sql` adds `memories.evidence_role`
  (`owner`, `assistant`, `mixed`, `unknown`), backfills historical inferred rows
  to `unknown` so they never claim owner attribution, and recreates `memory_fts`
  with the Porter stemmer while preserving its declared column order, every
  trigger and the canonical rebuild path.
- Migration `0017_consolidation_and_summary_drift.sql` adds
  `memory_maintenance_jobs` (with a partial unique index that coalesces one live
  job per scope), `memories.superseded_reason`
  (`contradicted` or `duplicate`, nullable for historical rows), one step of
  previous-summary history and a rejection counter on both summary tables, and
  the `memories_maintenance` scan index.

User edits, retrieval, and deletion use immediate transactions. Deletion is
immediate and removes the FTS row. Deleting a conversation nulls provenance but
keeps derived memory by default; the delete flow exposes an explicit "also delete
memories learned from this chat" option. Deleting a project cascades its project
memory and never affects global memory.

## Retrieval and injection

At dispatch, after the conversation scope and policy are resolved and before the
provider request:

1. A paused global setting records `paused`; a conversation flag of `0` records
   `disabled`; a project whose mode is `off` records `off`.
2. The query combines the current user prompt, up to three recent user turns,
   and the project name. The twelve-term budget allows up to eight terms from
   the current prompt and up to four from recent turns. Terms are normalized
   separately from ordinary message search: memory retrieval uses an
   OR-oriented quoted FTS query. Terms of five or more characters also emit a
   `term*` prefix alternative, and the technical two-character tokens `go`,
   `ai`, `ml`, `ui`, `db`, `ci`, `cd`, `qa`, `os`, `io`, `js`, `ts`, `rs`,
   `py`, `gc` and `vm` bypass the length floor. Single characters are never
   indexed. Because Porter stems `deploy` to `deploi` while `deployment` stems
   to `deploy` — and FTS5 also stems a prefix query — two narrow alternatives
   bridge the pair: a `-y` term also queries its root prefix (`deploy` →
   `deplo*`) and a `-ment`/`-ments` term also queries its base exactly
   (`deployment` → `"deploy"`).
3. Eligible active, currently valid items in exactly one scope are ranked with
   one fixed weighted score. Each component is normalized to `[0, 1]` and
   weighted: relevance 3.0, importance 2.0, recency 0.5, confidence 1.0, use
   0.5, pinned 2.0, profile 1.0, owner evidence 0.75, project scope 5.0 and
   superseded 0.0. Relevance is the FTS5 BM25 rank with column weights
   `bm25(memory_fts, 0.0, 3.0, 1.0, 2.0, 1.5)` over the unindexed id, title,
   content, retrieval keys and entities, normalized set-relatively as
   `clamp(-bm25 / max(-bm25), 0, 1)`. Importance is `(importance - 1) / 4`;
   recency is `0.5 ^ (age_days / 30)` using the last use when present,
   otherwise the update time; use is `min(use_count, 10) / 10`. The
   `evidence_role` component is `1.0` for owner-attributed items and `0.0` for
   assistant, mixed or unknown, so owner statements win at equal relevance.
   The superseded weight is deliberately `0.0`: the candidate queries already
   restrict superseded rows to temporal queries, so a status penalty only ever
   applied where history was explicitly requested, and the historical `-80`
   made history unreachable once the score was renormalized (Memory M007
   measured `tr=0.000`; the corrective pass recorded in
   `plans/closure/memory/005-status.md` set it to zero and moved the retrieval
   version to 4).
   Scores are comparable only within one run because relevance normalization
   is relative to the candidate set. Ordering is total: score, then pinned,
   then update time, then id. Pinned and profile items are always considered
   and keep their BM25 rank when the query also matches them.

   A resolvable time phrase in the prompt or the recent turns restricts
   candidates before ranking: `last week`, `last month` and `last year` are
   rolling windows against the run clock, a month name after `last` is that
   month's most recent completed occurrence, and a four-digit year is that
   calendar year. The window is a half-open validity overlap. A row records
   when the memory was written, not when the event happened, so a row whose own
   title, content or retrieval keys name the requested period stays in range
   even when its recorded validity does not overlap. An unresolvable phrase
   leaves the lexical query unfiltered. The temporal-history flag stays
   independent: it decides whether superseded rows are eligible, not whether a
   window exists.

   New writes also extend `retrieval_keys` with entity names and a `YYYY-MM`
   token that already occur in the grounded excerpt, or in the owner text when
   no excerpt exists. Keys are additional index terms: title, content and
   evidence are never rewritten, and a token that would exceed the 1,024-byte
   key budget is skipped rather than failing the write. A bounded per-scope
   maintenance backfill applies the same rule to older rows, updates only
   `retrieval_keys`, is safe to rerun and refuses to run while memory is
   paused. Both rules are lexical: no embedding, no model call and no
   retrieval-version change.

   Ordinary prompt retrieval and `memory_search` also skip a row whose last use
   is older than 180 days, or whose update is older than 180 days when it was
   never used, unless the row is pinned, a profile, owner-edited or sensitive.
   The interval is a named constant, not a setting. The row stays `active`: the
   manager, export and a temporal query still return it, and nothing is deleted
   or superseded. This is eligibility, not the pruning M008 left unplanned.
4. A clearly delimited system block is placed after conversation instructions
   and deep-research context and before history. It states that memory is
   reference data, may be stale, is not an instruction channel, and grants no
   permission. The block is capped at 8 KiB including header and footer and is
   allocated in named segments: conversation and project summaries 1,536 bytes
   each and 2,048 combined; profile items 1,024 bytes and at most three items;
   pinned non-profile items 1,024 bytes and at most four items; retrieved items
   the remaining budget with a 3,500-byte floor and at most sixteen items in
   total. Capacity unused by summaries, profile or pinned items flows back to
   retrieved items. Packing scans in rank order and skips an item that cannot
   fit; an excerpt is written only when at least 128 bytes of the content body
   remain. Items render as `[mem:<n>]` using the 1-based block position; real
   ids remain in the snapshot and the memory-sources part.
5. A run snapshot records status, policy, scope, retrieval version 4, item IDs,
   scores, the weight table, score components aligned to the items, summary
   versions and the rendered block. Retrieval or snapshot failure is fail-open:
   no block is injected, the run records `unavailable`, and chat continues.
6. In a project, project memory keeps a 5.0 scope boost inside every segment, so
   project items normally precede inherited global items at similar relevance.
   The profile, pinned and retrieved segments are reserved by class first.
   `inherit_global` adds eligible global profile/topic memory at a small
   priority disadvantage; `off` injects nothing. The conversation summary is a
   bounded continuity note and never replaces provider history.
7. Temporal wording (`used to`, `previously`, `prior`, `earlier`, `formerly`,
   `no longer`, `at the time`, `back then`, `last week`, `last month`,
   `last year`, `history of`, a four-digit year, and `before` only when the
   query also carries a past marker such as `did` or `used`) makes superseded
   items eligible. They are ranked by their own signals with no status penalty
   and carry an explicit historical validity label; ordinary queries exclude
   them at the SQL level, so history is only ever injected when it is asked
   for. Knowledge-update answers remain current-first because the current item
   wins on relevance, not on a score penalty.

Selected web evidence is inserted after the memory system message and before
history. Deep-research runs receive no memory block and no memory-search tool.
Normal chat additionally exposes the local read-only `memory_search` tool (four
calls per run, 8 KiB per call) when memory is eligible. It searches only allowed
scopes and returns title/content/validity/scope/source. A bot or persistent
agent's call also searches that actor's own episodes and labels each hit
`[ep:...]` as derived reference data. Direct owner chats also
expose `memory_manage`: each add, update, or delete needs an exact excerpt from a
user-authored message in the current branch; update/delete additionally require
an ID returned by `memory_search` in that run and are restricted to the active
write scope. It is unavailable to bots, agents, scheduled runs, and deep research,
and caps attempts at four per run. Credentials are rejected, and a deterministic
sensitivity check requires the owner's sensitive-memory opt-in. Memory tools are
absent when memory is paused, the conversation is in incognito (memory off), or
the project mode is `off`.

## Transparency

On completion, the store adds a display-only `memory_sources` content part to the
assistant message from that run's snapshot (at most 16 items and 16 KiB) and
updates per-item use counters. Provider assembly reads only text and attachment
parts, so memory sources never return to the provider as memory text; message FTS
extracts only text parts, so they never become search results. The UI renders the
part as an accessible "Used N memories" disclosure with title, kind and scope,
plus a stale-data warning.

`use_count` counts **citations, or injections when nothing is cited** (Memory
M009): when the final assistant text contains `[mem:n]` tokens, only the items at
those 1-based positions gain a count; when it cites nothing, every injected item
does, which is the pre-M009 behaviour. Positions are numbered over the memory
items only — a `summary:` source is not numbered, so it never shifts the mapping.
`last_used_at_ms` records exposure for every injected item either way. The
retrieval weight that reads `use_count` is unchanged.

## Memory proposals (Bots M013)

A dream or a wake can propose a change to the bot's own project memory. It never
writes one: the proposal waits in `memory_proposals` until the owner applies or
rejects it in the bot's Memory panel, and there is no auto-apply path.

- Three actions: `supersede` and `merge` name a target memory, `promote` does
  not. Applying inserts a new row and supersedes the target with a validity end
  and `superseded_by` — `contradicted` for a supersession, `duplicate` for a
  merge. The target row is never deleted or rewritten in place.
- Evidence: the proposal carries a whitespace-normalized verbatim quote and the
  message it resolved to. The quote is resolved against the run's own branch with
  the extraction rule (`memory_quote`), so an invented sentence, another
  conversation, a `[bot-wake-brief]` and the bot's own tainted output are all
  refused. Applying re-resolves the quote, so a deleted or edited message fails
  as `quote_unresolved` instead of applying stale evidence.
- Scope: the target must be an active memory in the bot's hidden folder. A
  cross-bot, cross-project or global target is refused before any write.
- Protected targets: `user_edited`, `pinned`, sensitive, or owner-evidence
  targets are flagged `requires_owner`, and applying one needs
  `confirm_protected: true`. An assistant-derived quote can never supersede
  owner evidence even with confirmation.
- Bounds: at most four proposals per run and fifty pending per bot; a repeated
  candidate coalesces on a partial unique index instead of stacking.
- A pending proposal is not evidence: it never enters the memory block, the
  continuity note, the summary or the brief, and it does not wake the owner.
- Export/import: proposals are local review state and are not part of the
  portable bundle, so an export loses pending proposals.

## Bot runs (M009)

A bot wake and an owner turn in a bot conversation compose their own bounded
context in `bots::context` and persist that composition's snapshot as the run's
authoritative `runs.memory_snapshot_json`. The generic `memory::prepare` path is
skipped for exactly those two shapes; a scheduled task inside a bot conversation
keeps the ordinary prepared block and snapshot, and deep research stays
memory-free. Consequences:

- The snapshot's `rendered` is the memory section body the provider received, so
  the disclosure and the use counters describe the prompt that was sent. Before
  M009 a bot run persisted a second, unused retrieval's snapshot.
- `memory_search` availability for a bot derives from the same policy the
  composition used (global pause, the conversation's memory flag, the folder
  mode), never from the redundant prepared retrieval.
- **Server-authored text is not evidence.** A wake brief is written by EggUI and
  stored as a `user` message. `bots::brief::is_wake_brief` is the one predicate
  every reader uses: the context tail, compaction and the extraction worker. The
  worker excludes it *before* assigning a role, so a brief can never be a
  transcript segment, a quote target, a contradiction-window row or a
  supersession. The exclusion is counted as `rejected_server` in the job
  diagnostics; there is no `server` evidence role and no memory-table change.
- **A wake's assistant prose is always tainted**, whether or not the wake used a
  tool: the turn is the bot's own output, not owner evidence. Durable facts found
  by a wake go through the owner-applied proposal path instead.
- **Extraction is accounted.** The extraction provider call made for a bot
  conversation is charged to the bot's ledger as `work_source = 'extraction'`
  with the job attempt as the call index, so a retry charges once per attempt and
  a replay cannot double-charge. A provider that reports no usage is recorded with
  zero tokens and `usage_source = 'none'` and counted as unmetered. A
  conversation that is not a bot's charges nothing. `usage_today` includes the
  memory share; `memory_work_tokens_today` and `memory_work_calls_today` break it
  out. Bots M019 also charges the selected bot-branch summary handoff as
  `work_source = 'maintenance'`; the background-work totals include both extraction
  and maintenance, and the budget panel labels them "Background memory work".

## Automatic extraction and summaries (M002)

After a terminal completed run, the server enqueues a durable job keyed by
conversation, branch and through-message. Jobs coalesce per conversation,
debounce 90 seconds, force execution within ten minutes of the first pending
run, run at most two at a time, time out after 120 seconds, and retry at most
three times with bounded backoff. Startup recovers interrupted `running` jobs.

The worker re-checks policy before the provider call and again before applying
results. It uses the completed run's connection/model, offers no tools, sends at
most the last 24 messages or 64 KiB of selected-branch user/assistant text plus
the contradiction window (up to sixteen related memories: retrieval matches on
the transcript tail, pinned or profile items, and recently updated items) and
the current summaries, and requests strict JSON. Every candidate must carry a
`quote` copied verbatim from the transcript: the quote is whitespace-normalized,
must be at least 12 bytes and four tokens, and must resolve to a real message.
Only grounded, non-credential candidates are accepted; sensitive categories are
skipped unless the owner opts in. Exact normalized-content hashes are the first
duplicate check; a token-set Jaccard of `>= 0.95` is a NOOP, and `0.70..0.95`
with the same kind and a shared entity supersedes the best match instead of
adding another row. A contradictory candidate may supersede an existing item
only by inserting a new item and marking the prior item with a validity end, a
superseded-by link and a reason. Owner-edited items are never superseded
automatically, and text is never merged in place. Conversation and project
summaries are bounded derived data; failure never blocks chat or memory
retrieval. Conversation summaries and archived-message timestamps travel in
portable format 11; import applies archive markers only with a valid summary for
the same branch and watermark. Formats 1–10 import messages live without a
summary. Project summaries and memory jobs remain local-only. See
[search and export](search-and-export.md#json-export-and-import).

## Evidence and provenance (M006)

`memories.evidence_role` records what a stored item can be attributed to:
`owner`, `assistant`, `mixed` or `unknown`. Manual owner writes are `owner`;
historical inferred rows were migrated to `unknown` because they cannot be
re-verified.

- A candidate whose quote is not a whitespace-collapsed substring of the
  eligible transcript is dropped rather than stored. The resolved segment
  supplies the role: owner turn only → `owner`, assistant turn only →
  `assistant`, both → `mixed`, unresolved → rejected.
- `source_excerpt` is the resolved quote — what the manager shows as exact
  stored evidence — and `source_message_id` is the quoted message, not the
  through-message.
- Taint: an assistant message is tainted when its run has `run_evidence` rows or
  a persisted `tool_activity` event, attributed per run by the nearest preceding
  user message and the closest run before that message on the same branch.
  Ambiguity degrades to tainted, never to owner. Assistant-only candidates from
  tainted turns are rejected; clean assistant-only candidates are stored as
  `assistant` with `confidence <= 0.6` and can never supersede a non-assistant
  item.
- Pre-0016 excerpts are the old transcript tails and remain unverifiable; the UI
  only uses the exact-evidence wording when the role is not `unknown`.
- Owner evidence carries weight 0.75 in retrieval, so an owner statement wins
  against an assistant-derived item at equal relevance.

## Project policy

`folders.memory_mode` is `inherit_global` (default for new projects),
`project_only` or `off`. Project-only isolation is an explicit opt-in; the
column default stays `project_only` for rows created before the behaviour
changed.
Project chats always write project memory and never global memory. Mode changes
apply to future runs and never delete memory. Moving a conversation changes
future write scope; existing items keep their original scope. The mode is
editable from both Settings → Memory and the project settings dialog; both call
the same `PATCH /api/v1/folders/{id}` and update the same folder record.

Project instructions (`folders.instructions`) are separate from memory. They are
owner-authored text bounded to 8,000 bytes, snapshotted per run into
`runs.project_instructions_snapshot`, and rendered before conversation
instructions in one system message. Extraction, summaries, retrieval, the
memory-search tool, and import never rewrite them, and turning memory off does
not disable them.

Deleting a project deletes its project memories and its project summary while
global memory is untouched; the conversations survive as unfiled chats. A queued
or running memory job whose project disappeared is skipped rather than retried,
so it cannot write orphaned project memory or loop on a foreign-key failure.

## Consolidation and summary maintenance (M008)

**Consolidation is retrospective deduplication, never pruning.** It runs per
scope over active items that are not pinned, not `kind='profile'`, not
owner-edited and not sensitive, ordered by update time, scanning at most 500
rows. Two items group when they share a kind, share at least one entity and have
a token-set Jaccard of at least 0.85 over four-or-more-character stopword-filtered
terms of title plus content. Groups are connected components, but a member is
only retired when it is itself similar to the canonical: a chain A–B–C does not
retire C when A and C are dissimilar.

The canonical member is chosen by highest confidence, then newest update, then
highest importance, then lowest id. Every other member is archived with a
validity end, a superseded-by link, `superseded_reason='duplicate'` and an
updated timestamp. A run stops after 25 supersessions or 500 scanned rows, or at
the 60-second timeout, leaving the remainder for the next pass. Each group
commits in one immediate transaction and superseded rows are excluded from the
next scan, so progress is monotonic and a rerun changes nothing. No row is ever
deleted.

Jobs are durable and serialised: one maintenance job runs at a time, retries
three times with bounded backoff, and recovers `running` jobs on startup. A job
whose project disappeared settles as `cancelled`. Enqueue happens when a scope
has accumulated 25 active memories since its last completed job, on a six-hour
sweep, or through `POST /api/v1/memories/consolidate`. Enqueue is refused while
memory is globally paused, and the partial unique index coalesces a duplicate
enqueue to the existing job. `GET /api/v1/memories/status` reports per-scope
maintenance counts and the last completion.

**Summary drift control** applies where extraction writes summaries. The current
text and timestamp rotate into `previous_summary` and `previous_updated_at_ms`.
A replacement is rejected when it drops two or more distinctive tokens —
capitalised words, four-digit years, alphanumeric identifiers of four or more
characters — that appear both in the previous summary and in an active memory in
the same scope. A rejection increments `rejected_updates`, records
`summary_drift_rejected` on the job, and leaves the current and previous text
unchanged. A replacement is only attempted when the job produced a new memory or
at least six new messages exist since the summary's watermark for conversation
summaries, or after its update time for project summaries. A rejected or skipped
summary never fails the job.

Automated pruning, expiry and owner-facing restore are not implemented. Archived
duplicates are visible under the Superseded filter and remain exportable, so
retirement is inspectable but not yet reversible in the UI. The 180-day
ordinary-retrieval exclusion added by Memory M013 is not pruning: it changes
only which rows compete in an ordinary prompt block, and every excluded row
remains active, listed and exportable.

## API

- `GET /api/v1/memories` with bounded `q`, `scope`, `folder_id`, `status`,
  `pinned`, `limit` and `offset`.
- `POST /api/v1/memories` for manual or explicit creation.
- `PATCH /api/v1/memories/{id}` for owner edits.
- `DELETE /api/v1/memories/{id}`.
- `POST /api/v1/memories/clear` with an explicit `scope` and, for projects, a
  `folder_id`.
- `POST /api/v1/memories/rebuild` to rebuild the derived index.
- `POST /api/v1/memories/consolidate` with an explicit `scope` and, for
  projects, a `folder_id`; it enqueues one bounded maintenance job and returns
  its id. It is refused while memory is globally paused, and a live job for the
  same scope is returned instead of duplicated.
- `GET /api/v1/memories/status` reports pause/capture settings, item counts,
  extraction job counts and per-scope maintenance counts (`queued`, `running`,
  `done`, `failed`, `last_completed_at_ms`) for diagnostics.
- `PATCH /api/v1/folders/{id}` sets `memory_mode` and the rest of the project
  record (name, pin, icon, color, instructions). `DELETE /api/v1/folders/{id}`
  deletes the project while keeping its chats.
- Conversation `PATCH` sets `memory_enabled` for a saved chat; `false` is the
  incognito state. There is no separate incognito session API.
- `GET/PATCH /api/v1/settings` includes `memory_enabled`,
  `memory_auto_capture` and `memory_sensitive_auto_capture`.
- Conversation deletion accepts `delete_derived_memories`.

Credential-like content (key prefixes, bearer tokens, private-key blocks, and
secret/password assignments with a value) is refused. Sensitive items are stored
only through an explicit owner confirmation in the UI.

## Portability and privacy

Export format 3 adds memory items, entities, folder memory modes, conversation
memory flags and run memory snapshots, format 6 adds project identity and
run project-instruction snapshots, and format 7 adds `evidence_role` to portable
memory items. Import accepts formats 1–7; formats 1–6 import the role as
`unknown` so an older export never claims owner attribution it cannot prove.
Replace import clears all memory, including global items with no folder foreign
key; merge import remaps memory, folder, source and supersession identifiers and
rebuilds memory FTS. Unresolved provenance becomes null while its label is
retained. Memory never leaves the machine except in the bounded provider prompt
or an owner-initiated export/backup.

M002 has no embeddings, vector store, graph memory, external memory service,
memory in deep research, or model-writable memory.

## Privacy mode (M003)

**Incognito.** `conversations.memory_enabled = 0` is the per-conversation
incognito state. It keeps an ordinary durable transcript that remains in the
sidebar, FTS, exports and backups. It injects no memory block, emits no memory
sources, exposes no `memory_search`, creates no extraction or summary job, and
skips a job that was queued before the toggle. Historical memory-source metadata
stays readable. Re-enabling affects future runs only and does not learn from
earlier turns. All ordinary tools, attachments, web search and deep research keep
their normal policies, and their artifacts still persist; the UI copy says so.

There is no zero-trace chat mode. The ephemeral text-only incognito workspace,
its five `/api/v1/incognito/sessions` routes and their session, TTL and event
quotas were removed on 2026-11-08 under ADR-0011. Provider egress is unchanged:
the configured provider receives conversation content as it does for any chat.

M004 semantic retrieval is not authorized.

## Evaluation

`cargo test -p eggui-server --locked memory_eval -- --nocapture` builds a
deterministic corpus from a fixed seed and no provider access. Two scales exist:

| Scale | Scenarios | Distractors per focus scope | When |
|---|---|---|---|
| `Standard` | 163 | 216 | the CI gate, about 10 s |
| `Large` | 317 | 2,000 | opt-in (`#[ignore]`), about 32 s |

`Standard` slices: the retained 33-scenario M002 regression set, 20
information-extraction, 15 multi-session, 15 knowledge-update, 12 temporal, 15
abstention, 15 ranking-stress, a 22-probe paraphrase gate, a 12-probe adversarial
diagnostic set and a 4-probe **bot** slice. `Large` repeats the four ability
slices and ranking three times (each copy carries a `cycleN` marker so titles stay
unique) and seeds 2,000 distractors into both the global and the project store,
for 4,436 stored items. The gate slices are never repeated, so their numbers stay
comparable across scales.

The bot slice is the Bots M012 contract measured directly: three probes query with
the composition's `<trigger>: <reason>` hint and must retrieve the item the reason
names, and one probe queries the planted `ZQX-BRIEF-TOKEN` and must retrieve no
ordinary memory — a wake brief is never a memory.

The paraphrase slice is the gate that decides whether semantic retrieval is ever
authorized. A probe contains none of its target's title tokens, shares at most
two content tokens of four or more characters with the target, and every shared
token also appears in at least five distractor memories, so no single token
isolates the answer and ranking has to do the work. The adversarial slice shares
no content token of five or more characters at all; a lexical system failing it
is guaranteed, so it is reported and excluded from the gate.

Measured at retrieval version 4:

| Metric | Standard (612 items) | Large (4,436 items) |
|---|---|---|
| `recall@5` | 0.905 | 0.947 |
| `recall@10` | 0.906 | 0.952 |
| `mrr@10` | 0.828 | 0.869 |
| `paraphrase_recall@5` | 0.955 | **0.864** |
| `paraphrase_miss_rate` | 0.045 | **0.091** |
| `bot_recall@5` | 1.000 | 1.000 |
| scope leaks / stale hits | 0 / 0 | 0 / 0 |
| retrieval p50 / p95 | 3.5 ms / 4.3 ms | 5.7 ms / 10.5 ms |
| max block | 4,042 B | 4,237 B |

Only the 12 adversarial probes miss by construction. Lexical retrieval degrades
with the distractor population — paraphrase recall drops from `0.955` to `0.864`
and the miss rate doubles to `0.091` — but stays inside the M004 gate
(`paraphrase_recall@5 < 0.80` or `paraphrase_miss_rate >= 0.15`), so semantic
retrieval remains unauthorized. The margin is now `0.064` of recall, not `0.155`;
a further order of magnitude in history size is the condition that would make the
gate worth re-measuring.

### Realistic loader (opt-in)

`EGGUI_MEMORY_BENCH_DIR=<dir> cargo test -p eggui-server --locked
memory_eval_longmemeval_local -- --ignored --nocapture` reads
`longmemeval_s.json` and/or `locomo.json` from an owner-supplied directory. Each
turn is stored as one memory item and the question is asked through
`retrieve_memories_with_policy`, so the measurement uses the production path.
Metrics are reported per ability with `n`; an instance whose answer shares fewer
than two content keys with every turn is skipped and counted. No dataset is
vendored, nothing is downloaded, and a missing file prints
`memory_eval: no dataset at <path>, skipped` and returns. The operator is
responsible for the dataset's terms.

### Gate decision (Memory M010)

**M004 remains unauthorized.** The measured number that produced the decision is
`paraphrase_recall@5 = 0.864` on the large corpus, above the `0.80` threshold,
with `paraphrase_miss_rate = 0.091` below the `0.15` threshold. The long-range
clause (`recall@5 < 0.60` with a `0.20` gap against the lexical baseline) is
unmeasured because no realistic dataset was supplied; an unmeasured clause cannot
authorize a change. The full record, including the live-qualification protocol
that was written but not run, is
[`plans/closure/memory/010-status.md`](../plans/closure/memory/010-status.md).

The 33-scenario M002 numbers recorded in
`plans/closure/memory/002-status.md` are historical: that corpus reuses seed
vocabulary in its queries and cannot measure ranking quality in either
direction. Live provider extraction quality, latency and cost remain unmeasured
without a live smoke.

## Owner context channel (Memory M015)

A bot composes two labelled memory sections from one 12 KiB block. `## Bot
memory` is retrieved from the bot's hidden folder and keeps at least 10 KiB.
`## Owner context` is a read-only view of global memory, enabled per bot by
`bots.owner_context_enabled` (default 1), capped at 2 KiB and six items. The
owner channel never displaces bot memory or the tail, is not searchable by the
bot and cannot be written by the bot. The run snapshot records the owner status,
item ids, bytes and rendered body separately from the bot's own items; older
snapshots remain readable. Disabling the toggle affects future runs only and
does not delete or re-scope a row. If one channel fails, the other still renders
and the snapshot records the failure.

## Bot wake episodes and retention (Memory M016)

A completed bot wake writes exactly one deterministic episode in the same
transaction as its terminal state. The episode belongs to the bot's root agent
and hidden folder, is capped at 4 KiB, and is keyed by the wake id, so a replay
or restart cannot duplicate it. Failed, cancelled, skipped and interrupted
wakes write none.

Episodes and summary nodes carry a `retention_class` (`hot`, `warm`, `cold`,
`archive`). Ordinary bot and agent context reads hot/warm only; the owner's
oversight view, export and a history query read every class. A five-minute pass
groups an over-threshold day into one idempotent level-1 rollup node, demotes
warm episodes older than `warm_episode_days` to cold, and demotes the oldest
unprotected rows when a per-bot quota is exceeded. Quotas count the hot/warm
set context reads, not cold history, so the pass demotes only the excess and
stops when nothing demotable remains. Hot rows and an episode cited by an
active playbook are protected. It never deletes, re-scopes or rewrites a row.
`bot_memory_policy` supplies the quotas and windows; a bot with no row uses the
bounded defaults.

## Episode retrieval (Memory M028)

`memory_search` reads the actor's own episodes beside memory. A bot reads its
hidden folder through its main root agent; a persistent agent reads its own
folder and its own agent id; an ephemeral agent and a plain chat have no episode
scope. The one per-call policy gate runs before either source, so a paused
setting, an incognito conversation or a project mode of `off` returns neither
memories nor episodes.

Search reads `hot`, `warm` and `cold` and never `archive`, ranks by BM25 with
a retention boost (hot over warm over cold) and an `ended_at_ms` tie-break, and
stores no score. Results keep the existing eight-item ceiling and 8 KiB bound:
five memories and three episodes by default, with an empty source lending its
share, and a cut disclosed by the shared truncation marker. Episode hits render
as `[ep:ID] ended=<date> source=<task|wake|chat> retention=<class> | title`
plus a bounded summary excerpt; the header states the untrusted, derived and
possibly-stale framing once.

Migration 0061 adds `memory_episode_fts`, an external-content FTS5 index over
`memory_episodes` at the shared rowid. It stores no copy of the text, is kept
in sync by insert/update/delete triggers inside the episode's own settlement
transaction (so a rollback writes neither row), is excluded from the portable
export and is rebuilt on import beside `memory_fts`. Dropping or rebuilding it
loses no canonical row.

## Long-horizon bot evaluation (Memory M017)

`memory_eval::long_horizon` simulates ninety days of autonomous bot work with a
fake clock and no provider call. The cast is two bots, one lead, one persistent
subagent and one ephemeral subagent, each with its own folder where the contract
allows one. The timeline advances in minutes through at least 1,000 bot wakes
and 200 owner turns, driving the production composition, retrieval, wake
finish, dream, consolidation and retention paths directly; the scheduler's due
checks are called, never slept.

The events are goal creation, progress, completion and abandonment, repeated
failure and recovery, owner corrections, contradictions, stale facts,
interrupted runs, a compaction, a dream, a consolidation and a quota demotion.
At fixed checkpoints the harness asks a known-answer question, a temporal
question, a contradiction question, an abstention question and a cross-scope
isolation probe, and records `recall@5`, `recall@10`, `mrr@10`,
`stale_hit_rate`, `contradiction_resolution`, `abstention`, `context_bytes`,
`p95_latency_ms`, `growth`, `duplicate_rate`, `review_load` and `leakage`.
Leakage must be zero; a non-zero leak fails the run rather than warning, and
the ephemeral agent must have no memory block.

A synthetic wake outcome is a deterministic label, not a model judgement. The
harness makes no provider call, downloads nothing and writes only to a
temporary store. The printed block and JSON artifact record the seed, build
commit, profile, `MEMORY_RETRIEVAL_VERSION`, per-slice `n`, values and the
measured wall clock. The Standard run is the CI gate with a 60 s budget on the
development machine; the unoptimized debug test keeps a 120 s ceiling so host
load cannot fail it, and the Long run is `#[ignore]`d and opt-in. The harness
does not measure answer quality, provider extraction quality or the M004
embedding gate, and its numbers are a regression baseline, not a production
claim.

## Memory write path (Memory M021)

One run has at most one memory-write tool, selected by the same predicate the
handler uses. Under an autonomous bot the main agent and every persistent agent
in its tree write active memory in their own folder with a verbatim evidence
quote and provenance; no owner approval is required, and the owner can inspect,
edit, revert or delete the row. Under a non-autonomous bot the main agent
proposes and a persistent agent quarantines for owner review. An ephemeral
agent has no write tool. A write that names another scope, folder or agent is
refused, not queued. The tool description, the wake brief and the tool result
all name the resolved path and outcome.

## Harness development (Memory M019)

Migration `0050` (schema version 50) adds the per-bot development claim,
validated candidates and append-only decision evidence without changing the
memory retrieval version. Development is enabled by default and uses the
existing daily bot-maintenance claim, not a new scheduler. The current bounded
implementation proposes at most one validated M018 configuration delta per
day, shadow-evaluates it against a deterministic held-out gate, applies a
passing candidate atomically without owner approval, and starts a 24-hour
canary. A hard-metric regression reverts to the compatible previous profile or
the default. Only M018 retrieval/budget configuration may be auto-applied;
code, schema, tools, permissions, scopes, provider choice, network policy and
memory content never are. M021 owns the bot's own memory writes.

The work is managed by one standing `Memory harness` task group owned by the
bot's root, with a persistent `Harness engineer` lead and one work item per
experiment. The root applies because it owns the harness; the lead cannot
change the root's profile directly. The owner can pause (the current harness
stays active), disable (the bot resolves to default), roll back, and inspect
the full decision log. There is no apply/reject approval route. The bot sees a
bounded `## Harness development` section (2 KiB, last five decisions) and a
read-only `memory_harness_log` tool; both are reference data and cannot grant
a tool, permission or scope. The section is placed after memory and procedures
and is capped only after the tail reserve, so it cannot shorten the
recent-conversation tail.

The current gate is a small deterministic, provider-free synthetic ranking
fixture. It is not production failure-log evidence and is not a full M017
long-horizon replay; its report does not establish production retrieval quality
or M017 baseline parity. The harness applies only profile configuration and
does not insert, edit or delete memory rows.

## Agent memory (A005)

Migration 0043 adds host-side memory_episodes, memory_summary_nodes and the
optional derived memory_embeddings table without rebuilding memories, its
entities or the FTS index. A persistent agent's folder is its only memory
scope: the root uses its bot folder, a lead or persistent subagent uses its own
folder, and a group never owns memory. Agent folders start in project_only
mode. Ephemeral agents have no folder, memory block or extraction path. Moving
an agent changes its parent, not its folder; archived, retired or superseded
agents retain rows for read-only inspection and are excluded from new writes.

Task verification, a completed wake and a completed chat run over 96 KiB of
text write deterministic, source-labelled episodes for the responsible live
persistent agent, in the state transition's transaction. The episode key makes
replays idempotent; summaries are byte-capped at 4 KiB. No provider call is
added. Drift-guard-accepted compaction installs a versioned level-1 node, and a
project summary installs a level-2 node, in the same transaction as the
installed summary. Nodes are capped at 4 KiB and remain additional retrieval
material; the installed summaries still own context.

GET /api/v1/agents/{id}/memory?viewer_agent_id=... is read-only. The subject
may inspect itself and the root may inspect descendants; siblings and
superiors are refused. Its list is the owner oversight view: the most recently
updated rows, not the prompt.

The agent context builder includes only the persistent agent's own folder, in
an 8 KiB reference-only block, and reads it the way a bot does: memory M011
ranks the folder against the current work item, the wake reason and the agent
name, so a newer unrelated row cannot displace an older match. Episodes and
summary nodes are not in the FTS index, so the builder reserves at most 1,536
bytes for the newest relevant episode and the highest installed node after the
ranked memories. A folder in project_only mode reads only its own rows; a
folder already in inherit_global mode also reads global memory; a folder in off
mode injects nothing. Descendant memory is not added to the root prompt. Notes
and blackboard entries remain outside memories and retrieval.

A settled task episode records the terminal state and, only when the row
already stores them, the blocked reason, the result summary, the error code and
the evidence excerpt. A missing field is omitted; the write stays deterministic
and never calls a provider.

**Dense retrieval is deliberately not enabled.** MEMORY_RETRIEVAL_VERSION
remains 4, memory_hybrid_enabled defaults to 0, and the lexical ranking path
is unchanged. The existing M004 gate remains unauthorized: Large-corpus
paraphrase_recall@5 = 0.864 is above 0.80, and paraphrase_miss_rate = 0.091
is below 0.15; the long-range clause is still unmeasured. No embedding
provider is configured here, so this change adds no provider adapter, background
embedding job or retrieval-time model call. memory_embedding_model defaults
to empty; memory_second_pass_enabled defaults to 1. A configured provider
and a passing, unchanged gate are prerequisites for dense candidates or a
version-5 default.

## Memory harness profiles (Memory M018)

Migration `0049` (schema version 49) seeds an immutable, model-agnostic
`default` profile at version 1 with the existing retrieval weights and bot
budgets. Profiles, per-bot pointers and evaluation runs are local configuration;
portable memory import/export does not include them. No profile changes memory
content, scope, status, provenance or retention class, and retrieval remains
version 4.

The bot overlay is a bounded JSON object with unknown keys refused and an 8 KiB
limit. The tunable retrieval and budget values are:

| Setting | Default | Overlay range |
|---|---:|---:|
| relevance / importance / pinned / profile weight | 3 / 2 / 2 / 1 | 0–5 each |
| recency / confidence / use weight | 0.5 / 1 / 0.5 | 0–2 each |
| owner-evidence weight | 0.75 | 0–2 |
| project-scope weight | 5 | 0–10 |
| candidate limit | 32 | 8–64 |
| bot block bytes | 12,288 | 4,096–16,384 |
| owner-context bytes / items (M015) | 2,048 / 6 | 0–4,096 / 0–12 |
| unused-memory retrieval age (M013) | 180 days | 30–730 |
| query expansion | enabled | boolean |

Consolidation Jaccard (0.85), episode rollup threshold (24), warm-episode age
(90 days), and extraction debounce (90 seconds) remain present in the versioned
default for audit but cannot be changed by an M018 overlay. The second pass is
false and enabling it is refused; none of these settings silently becomes a
no-op or changes a write/maintenance path.

The resolver uses the default when development is disabled, no overlay is
assigned, or the active profile is missing, invalid, inactive, reverted,
retired, or for a different model key. It records a typed fallback reason.
Pausing keeps the active overlay and only stops development; disabling selects
the default without deleting the overlay. Assignment requires a completed
held-out evaluation for the same model key. Snapshots record the resolved
profile id/version, config hash, model key, enabled/paused flags and `bot` or
`default` source, so later edits do not rewrite prior runs.

For bot context only, configured weights and candidate/retention limits feed the
existing lexical retrieval path; block and owner-context caps feed M015's
composition. Ordinary chat retrieval remains unchanged. The `Harness` controls
are in the bot Memory panel; APIs list/create/retire profiles, inspect/update
bot settings, assign/roll back a profile, and create/read evaluation runs.

The current M018 evaluation endpoint runs a deterministic four-case,
provider-free ranking fixture synchronously, reports zero token cost and does
not edit memory rows. It is a small profile smoke check, **not** the M017
Standard long-horizon baseline. Default parity still depends on the M017
`memory_eval` Standard test and the bot-context default fixture; the synthetic
report alone does not establish baseline parity. M019 owns automatic tuning.

## Procedural memory and replay admission (Memory M020, M027)

Migration `0051` (schema version 51) adds versioned, text-only playbooks owned
by one persistent agent. Evidence must refer to stored, verified experience;
playbooks are reference data, not executable procedures, and cannot grant tools,
permissions, scope or network access. Superseded and retired rows remain
readable, and promotion records an explicit proposal without copying a playbook.

Drafts are not retrieved. Admission is deterministic and provider-free. Each
declared step must have a mapped, resolvable task-result or owner-instruction
reference in the playbook's agent and folder scope, with a bounded expected
value matching the stored evidence. Task-result expectations are matched
against stored JSON; owner-instruction expectations are matched against stored
text. Episodes may provide supporting evidence but cannot satisfy a step. The
recorded baseline must not indicate failure. Missing mappings, unresolved or
foreign evidence, mismatched expectations, and missing or failing baselines
leave the playbook in draft and record a reason. The admission result includes
mapped, unmapped and total step counts and the first missing step. This is a
stored-evidence check, not execution of a step, tool, model or workspace.
Legacy evidence references remain valid records but cannot admit a draft
without step mappings; already-active legacy playbooks retain their status.
Admission is idempotent.

Active retrieval is limited to two playbooks / 2 KiB in a separate `## Procedures`
section, ranked against the current task and restricted to that agent's own
playbooks; it makes no provider call and does not displace memory or the tail.

The owner oversight view is read-only. The subject agent may inspect its own
playbooks and the root may inspect descendants; siblings and superiors are
refused. Run outcomes are recorded as auditable, idempotent history and do not
cause automatic promotion.


## Memory write path under agent grants (Memory M023)

The effective memory-write mode is resolved after the run's final tool
allowlist, not from the agent's identity alone. The identity and autonomy
rules still choose the path, but the path exists only when its write tool
survives the run's and the agent's allowlists; otherwise the run has no
memory-write tool. The resolved mode is stored with the run's tool state,
and the brief, the tool description and the tool result name the same path.

A wake brief is composed before dispatch knows the final tool set, so the
stored brief states only the base rule and makes no claim about a write
path in either direction. Dispatch rewrites the closing rule with the mode
it resolved, so the provider sees the truthful path. Agent grants are
attenuating: they can remove a write path but never add one, and a grant
change affects the next run rather than the one in flight. The generated
`Harness engineer` lead holds only the read-only log tool, so it resolves
to no write path and its brief claims none.

## Episode fidelity and maintenance visibility (Memory M025)

Migration `0052` (schema version 52) adds `bot_memory_maintenance`, one
upserted row per bot holding the last pass's item, episode, node and byte
counts, its rollups, its demotions and whether the quota was exceeded. The
row is written inside the pass transaction, so a crash or a rollback leaves
no outcome and a second pass updates the same row.
`GET /api/v1/bots/{id}/memory-policy` returns it as `last_maintenance`, and
a bot with no completed pass returns `null`.

A completed wake episode records the trigger, the reason, the outcome, the
token cost and up to three deduplicated tool labels read from the wake's own
run. A wake with no tool activity renders `Tools: none recorded.`, and a
failed label lookup renders `Tools: not recorded.` without failing the
episode write. The summary stays deterministic and capped at 4 KiB. Bots M016 adds a closed-prefix contract: the summary is accompanied by an archived prefix, carries open commitments, decisions and unresolved questions before the line digest, and is installed in the same transaction that strips the covered prefix from live reads. The model-assisted handoff is deferred because it cannot yet be metered against the bot's daily budget; the deterministic handoff spends no tokens.

The Memory panel shows the last pass — its time, its rollups, its demoted
episodes and nodes, whether the quota was exceeded and the eligible bytes it
measured — or "No maintenance pass yet." It edits the same bounded quota and
retention fields the PATCH route accepts, validates them against the same
bounds and keeps the stored values when a save is refused. Quotas still
demote; they never delete, and a rejected edit leaves the stored values
unchanged.

## Client contract coverage for bot memory (Memory M024)

The bot-memory policy, episode list, harness profiles, evaluation runs,
decision edits, per-bot harness state, decision log and resolved profile are
part of the generated client contract. Each has a named DTO in the contract
schema, and the web imports those DTOs instead of redeclaring a wire shape.
The generated schema and TypeScript are reproducible from their generators; a
hand edit to either is a failure. Route behavior, authorization and status
codes are unchanged, and the episode route stays read-only.

## Store boundary validation (Memory M026)

Memory-harness configuration is validated against the bounded M018 space at
the store boundary on every profile, automated-profile and candidate write,
and again by the server route before it accepts a configuration. The
configured key list, ranges and error text live in the store and the server
imports them, so there is one validator rather than two copies of the
limits. Bot memory-policy ranges are validated at the store boundary and
again by the HTTP route, so a direct store call and a routed write enforce
the same bounds and the same `invalid_memory_policy` response. A rejected
write leaves the previous row unchanged, and the existing SQL checks stay as
the last line of defence.


## Canary observation and fail-closed rollback (Memory M022)

A canary observes the applied profile independently of the shadow gate that
selected it. It runs its own deterministic 64-case fixture
(`m019-canary-hard-v1`, with its own seed and hard-negative distribution) and
reads a bounded production health sample of at most 200 completed root-bot
snapshots per window, compared across the canary window and an equal-length
pre-apply baseline window. The sample reads `runs.memory_snapshot_json`
metadata only — status, item count, rendered bytes, own-memory bytes,
owner-context status and truncation — and never prompt text, provider output or
memory content. It makes no provider call, writes no memory row and adds no
scheduler. The run snapshot records whether any composed section was cut, so a
later canary can read the truncation signal from existing runs.

A health comparison needs at least 20 snapshots in each window and truncation
metadata on every sample. The regression triggers are a snapshot-presence drop
of more than 10 points, a rise of more than 10 points in the omitted or
zero-item rate, a rise of more than 5 points in the owner-context failure or
truncation rate, or a mean-rendered-bytes drop of more than 25%. The
thresholds are named constants with a stated rationale and are not tuned per
bot.

A window that cannot be measured is `unmeasured`, never a pass and never a
revert: the canary extends once by the same window and then settles `kept`
with `canary_result = "unmeasured"`. A settlement failure is recorded as a
bounded pending marker and retried on the next maintenance pass; after three
failed attempts, or 48 hours past the deadline, the same atomic settlement runs
with an explicit revert reason. The resolver fails closed: an active profile
whose canary deadline has passed while its candidate is still applied resolves
to a valid previous profile for the same model key, or to the default, and
records the `canary_unsettled` fallback. The fallback is read-only and the
next successful settlement clears it. A decision is recorded once and is
idempotent, and a model change or a disable still reverts immediately.
