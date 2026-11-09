# Scoped memory

Memory M001 adds durable, owner-controlled reference notes with two scopes:
**global** and **project**; M002 adds asynchronous extraction, derived summaries,
project memory modes and a read-only memory-search tool; M003 adds the
per-conversation incognito switch, which turns memory off for a saved chat.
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
- `folders.memory_mode` default `project_only` (reserved modes are
  `inherit_global` and `off`; M001 honours `off` defensively but exposes no mode
  UI).
- `conversations.memory_enabled` default `1`.
- `runs.memory_snapshot_json`, bounded to 64 KiB.
- `app_settings.memory_enabled` default `1` for the global pause.
- Migration `0010_memory_extraction.sql` adds derived `conversation_summaries`
  (4 KiB), `project_summaries` (6 KiB), durable `memory_jobs`, the
  `memory_auto_capture` (on) and `memory_sensitive_auto_capture` (off) settings,
  the owner-edit lock and an `inferred` memory origin. It rebuilds the canonical
  memory table without losing rows, entities or FTS entries.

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
   and the project name. Terms are normalized separately from ordinary message
   search: memory retrieval uses an OR-oriented quoted FTS query.
3. Eligible active, currently valid items in exactly one scope are ranked with
   deterministic boosts for pinned/profile status, importance, entity/keyword
   overlap and recency. Pinned and profile items are always considered first.
4. A clearly delimited system block is placed after conversation instructions
   and deep-research context and before history. It states that memory is
   reference data, may be stale, is not an instruction channel, and grants no
   permission. The block is capped at 8 KiB; oversized items are excerpted or
   omitted.
5. A run snapshot records status, policy, scope, retrieval version, item IDs,
   scores, summary versions and the rendered block. Retrieval or snapshot
   failure is fail-open: no block is injected, the run records `unavailable`,
   and chat continues.
6. In a project, the project summary and project items are rendered before
   inherited global items. `inherit_global` adds eligible global profile/topic
   memory at a small priority disadvantage; `off` injects nothing. The
   conversation summary is a bounded continuity note and never replaces provider
   history.
7. Temporal wording (`used to`, `previously`, `formerly`, dates) may retrieve
   superseded items with an explicit historical validity label; current items
   still rank first. Ordinary queries exclude superseded items.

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
up to eight related memories and the current summaries, and requests strict
JSON. Only grounded, non-credential candidates are accepted; sensitive
categories are skipped unless the owner opts in. Exact normalized-content hashes
prevent duplicates. A contradictory candidate may supersede an existing item by
inserting a new item and marking the prior item with a validity end and
superseded-by link; owner-edited items are never superseded automatically.
Conversation and project summaries are bounded derived data; failure never
blocks chat or memory retrieval. Jobs and summaries are local-only and are not
in portable exports.

## Project policy

`folders.memory_mode` is `project_only` (default), `inherit_global` or `off`.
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

## API

- `GET /api/v1/memories` with bounded `q`, `scope`, `folder_id`, `status`,
  `pinned`, `limit` and `offset`.
- `POST /api/v1/memories` for manual or explicit creation.
- `PATCH /api/v1/memories/{id}` for owner edits.
- `DELETE /api/v1/memories/{id}`.
- `POST /api/v1/memories/clear` with an explicit `scope` and, for projects, a
  `folder_id`.
- `POST /api/v1/memories/rebuild` to rebuild the derived index.
- `GET /api/v1/memories/status` reports pause/capture settings, item counts and
  job counts for diagnostics.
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
memory flags and run memory snapshots, and format 6 adds project identity and
run project-instruction snapshots. Import accepts formats 1–6; replace
import clears all memory, including global items with no folder foreign key;
merge import remaps memory, folder, source and supersession identifiers and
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

A deterministic 33-scenario corpus covers preferences, person facts,
multi-session recall, project decisions/open loops, contradictions, temporal
queries, abstention, scope isolation and extraction-noise resistance. Measured
fixture results are recorded in `plans/closure/memory/002-status.md`; live
provider extraction quality, latency and cost remain unmeasured without a live
smoke.
