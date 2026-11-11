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
scopes, returns title/content/validity/scope/source, cannot write, and is absent
when memory is paused, the conversation is in incognito (memory off), the project
mode is `off`, or the run is deep research.

## Transparency

On completion, the store adds a display-only `memory_sources` content part to the
assistant message from that run's snapshot (at most 16 items and 16 KiB) and
increments per-item use counters. Provider assembly reads only text and
attachment parts, so memory sources never return to the provider as memory text;
message FTS extracts only text parts, so they never become search results. The
UI renders the part as an accessible "Used N memories" disclosure with title,
kind and scope, plus a stale-data warning.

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
retrieval. Jobs and summaries are local-only and are not in portable exports.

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
retirement is inspectable but not yet reversible in the UI.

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
deterministic corpus from a fixed seed and no provider access: 159 scenarios and
606 stored items (341 global, 265 project), with at least 200 distractors per
focus scope. Slices are the retained 33-scenario M002 regression set, 20
information-extraction, 15 multi-session, 15 knowledge-update, 12 temporal, 15
abstention, 15 ranking-stress, a 22-probe paraphrase gate and a 12-probe
adversarial diagnostic set.

The paraphrase slice is the gate that decides whether semantic retrieval is ever
authorized. A probe contains none of its target's title tokens, shares at most
two content tokens of four or more characters with the target, and every shared
token also appears in at least five distractor memories, so no single token
isolates the answer and ranking has to do the work. The adversarial slice shares
no content token of five or more characters at all; a lexical system failing it
is guaranteed, so it is reported and excluded from the gate.

Measured at retrieval version 4: `recall@5=0.903`, `recall@10=0.904`,
`mrr@10=0.824`, `paraphrase_recall@5=0.955`, `paraphrase_miss_rate=0.045`, zero
scope leaks, zero stale-current hits, about 10 seconds of test time. Only the 12
adversarial probes miss by construction. The M004 gate
(`paraphrase_recall@5 < 0.80` or `paraphrase_miss_rate >= 0.15`) is therefore
**not met**, and semantic retrieval is not authorized.

The 33-scenario M002 numbers recorded in
`plans/closure/memory/002-status.md` are historical: that corpus reuses seed
vocabulary in its queries and cannot measure ranking quality in either
direction. Live provider extraction quality, latency and cost remain unmeasured
without a live smoke.
