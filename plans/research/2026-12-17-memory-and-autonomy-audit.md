# Memory and autonomous-execution audit — 2026-12-17

Status: research note (no closure record required; see [planning process](../003-planning-process.md)).
Repository baseline: commit `8fd8325` ("docs(plans): integrate local client contract"), branch
`feat/auto-20261217-5706c8ba`, schema 46, `MEMORY_RETRIEVAL_VERSION = 4`.
Method: static inspection of the store, server, schema and existing plans/closures, plus a
targeted review of external memory-system research. No product code was changed and no tests
were run for this note; every line number below is against the baseline above. Prior live-data
figures quoted from earlier records are marked as such.

## 1. Executive summary

EggUI's memory system is careful about the hard safety properties — scope isolation,
provenance grounding, owner control, fail-open retrieval and the M004 gate — but it is still
optimised for a small, owner-curated corpus whose relevant items are expected to match the
current prompt. It is not yet optimised for a bot or agent that runs for months, accumulates a
large body of facts, and has had its context compacted many times.

The main conclusions:

1. **The agent cannot see what it does not know.** Context blocks inject only the top-ranked
   items for the current query (at most 32 candidates, 12 KiB for a bot, 8 KiB for a chat or
   agent). Nothing tells the model that the other items exist, how many there are, which topics
   they cover or what changed since the last wake. The requested preemptive memory map does not
   exist yet.
2. **The memory layers are write-only beyond `memories`.** `memory_episodes` and
   `memory_summary_nodes` are written on task/wake/chat settle and compaction, but retrieval and
   `memory_search` read only `memories`. Non-root agents receive a fixed newest-100 bundle of
   each table — query-independent, truncated in fixed order into 8 KiB — and the root bot's
   composed context never reads the summary nodes or project summary at all.
3. **Lexical retrieval does not scale cleanly.** The FTS collector takes the 24 best raw BM25
   rows per scope *before* applying the weighted score, normalises relevance by the best
   candidate in that set, and computes recency from exposure (`last_used_at_ms`) rather than
   citation. A larger corpus makes candidate starvation and outlier compression more likely.
   The second-pass setting exists but no second pass runs. Dense retrieval remains
   unauthorised.
4. **The root agent's autonomous memory write path is dead.** `quarantine_memory` rejects a
   root because its `folder_id` is `NULL` by design; `quarantined_memory_segment` has the same
   assumption; and `memory_remember` requires a task item assigned to the agent. The
   auto-promotion branch in `agents.rs` is therefore unreachable for the root, despite the
   Agents 002 closure record claiming main-agent writes are promoted. ADR-0027 also permits
   stored tool-result evidence, but tool results are not durably stored and the resolver only
   checks task results. The dream proposal path works mechanically, but the owner must apply
   every proposal and the earlier record shows proposals expiring unread.
5. **Long-horizon continuity is lossy and wakes are fragile.** Compaction replaces the rolling
   summary with a 4 KiB deterministic digest that carries only the first 2 KiB of the previous
   summary and 160-character lines; the single conversation summary node is overwritten in
   place on each compaction, so there is no growing summary tree. A transient provider failure
   settles a wake as failed with no retry, so the autonomous chain can stop until the next
   scheduled wake. In a wake, `ask_question` blocks for up to 30 minutes while occupying one of
   only two global wake slots.
6. **Evaluation stops before the problem starts.** The deterministic corpus reaches 4,436
   items and 317 scenarios. There is no 50k+ scale tier, no awareness metric, no agent-artifact
   slice, no months-long compaction/wake replay and no latency gate beyond the large corpus.
7. **The safety gates remain intact and must stay authoritative.** Memory M004 is
   unauthorised because the measured large-corpus paraphrase numbers are inside the gate
   (`paraphrase_recall@5 = 0.864`, `paraphrase_miss_rate = 0.091` at 4,436 items; standard
   corpus `0.955` / `0.045` at 612 items — both from Memory M010, not newly measured here).
   A new scoring default or a dense channel requires new evidence, a new ADR and owner
   approval. Nothing in this plan set changes `MEMORY_RETRIEVAL_VERSION = 4` on the default
   path.

## 2. Audit findings

Severity reflects impact on a months-scale autonomous bot: **Critical** blocks the core
learning loop or risks silent loss; **High** causes material recall, continuity or reliability
loss; **Medium** is a scaling or observability limitation; **Low** is a boundary or cleanup
issue.

### 2.1 Context awareness and retrieval

| ID | Severity | Finding and evidence | Consequence |
|---|---|---|---|
| MEM-01 | High | **No preemptive memory awareness.** Bot, chat and agent context blocks inject only query-selected items (`crates/eggui-server/src/memory.rs:12`, `crates/eggui-server/src/bots/context.rs:33,47`, `crates/eggui-server/src/agents.rs:2013`). No code counts or summarises eligible items that were not injected; `bots/context.rs:853` records `project_summary_version: None`. | After repeated compaction the model cannot know a topic was ever learned, so it does not search. Memory beyond the current query is effectively invisible. |
| MEM-02 | High | **Candidate cap before weighted scoring.** `MEMORY_FTS_CANDIDATES = 24` and `MEMORY_PINNED_CANDIDATES = 8` (`crates/eggui-store/src/lib.rs:14908-14909`); the FTS query orders by raw `bm25`, importance and update time and limits to 24 (`lib.rs:14915-14960`) before `score_memory_candidates` applies weights (relevance 3.0, importance 2.0, pinned 2.0, scope boost 5.0; `lib.rs:1926-1941`). The cap applies per scope, not globally. | With a large corpus, a common term can fill all 24 slots with weak matches and exclude a lower-BM25 item that the weighted score would rank in the top five. |
| MEM-03 | High | **Outlier-sensitive relevance normalisation.** Relevance is `(-bm25 / max_relevance)` over the candidate set (`lib.rs:14987,15000`). | One very strong match compresses every other item's relevance component toward zero; rankings depend on what else happened to match. |
| MEM-04 | Medium | **Recency measures exposure, not usefulness.** `recency_at = last_used_at_ms.unwrap_or(updated_at_ms)` (`lib.rs:15003`). `last_used_at_ms` is updated for every injected item, while `use_count` counts citations only when the final text cites `[mem:n]` and otherwise falls back to incrementing every injected item (`lib.rs:13712-13725`). | Injected items stay "recent" regardless of whether they helped (rich-get-richer); uninjected items age purely by edit time. |
| MEM-05 | Medium | **Sparse lexical expansion and an inert second pass.** Term budget is 8 prompt + 4 recent terms (`lib.rs:14002-14003,14051`); the FTS query builds exact/prefix, `-y` root and `-ment` base alternatives OR-joined (`lib.rs:14066`); entities are indexed but never used to expand a query. `memory_second_pass_enabled` exists, defaults to 1 and is read/written (`crates/eggui-store/src/agent_memory.rs:406-411`), but no second pass runs (also recorded in `plans/closure/autonomy/005-status.md`). | Multi-hop or entity-bridged recall relies entirely on one term pass; a stored setting promises behaviour that does not exist. |
| MEM-06 | Medium | **`memory_search` is single-query, unpaginated and byte-unsafe.** Handler limits calls to 4 per run and passes `limit = 8` (`crates/eggui-server/src/main.rs:12486,12534`); schema only accepts `query` (`main.rs:6514-6529`); no total, filters, cursor or item type; the final truncation is `.chars().take(8 * 1024)` (`main.rs:12570`), which allows up to roughly 32 KiB of UTF-8, while the loop checks `payload.len()` only after appending (`main.rs:12560`). | The model cannot page, filter or know how many matches exist; a multi-byte-heavy result can exceed the intended cap. |
| MEM-07 | High | **Episodes and summary nodes are never retrieved.** Writers exist (`crates/eggui-store/src/agent_memory.rs:174-260,285-395`), but the only reader is `agent_memory_bundle` (`agent_memory.rs:108-131`), which loads `LIMIT 100` newest rows per table in fixed order. Neither `retrieve_memories_with_policy` nor `memory_search` can see them. | Episodic and summary knowledge becomes invisible once it is older than the newest rows or squeezed out of 8 KiB. There is no summary tree in retrieval terms. |
| MEM-08 | High | **Agent context is query-independent and fixed-order.** `build_agent_context` calls `agent_memory_bundle` (`crates/eggui-server/src/agents.rs:2154-2162`); `render_agent_memory_block` concatenates active memories, then episodes, then nodes until the 8 KiB block limit (`agents.rs:2013-2074`). The task item goal and acceptance are in context (`agents.rs:2098-2115`) but are not used as a retrieval query. | New items crowd out older relevant items; a task's own goal has no effect on which memory is shown. |
| MEM-09 | Medium | **Root bot context omits summary hierarchy and project summary.** The bot memory block retrieves only `memories` (`crates/eggui-server/src/bots/context.rs:776-853`) and sets `project_summary_version: None`. | The root — the bot most likely to run for months — never sees the level-1/level-2 summary nodes or project summary that compaction produces. |
| MEM-10 | Medium | **Persistent children do not receive memory read tools by default.** Delegation auto-adds only protocol tools (delegate/ask/report/request) and passes the parent's tool set through (`crates/eggui-server/src/agents.rs:2517-2536`); `memory_search` must be explicitly requested by the parent. Ephemeral agents are stripped of `memory_search` and `memory_remember` (`crates/eggui-server/src/main.rs:14379-14381`). | A persistent lead or subagent may own a memory folder but have no way to search it unless the parent remembered to grant the tool; future `memory_open` needs the same attenuation check. |

### 2.2 Autonomous write path and learning loop

| ID | Severity | Finding and evidence | Consequence |
|---|---|---|---|
| AUTO-01 | Critical | **Root main-agent `memory_remember` is unreachable.** Root agents are created with `kind='main'` and `folder_id=NULL` (`crates/eggui-store/src/lib.rs:4543`; schema check `crates/eggui-store/migrations/0040_agents_groups_and_work_items.sql:25-32`). `quarantine_memory` rejects any persistent active agent whose `folder_id` is `None` (`crates/eggui-store/src/agent_grants.rs:944-950`). `quarantined_memory_segment` also reads `agents.folder_id` directly (`agent_grants.rs:995-1000`), so root gets an empty segment. Other readers already resolve the bot folder with `COALESCE(a.folder_id, bf.id)` (`crates/eggui-store/src/agent_memory.rs:113-116`). | Every root `memory_remember` call fails; the auto-promotion branch at `crates/eggui-server/src/agents.rs:3428-3447` never runs for the root, contradicting the Agents 002 closure record. The root bot cannot use its own write tool. |
| AUTO-02 | Critical | **Evidence resolution only covers task items, and tool results are not durably stored.** `quarantine_memory` reads `task_items.result_json.evidence` for `item_id` assigned to the agent (`agent_grants.rs:950-965`); `memory_remember` requires `item_id` (`crates/eggui-server/src/agents.rs:3404-3415`, definition `agents.rs:2255`). ADR-0027 decision 7 permits "a task result's evidence field or a stored tool result", but messages only permit user/assistant/system roles (`crates/eggui-store/migrations/0001_initial.sql:25`) and only final assistant messages are committed (`crates/eggui-store/src/lib.rs:13816`); no durable table stores tool outputs. | A root wake that reads a disk check, a file, or an MCP tool has no evidence source it can cite. Even after fixing AUTO-01, root learning from autonomous tool work remains impossible without a new evidence path. |
| AUTO-03 | High | **Auto-promotion trust boundary was not re-examined when evidence expands.** `handle_memory_remember` promotes any successful write by an autonomous root (`agents.rs:3428-3447`). Today only task-result evidence can pass; if tool-result evidence is added without tiering, prompt-injected or web-derived text quoted from a tool output would become active memory automatically. | Violates ADR-0027's quarantine rule and the poisoning-resistance principle. Tool-derived evidence must stay quarantined unless a new ADR explicitly authorises otherwise. |
| AUTO-04 | High | **Proposals require owner action and expire unread.** M013 proposals are owner-applied only; `memory_propose` resolves a quote in the bot's branch and taints wake assistant prose (`crates/eggui-server/src/main.rs:10811-10920`; `crates/eggui-server/src/memory_worker.rs:653-668`; closure `plans/closure/bots/013-status.md`). ADR-0027 records that 11 proposals were all expired and none applied. Pending proposals are not surfaced in the bot's context, and routes are per-proposal only (no bulk action found). | The bot's autonomous dream work produces review debt instead of learning. The only ways to learn without the owner are extraction of owner turns and (once AUTO-01/02 are fixed) evidence-grounded `memory_remember`. |
| AUTO-05 | Medium | **No proposal awareness or bulk review.** ADR-0027 decision 8 calls for bulk actions in one transaction; the current routes are `GET`, per-proposal `apply` and per-proposal `reject` (`crates/eggui-server/src/main.rs:1305-1313`). | Reviewing months of proposals is impractical, encouraging expiry and silent loss. |

### 2.3 Long-horizon execution and continuity

| ID | Severity | Finding and evidence | Consequence |
|---|---|---|---|
| AUTO-06 | High | **Compaction is lossy by construction.** Thresholds are 200 messages / 96 KiB; the digest carries only the first 2 KiB of the previous summary and appends one 160-character line per message into a 4 KiB summary (`crates/eggui-server/src/bots/compaction.rs:13-22,135-172`). | Every generation drops older detail beyond the carry; facts not captured by extraction before they leave the digest are lost from context. |
| AUTO-07 | High | **The summary "tree" does not accumulate.** `upsert_conversation_node` uses one deterministic id per `(agent, conversation, branch)` and upserts in place (`crates/eggui-store/src/agent_memory.rs:299-326`); `upsert_project_node` uses one id per folder (`agent_memory.rs:328-350`). Version increments but previous span summaries are overwritten. | Even if M013 indexes nodes, only the latest conversation summary node exists; there is no durable per-compaction span history to retrieve. |
| AUTO-08 | High | **Compaction does not check extraction.** `compact_bot` computes a digest and installs the summary (`compaction.rs:60-115`) without enqueueing or checking a memory extraction job for the pending span; extraction jobs are normally queued on run settle with coalescing (`lib.rs:8380-8435`). | If extraction is absent, failed or coalesced past an outage, compaction can advance the context watermark over a span whose facts were never extracted. Raw messages remain in the DB, but nothing tells the model or owner that the span is unextracted. |
| AUTO-09 | High | **Transient wake failures terminate the chain.** `finish_for_run` maps a failed run to a failed wake and commits that state; there is no retry/backoff path (`crates/eggui-server/src/bots/wakes.rs:125-190`). `bot_wakes` has `attempts` but no retry linkage (`crates/eggui-store/migrations/0028_bot_wakes.sql:26-46`). | One provider outage or timeout can end an autonomous work chain until a separately scheduled wake exists; a dream failure can likewise be missed. |
| AUTO-10 | High | **`ask_question` blocks a wake and a global slot.** `QUESTION_WAIT_TIMEOUT` is 30 minutes (`crates/eggui-server/src/main.rs:10377`); the handler waits on the in-memory question registry (`main.rs:10392-10480`), while only two wakes may run globally (`crates/eggui-server/src/bots/wakes.rs:28`). Only scheduled-task runs are refused the tool. | An unattended wake asking a question sleeps for half an hour and can starve other bots; the answer likely never arrives and the run resumes with "nobody answered". |
| AUTO-11 | Medium | **No wake fairness or observability of retries.** The scheduler claims one due wake per tick up to the global cap (`wakes.rs:478-495`); the schema's one-open-wake index per bot prevents overlap (`migrations/0028_bot_wakes.sql:45-46`), but there is no per-bot fairness ordering or retry state in the context. | Multiple active bots can contend for two slots; failed and retried wakes are hard to distinguish in the recent-outcomes context. |
| AUTO-12 | Medium | **Wake context documents a proposal-only learning loop.** `CLOSING_RULE` tells the bot to `memory_propose` durable facts and not assume they are stored (`crates/eggui-server/src/bots/brief.rs:42`); combined with AUTO-02 and AUTO-04 this gives a wake no usable write path for tool-derived facts. | The closing instruction asks for behaviour the harness cannot complete. |

### 2.4 Lifecycle, scale and evaluation

| ID | Severity | Finding and evidence | Consequence |
|---|---|---|---|
| MEM-11 | Medium | **No cold tier, decay or reversible retire.** Active rows accumulate; consolidation is lexical token-set Jaccard >= 0.85 with at most 500 scanned rows, 25 supersessions and 60 seconds per pass (`lib.rs:1760-1763,8968`). M008 closure explicitly leaves automated pruning and owner restore as future work. | Hot storage and candidate pressure grow without bound over months; old never-cited items remain as expensive as fresh ones; superseded rows have no owner-facing restore. |
| MEM-12 | Medium | **There is no memory health surface.** Counts exist only as table counts (`lib.rs:7615-7650`); no per-scope health API/panel shows hot/cold/superseded/quarantined growth, duplicate pressure, last consolidation or extraction lag. | The owner cannot see sprawl or silent failures until recall degrades; the bot cannot report its own memory state. |
| MEM-13 | Medium | **Evaluation stops at 4,436 items.** `CorpusScale` has only `Standard` and `Large` (`crates/eggui-server/src/memory_eval.rs:1854-1885`); Large is 317 scenarios / 4,436 items, with a paraphrased gate decision recorded in M010. There is no awareness slice, agent-artifact slice, cold-tier slice, months replay or latency gate above the large corpus. | Behaviour at 50k+ items and after hundreds of compactions is assumed rather than measured; the requested awareness mechanism would ship without a metric. |
| MEM-14 | Low | **The schema already reserves derived embeddings, unused.** `memory_embeddings` exists with cascading cleanup (`crates/eggui-store/migrations/0043_agent_memory.sql:38-51`), while hybrid is off (`crates/eggui-store/src/agent_memory.rs:397-405`). | Not a defect; a reminder that dense work must stay gated and derived vectors are never exported. |

### 2.5 Invariants confirmed intact

- **Scope resolution and isolation:** policy is computed in `crates/eggui-server/src/memory.rs:409-482`; bot memory policy gates retrieval and the tool flag (`crates/eggui-server/src/main.rs:13989-14010`); ephemeral agents have no folder and are stripped of memory tools (`main.rs:14379-14381`); `agent_memory_bundle` reads only the agent's folder (`crates/eggui-store/src/agent_memory.rs:118-131`); root oversight is read-only (`agent_memory.rs:86-105`).
- **Provenance and server-authored exclusion:** extraction rejects tainted assistant-only quotes and excludes wake briefs (`crates/eggui-server/src/memory_worker.rs:653-668,775-790`); proposals resolve quotes against the branch and re-resolve at apply time (closure `plans/closure/bots/013-status.md`).
- **Owner control and no silent rewrite:** proposals never delete or rewrite; supersession is ADD-only; owner can edit/delete.
- **Fail-open:** retrieval errors return omitted context and chats continue (`crates/eggui-server/src/bots/context.rs:803-812`; `crates/eggui-store/src/lib.rs:3930-3980`).
- **M004 gate:** `MEMORY_RETRIEVAL_VERSION = 4` (`crates/eggui-store/src/lib.rs:94`); gate remains unauthorised per M010 and `architecture/memory.md` §"Dense retrieval is deliberately not enabled".

## 3. External research synthesis

The sources below were fetched or searched on 2026-12-17. Only ideas relevant to a local-first,
SQLite-backed, owner-controlled agent are extracted; benchmarks are not treated as verdicts.

| Area | Source | Useful finding | What EggUI should take |
|---|---|---|---|
| Virtual context / paging | MemGPT — <https://arxiv.org/abs/2310.08560> | Treats context as a small "main memory" and external storage as paged memory, using explicit tool calls to move information across the boundary. | The agent needs an explicit way to know the external store exists and page into it; a small map plus drill-down tools is the local analogue. |
| Progressive disclosure | OpenAI Agents SDK sandbox memory — <https://openai.github.io/openai-agents-python/sandbox/memory/> | At run start injects a small `memory_summary.md` (tips, preferences, available memories); the agent searches `MEMORY.md` by keywords and opens `rollout_summaries/` only when detail is needed. Two-phase generation: conversation extraction, then layout consolidation into `MEMORY.md` and `memory_summary.md`; stale memory is treated as guidance. | Adopt the three-level shape: **bounded summary/map in context → index search → full-item open**. Keep the map derived, explicit about what is *not* shown, and treat memories as reference data. |
| Memory taxonomy | CoALA — <https://arxiv.org/abs/2309.02427>; MIRIX — <https://arxiv.org/abs/2507.07957> | Separates episodic, semantic and procedural (and in MIRIX additional resource/knowledge) memory stores with different write/read paths. | EggUI already has facts, episodes and summaries; make them all retrievable and labelled rather than leaving two layers write-only. Procedural skills are out of scope for this line (skills/plugins are separate). |
| Hierarchical storage | MemoryOS — <https://arxiv.org/abs/2506.06326> | Short/mid/long-term tiers with dialogue-chain FIFO and segmented page organisation plus update/retrieval modules. | Adopt tiers as a **retrievable cold tier** with reversible transitions, not deletion; keep the context block bounded and let search/awareness cover the long tail. |
| Relevance + recency + importance | Generative Agents — <https://arxiv.org/abs/2304.03442> | Memory stream retrieval combines recency, importance and relevance; reflection synthesises higher-level observations. | Keep the weighted score but measure recency by citation/update rather than exposure; use dream/consolidation as the reflection phase (off the hot path). |
| Temporal knowledge updates | Zep/Graphiti — <https://arxiv.org/abs/2501.13956>; LongMemEval — <https://arxiv.org/abs/2410.10813> | Bi-temporal fact validity and episodes; LongMemEval tests information extraction, multi-session reasoning, temporal reasoning, knowledge updates and abstention over long histories. Optimisations include session/round decomposition, fact-augmented key expansion, time-aware query expansion and value granularity. | Add deterministic entity/term expansion and temporal filters/second pass (no model call), keep validity windows and supersession; evaluate temporal and knowledge-update slices at scale. A graph DB is unnecessary now. |
| Agentic memory / links | A-Mem — <https://arxiv.org/abs/2502.12110>; HippoRAG — <https://arxiv.org/abs/2405.14831> | Notes with contextual descriptions/keywords/tags and dynamic links; knowledge-graph indexing with personalised PageRank for multi-hop retrieval. | Add lightweight entity-linked second-pass retrieval and entity facets in the awareness map; defer graph structures until evidence shows lexical second pass is insufficient. |
| Background consolidation | Letta sleep-time compute — <https://www.letta.com/blog/sleep-time-compute/> | Background "sleep-time" agents reorganise memory and precompute context while the interactive agent is idle. | EggUI's dream/maintenance pass is already the right place for consolidation, cold marking and index refresh; keep the retrieval hot path model-free. |
| Workload-adaptive fusion | AgentIR — <https://arxiv.org/abs/2605.25092> | Workload-adaptive cascade/fusion over lexical and dense retrieval with metadata/temporal filters; different question types favour different fusion. | Design retrieval as bounded channels with deterministic fusion behind an opt-in setting; keep dense optional and gated, measure ablations rather than assume one winner. |
| Memory poisoning | Memory Poisoning Attack and Defense on Memory Based LLM-Agents — <https://arxiv.org/abs/2601.05504> | Persistent memory is an attack surface; poisoning can survive across sessions and needs write-time provenance/defence. | Strengthen quarantine and trust tiers: tool-result evidence must not auto-promote; only evidence-verified, policy-approved writes become active; keep owner audit and caps. |

### 3.1 What to adopt, what to defer

**Adopt now (this plan set):**
- Progressive-disclosure **memory map** in every memory-bearing context, with hidden counts,
  topic/entity facets, status breakdown and recent changes, plus paginated/filterable search
  and an `memory_open` drill-down (Memory M011).
- Scale-hardened lexical candidate generation, fixed monotonic relevance normalisation,
  citation-based recency, bounded deterministic second pass, all behind an opt-in v5 candidate
  setting (Memory M012).
- Unified retrieval and tooling over `memories`, `memory_episodes` and `memory_summary_nodes`;
  query-conditioned agent context; root bot summary awareness (Memory M013).
- Reversible cold tier, improved bounded consolidation and memory health surface (Memory M014).
- Deterministic months-scale evaluation, awareness metrics and gate dossier (Memory M015).
- Correct root/tool write path, durable tool-result evidence and tiered quarantine; proposal
  review improvements (Agents 003).
- Wake retry/backoff, non-blocking durable owner questions and durable per-compaction span
  summaries with extraction-before-compaction (Agents 004).

**Defer or reject:**
- External vector/graph databases, remote memory services, cross-bot shared memory.
- Model calls in the retrieval hot path or model-driven query rewriting.
- Dense embeddings or a default retrieval-version bump before M015 evidence and a new ADR.
- Auto-applying assistant/tool prose to active memory; auto-apply of supersessions/protected
  targets; automatic deletion of memory.
- Injecting all memory pointers into context; the map must stay bounded and drill-down must
  carry the detail.

## 4. Design: what "knowing what it doesn't know" looks like

The awareness block is a **derived, read-only map of the effective memory scope**, rendered
inside the existing memory budget so no context cap grows:

1. **Scope and policy first.** Build nothing when memory is off, incognito/paused, or the
   effective policy is unavailable. The map uses the same folder/global resolution as
   retrieval; an agent sees only its own folder, never a parent, sibling or descendant.
2. **Exclude what is already shown.** After retrieval selects items, compute counts against
   the full eligible corpus minus injected ids. The header states totals by artifact type
   (facts, episodes, summaries) and status (active, cold, superseded, quarantined count only),
   and how many items are *not* in context.
3. **Topic/entity facets and recency.** List the top entity/topic facets with item counts,
   plus new/updated items since the owner/agent's last context (stored in a cursor updated
   with the run snapshot). This gives the model names to search for even when the item text is
   absent.
4. **Explicit tool contract.** "This is an index, not the memories. Use `memory_search` with
   filters (`query`, `type`, `kind`, `status`, `topic`, `since`, `limit`, `cursor`) and
   `memory_open` for the full item and provenance." Search returns totals/paging and byte-safe
   snippets; open returns a bounded full record. Quarantined items are never exposed through
   these read tools (they keep the bounded `[unverified]` segment).
5. **Maintenance.** The derived index is updated in the same transaction as memory writes or
   via a bounded rebuild in the maintenance pass, with an exact-count invariant test and a
   visible "index updating" marker when stale. Backfill runs in the migration; export/import
   rebuilds it rather than exporting derived data.

Budgets are fixed: inside the existing 12 KiB bot memory block, 1.5 KiB for the map; inside
the 8 KiB chat/agent memory block, 1 KiB (with the existing unverified reserve preserved).
Everything is UTF-8 byte-counted, deterministic and fail-open.

## 5. Implementation plan set

| ID | Plan | Purpose | Status | Hard / operational dependency | Provisional migration |
|---|---|---|---|---|---|
| Memory M011 | [Memory awareness map and drill-down tools](../implementation/memory/011-memory-awareness-map-and-drilldown.md) | Map of hidden memory, cursors, paginated search, `memory_open` | **ready** | None open (M009/M010 closed) | next free (0047 if first) |
| Memory M012 | [Retrieval scale and ranking hardening](../implementation/memory/012-retrieval-scale-and-ranking-hardening.md) | Scope-partitioned candidates, monotonic relevance, citation recency, second pass behind `v5` opt-in; v4 default unchanged | **ready** (default flip blocked on M015 + new ADR) | M015 evidence + new ADR for any default/version change | next free (0048) |
| Memory M013 | [Unified agent-memory retrieval and context](../implementation/memory/013-unified-agent-memory-retrieval.md) | Index episodes/summary nodes, unify search/open, query-conditioned agent/root context, tool attenuation | **blocked on M011** | HARD M011; soft M012 | next free (0049) |
| Memory M014 | [Memory lifecycle, cold tier, consolidation and health](../implementation/memory/014-memory-lifecycle-cold-tier-and-health.md) | Reversible cold tier, restore, bounded entity-blocked consolidation, health metrics/UI | **blocked on M011–M013** | HARD M011, M012, M013 | next free (0050) |
| Memory M015 | [Long-horizon evaluation at months scale](../implementation/memory/015-long-horizon-evaluation-at-months-scale.md) | 50k+ scale, awareness/agent/lifecycle slices, months replay, latency, gate dossier | **blocked on M011–M014** | HARD M011–M014; unchanged M004 gate | none |
| Agents 003 | [Autonomous memory write path and learning loop](../implementation/agents/003-autonomous-memory-write-path-and-learning-loop.md) | Fix root folder/segment, durable tool-result evidence, trust tiers, bulk proposals, ADR-gated auto-apply | **ready** (WP1–WP4; WP5 requires new ADR) | HARD Agents 002 closed; new ADR for WP5 | next free (0051) |
| Agents 004 | [Long-horizon continuity and wake resilience](../implementation/agents/004-long-horizon-continuity-and-wake-resilience.md) | Wake retries/backoff, non-blocking owner questions, fair scheduling, per-span durable summaries, extraction-before-compaction | **blocked on M013** | HARD M013; soft Agents 003 | next free (0052) |

Every plan follows [the planning process](../003-planning-process.md) §2 and includes typed
dependencies, inspected evidence, invariants, work packages, failure semantics, migration,
tests, acceptance, stop conditions and closure handoff.

## 6. Sequencing and constraints

1. **Start with M011 and M012 in parallel, plus Agents 003 WP1–WP4.**
   - M011 delivers the requested awareness mechanism without changing ranking or context
     caps; M012 can proceed independently behind a default-off setting.
   - Agents 003 fixes the root write path without touching retrieval or wake scheduling.
2. **M013 follows M011** (unified index/search uses M011's map and tool contract) and gives
   Agents 004 what it needs to make compacted spans durable and retrievable.
3. **M014 follows M013** (cold tier covers memories, episodes and summary nodes; health and
   restore need the unified objects).
4. **M015 last** runs the new matrix and writes the evidence dossier. Until then:
   - `MEMORY_RETRIEVAL_VERSION` stays **4**; the v5 candidate is off by default.
   - Memory M004 (semantic/hybrid retrieval) remains **unauthorised**. No embeddings,
     vector store, provider call or gate-threshold change is in this set.
   - Auto-application of autonomous memory writes requires a new ADR; tool/assistant prose
     never auto-promotes to active memory.
5. **ADR needs are explicit:** (a) a new ADR before flipping the v5 lexical candidate default
   or bumping the retrieval version, (b) a new ADR before any autonomous proposal auto-apply
   (Agents 003 WP5). Neither is assumed accepted by these plans.

## 7. Limits and unverified items

- No live database was queried in this pass; historical live figures (for example the 11
  expired proposals) are quoted from ADR-0027 and earlier closures, not re-measured here.
- The external papers are cited at abstract/overview level; benchmark numbers were not
  independently reproduced. LongMemEval/LoCoMo datasets remain opt-in and are not vendored.
- No tests or builds were executed for this note; it is documentation-only. The verification
  commands in each plan are prospective until implementation runs them.
- Line numbers may drift after implementation; each plan requires re-inspection at the
  baseline it starts from.

## 8. Sources

- OpenAI Agents SDK, sandbox memory: <https://openai.github.io/openai-agents-python/sandbox/memory/> (fetched 2026-12-17).
- Letta, sleep-time compute: <https://www.letta.com/blog/sleep-time-compute/> (fetched 2026-12-17).
- MemGPT: <https://arxiv.org/abs/2310.08560>; Zep: <https://arxiv.org/abs/2501.13956>; MemoryOS: <https://arxiv.org/abs/2506.06326>; A-Mem: <https://arxiv.org/abs/2502.12110>; MIRIX: <https://arxiv.org/abs/2507.07957>; CoALA: <https://arxiv.org/abs/2309.02427>; Generative Agents: <https://arxiv.org/abs/2304.03442>; LongMemEval: <https://arxiv.org/abs/2410.10813>; AgentIR: <https://arxiv.org/abs/2605.25092>; Memory Poisoning Attack and Defense: <https://arxiv.org/abs/2601.05504>; HippoRAG: <https://arxiv.org/abs/2405.14831> (all resolved 2026-12-17).
- Internal records: [memory architecture](../../architecture/memory.md), [agents architecture](../../architecture/agents.md), [memory roadmap](../subsystems/memory-roadmap.md), [autonomy roadmap](../subsystems/autonomy-roadmap.md), [ADR-0008](../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md), [ADR-0011](../adrs/ADR-0011-incognito-means-memory-off.md), [ADR-0027](../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md), [Bots M013 closure](../closure/bots/013-status.md), [A005 closure](../closure/autonomy/005-status.md), [Agents 002 closure](../closure/agents/002-status.md).
