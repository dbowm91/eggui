# Scoped memory

Memory M001 adds durable, owner-controlled reference notes with two scopes:
**global** and **project**; M002 adds asynchronous extraction, derived summaries,
project memory modes and a read-only memory-search tool; M003 adds the
per-conversation incognito switch, which turns memory off for a saved chat;
M005 adds weighted retrieval ranking and segmented prompt-budget allocation;
M011 adds a bounded awareness map and drill-down tools; M012 adds citation and
injection accounting with a default-off retrieval v5 candidate; M013 adds one
unified lexical index over facts, episodes and summary nodes and
query-conditioned agent context. `MEMORY_RETRIEVAL_VERSION` stays 4 on the
default path.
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

## Awareness map (M011)

Every memory-bearing context can carry a bounded **awareness map** derived from
the memory tables, never from the prompt: exact totals and status counts for
facts, episodes and summary nodes; in-context, hidden, cold and quarantined
counts; the top twelve topics and entities; whether the derived scope is
updating; and how many items changed since this owner's previous context.
`memory_awareness_scopes`, `memory_awareness_facets`,
`memory_awareness_cursors` and `memory_awareness_state` (migration 0047) are
derived; triggers keep the scope counts exact and mark facets dirty; a folder
cascade removes its rows. Topics and entities are bounded to 64 bytes and
rendered as quoted single-line data.

- **Effective scope.** Counts use the same effective policy as retrieval: a
  project chat with `inherit_global` counts injected global items as
  in-context, while a project chat without inheritance stays project-only, a
  global chat stays global-only and an agent or bot folder stays folder-only.
- **Gates.** The map appears only when the memory policy is on and the run
  holds `memory_search`. Memory off, incognito, a paused setting, a missing
  policy, an agent without a folder or a disabled tool renders no map and
  performs no cursor write. A composing chat, bot or agent reconciles a dirty
  effective scope before computing the map; preview and oversight use
  `memory_awareness_snapshot`, which is side-effect free and may report a
  scope as `stale`.
- **Cursors.** A composing bot, chat or persistent agent run advances the
  cursor for its effective scopes in the same transaction as the snapshot
  through `set_run_memory_snapshot_and_advance_awareness`. For an agent the
  owner kind is `agent`; for a bot wake it is the bot owner. The cursor is
  monotonic (`(last_seen_at_ms, last_seen_id)` never moves backwards) and is
  scoped to its owner, so two concurrent owners do not hide each other's
  changes. The first composition has no change line; a failed or cancelled
  composition does not advance it.
- **Bounds.** The rendered map fits 1.5 KiB for a bot and 1 KiB for a chat or
  agent inside the existing 12 KiB / 8 KiB block caps. Optional change and
  facet lines are dropped before any required total, state or tool sentence is
  cut. Quarantined content never contributes a facet, title, id or text; only
  its count appears. The map never grows the profile, pinned or `[unverified]`
  reserves. Snapshot bounds use indexed `LIMIT 1` and `COUNT(*)` queries and
  never materialize every row in a scope; dirty-scope reconciliation has one
  10,000-row budget across facts, episodes and summaries for a scope, and a
  capped scope stays dirty and is reported as updating. When the map is
  omitted from a bot block, the ordinary memory block is re-rendered without
  the awareness reserve, matching the chat path.
- **Drill-down.** `memory_search` accepts an optional query plus
  `object_type`, `status`, `kind`, `topic` and `since_ms` filters, returns
  exact totals and stable opaque cursors bound to the filter and scope, caps
  its result at 8 KiB and keeps the 4-call budget. `memory_open` resolves a
  single-prefixed `mem:`, `episode:` or `summary:` id only in the same scope,
  returns the full item and provenance within 4 KiB, keeps its 8-call budget
  and refuses unknown, foreign-scope and quarantined ids with the same
  `not_found` answer.

## Retrieval v5 candidate (M012)

Migration 0048 adds local accounting columns `injection_count`,
`citation_count` and `last_cited_at_ms` to `memories` and an isolated
`memory_fts_v5` table whose rows carry a scope token, so a query is
partitioned by scope at the FTS level. `memory_retrieval_v5` defaults to off;
v4 results, weights and candidate caps are unchanged and
`MEMORY_RETRIEVAL_VERSION` stays 4 unless a v5 run actually executes.

- **Accounting.** Every injected item increments `injection_count`. When the
  final assistant text cites `[mem:n]`, only the cited items increment
  `citation_count` and set `last_cited_at_ms`; a citation that selects a cold
  item also clears `cold_at_ms` in the same transaction (M014). When nothing
  is cited, the fallback increments `use_count`/injection only; it never counts
  as a citation, and injection exposure without a citation never refreshes
  `last_cited_at_ms`.
- **Channels.** With v5 on, retrieval collects bounded channels: the
  scope-partitioned FTS (24-64 candidates), exact title or entity matches (16),
  pinned/profile items (8) and recent active items (16). One optional
  entity-bridged second pass over the top five items runs only when v5 and
  `memory_second_pass_enabled` are both on and adds at most 24 more. The union
  is capped at 128 candidates; cold rows are excluded. No dense channel or
  embedding is read.
- **Scores.** Relevance uses the fixed monotonic transform `x/(x+12)` with
  `K = 12`. `x` is a candidate-local BM25 sum over the same weighted fields
  (title 3.0, content 1.0, retrieval keys 2.0, entities 1.5) with saturated
  term frequency (`k1 = 1.2`) and no corpus IDF or average-length statistic,
  so one strong outlier cannot change any other item's relevance. FTS5's own
  `bm25()` only orders the bounded FTS channel; it is never the relevance
  input. Non-FTS candidates have relevance 0. Recency uses
  `last_cited_at_ms`, falling back to `updated_at_ms`. Scores stay in
  `[0, 1]`, and ties break by update time then id. The setting is read once
  at the start of retrieval, so a concurrent toggle cannot mix v4 and v5 in
  one result.
- **Compatibility.** v5 keeps v4's scope policy, status rules, fail-open
  behavior and 4-call tool budget. A scope or status change between candidate
  collection and scoring is re-checked before scoring. Export format 10 omits
  the counters and the v5 FTS; import resets them and rebuilds the index.

## Unified agent memory (M013)

The subject of a memory read is a chat, an agent or the root bot. A root bot
resolves its hidden folder; a chat resolves global memory or its project plus
inherited global items. One derived index, `memory_unified_index` (migration
0049), maps facts, episodes and summary nodes to the same subject and scope
keys; `memory_unified_fts` is the Porter FTS over it. `memory_search` and
`memory_open` use this index: `object_type` accepts `any`, `fact`,
`episode` and `summary`; `status` accepts `active`, `superseded` and `any`;
`kind`, `topic` and `since_ms` filter further. Paging is opaque and bound to
the filter and scope, totals are exact, each search result is capped at 8 KiB
and the 4-call budget holds. Search and open share one effective-scope
predicate for chats, bots with `inherit_global` and agents, so a global fact
admitted by search is admitted by `memory_open`; a policy that excludes global
facts excludes them from both. Opening an id checks the same subject: an
unknown, foreign or quarantined id answers `not_found` identically. A
quarantined fact is never indexed; folder and agent cascades remove rows;
`rebuild_memory_unified_index` reproduces the index from source.

- **Agent context.** `agent_memory_context` selects an agent's own facts plus
  its own episodes and summary nodes by task goal, acceptance and recent terms
  instead of the fixed newest-100 bundle. With no terms the bounded
  deterministic fallback applies. The block fits 8 KiB with the awareness
  slice included and never returns a wake-brief token. A root bot run gets its
  own folder summary nodes and a populated `project_summary_version` inside
  12 KiB; that version comes from the current level-2 project summary node
  (highest level, newest update), never from a level-1 node, and is `None`
  when there is no project summary. No descendant memory enters the root
  prompt. Rendered ids carry exactly one prefix (`mem:`, `episode:` or
  `summary:`) and every rendered id round-trips through `memory_open` under
  the same policy.
- **Child tools.** A persistent child inherits `memory_search` and
  `memory_open` only when its parent holds them; an ephemeral child is
  stripped; memory-off, incognito and paused gates deny both. A child never
  sees a parent's, sibling's or descendant's subject, and a global chat sees no
  episodes or summary nodes.

## Lifecycle, cold tier and health (M014)

Migration 0050 adds `cold_at_ms` to `memories`, `memory_episodes` and
`memory_summary_nodes`, `cold_count` to `memory_awareness_scopes`, and the
`memory_maintenance_runs` audit table. Cold state is local and derived: export
format 10 does not carry it, and import recomputes every row warm.

- **Eligibility and protection.** `mark_cold_candidates` (setting
  `memory_cold_after_days`, default 180) selects active rows whose
  `COALESCE(last_cited_at_ms, updated_at_ms)` is older than the threshold,
  bounded in rows and wall time, and writes one maintenance-run row with
  scanned, changed, cold-marked and warmed counts; that audit row is
  `scope_key='global', folder_id=NULL`. Level-1 summary nodes are eligible in
  every applicable scope, including a project folder; level-2/project summary
  nodes are excluded. Pinned, profile, user-edited, sensitive and quarantined
  rows never move; injection exposure never counts as a citation. The pass
  never deletes.
- **Warming and owner actions.** A parsed citation of a cold source (a
  pre-numbered `mem:n` fact or a prefixed `mem:`, `episode:` or `summary:`
  source) clears `cold_at_ms` in the same transaction. Existing
  `PATCH /api/v1/memories/{id}` accepts `cold: true|false` (no content change
  and no `user_edited` flag) for prefixed `mem:`, `episode:` and `summary:`
  records, and `restore: true` on a superseded fact. Fact restore reactivates
  the row when its active successor is absent, archived or superseded; an
  unprotected active successor is superseded in the same transaction, while a
  pinned, profile or user-edited successor is refused with
  `409 successor_protected` and nothing changes. A successful restore marks
  the row `user_edited=1`, protecting it from automatic cold.
- **Search and cold injection.** `GET /api/v1/memories` adds a `cold` filter
  and accepts `status=cold` for active cold facts; `MemoryQuery.cold` filters
  the same way. Unified search and open label cold facts, episodes and
  summary nodes and include `cold_at_ms`; ordinary retrieval excludes all of
  them. Only an exact normalized title or entity phrase may add one cold fact,
  after warm items and the awareness slice, in a `[cold]` segment of at most
  1 KiB, never displacing warm items, the map, profile, pinned or summary
  segments; cold episodes and summaries are reachable through their warm
  actions and unified open, not exact prompt injection.
- **Entity-blocked consolidation.** `consolidate_memories` compares candidate
  pairs blocked by shared normalized entities instead of only the first 500
  rows, keeps the 0.85 token-set threshold, skips protected and quarantined
  rows, applies at most 25 ADD-only supersessions in a 60-second pass, writes
  a maintenance-run row, and never deletes.
- **Health and UI.** `GET /api/v1/memories/status?scope=...` adds a `health`
  object scoped to global or one project folder: status counts (active
  including cold, cold, superseded, quarantined), artifact counts, protected
  counts, oldest active time, dirty awareness scopes and the last maintenance
  run for that exact scope. The maintenance lookup matches
  `(scope_key, folder_id)` exactly, so a global run (`scope_key='global',
  folder_id=NULL`) appears only in the global view and never under a project.
  It is owner-only and contains no title, content or id. The Memory settings
  page shows the health panel with refresh/empty/error states, a Cold filter and a
  Cold badge on rows, `Move to cold`, `Warm` and `Restore` actions (disabled
  while busy) and shows the server error for a protected-successor conflict.
  The awareness map carries the cold count within its existing 1.5 KiB / 1 KiB
  slices. `POST /api/v1/memories/rebuild` rebuilds `memory_fts` and
  `memory_fts_v5` in the same immediate transaction; a failure rolls back
  both and leaves the previous indexes usable.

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
  out.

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
- `PATCH /api/v1/memories/{id}` for owner edits; a prefixed `mem:`, `episode:` or `summary:` id accepts cold-state changes only.
- `DELETE /api/v1/memories/{id}`.
- `POST /api/v1/memories/clear` with an explicit `scope` and, for projects, a
  `folder_id`.
- `POST /api/v1/memories/rebuild` to rebuild both derived lexical indexes in one transaction.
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
- The awareness map and unified `memory_search`/`memory_open` are model tools,
  not owner HTTP routes; M011-M013 add no owner route.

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
or an owner-initiated export/backup. M011's awareness tables, M012's citation
counters and v5 index, and M013's unified index are derived and omitted from
export format 10; import rebuilds the indexes, resets the counters and marks
imported scopes dirty for reconciliation.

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
deterministic corpus from a fixed seed and no provider access. Three scales exist:

| Scale | Scenarios | Distractors per focus scope | When |
|---|---|---|---|
| `Standard` | 163 | 216 | the CI gate, about 10 s |
| `Large` | 317 | 2,000 | opt-in (`#[ignore]`), about 32 s |
| `Months` | 2,011 | 7,000 per focus scope plus 8 extra project scopes of 6,500 | opt-in (`#[ignore]` with `EGGUI_MEMORY_EVAL_MONTHS=1`), about 15 min |

`Standard` slices: the retained 33-scenario M002 regression set, 20
information-extraction, 15 multi-session, 15 knowledge-update, 12 temporal, 15
abstention, 15 ranking-stress, a 22-probe paraphrase gate, a 12-probe adversarial
diagnostic set and a 4-probe **bot** slice. `Large` repeats the four ability
slices and ranking three times (each copy carries a `cycleN` marker so titles stay
unique) and seeds 2,000 distractors into both the global and the project store,
for 4,436 stored items. `Months` repeats the generated ability slices 25 times,
seeds 7,000 distractors into each focus scope, adds eight extra project scopes of
6,500 older facts, and spreads timestamps over 180 simulated days; the variant
holds 2,011 scenarios and 69,252 items (9,309 global, 59,943 project). The gate
slices are never repeated, so their numbers stay comparable across scales.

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

### Months scale, v5 comparison and latency (Memory M015)

The opt-in Months run closes M015. At v4 it measured `recall@5 = 0.983`,
`recall@10 = 0.986` and `mrr@10 = 0.913` (n=1,987), `paraphrase_recall@5 =
0.909` and `paraphrase_miss_rate = 0.045` (n=22), with zero scope leaks and
zero stale-current hits (n=2,011). The M004 gate still says **M004 remains
unauthorized**. The retained opt-in v5 comparison measured `paraphrase_recall@5 = 0.000`
and `paraphrase_miss_rate = 1.000` (n=22) against v4 `0.909` / `0.045`
(n=22), so `default_flip = not_authorized`. An earlier v5 FTS row-count and
top-ten diagnostic was not retained as a test or artifact and is not claimed
here.

The awareness slice uses hidden-only denominators over 6 hidden targets
(injected 6, hidden 6): coverage 1.000 and map-then-search recall@5 1.000
(n=6), no-map ablation 0.000 (n=6) and hidden-answer rate 1.000 (n=6). The
agent slice measured goal recall 1.000 (n=3), summary recall 1.000 (n=1),
unified newest-100 baseline across facts, episodes and summary nodes (top-5
cutoff) 0.667 (n=3), root summary visible, and descendant leaks 0 (n=2). The lifecycle slice measured cold search, warm-on-citation, restore,
protected-not-cold and duplicate supersession all at 1.000 (protected n=4),
with ordinary-context cold rows 0 (n=1). Replay ran 60 compactions, 500 wakes
and 60 immutable span nodes with a 2,632-byte maximum rolling summary; the
30/90/180-day checkpoints all retained the durable fact, kept the unextracted
fact absent and stayed within the context bound.

The latency matrix measures 1,000, 10,000, 50,000 and 100,000 items with 8
queries, 5 warm-ups and 40 samples per operation. After Memory M016's
covering-index migration and split global/project lookups, the 50k awareness
snapshot meets its 15 ms reference target at p95 3.815 ms. The 50k fact v4
p95 183.452 ms (target 75 ms) and unified search p95 302.100 ms (target
100 ms) remain missed; they block any default retrieval flip. Awareness is
stale above the 10,000-row bounded reconciliation cap at 50k and 100k. The
full p50/p95/p99 matrix, host, seed, commands and the M015 evidence tables
are in
[`plans/closure/memory/015-status.md`](../plans/closure/memory/015-status.md);
the post-M016 rerun and M017 evidence are in
[`plans/closure/memory/017-status.md`](../plans/closure/memory/017-status.md).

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
superiors are refused. The agent context builder includes only the persistent
agent's own folder, in an 8 KiB reference-only block. Descendant memory is not
added to the root prompt. Notes and blackboard entries remain outside memories
and retrieval.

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
