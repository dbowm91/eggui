# EggUI Terminology and Domain Model

Status: normative terms for planning and implementation.

## Primary entities

- **Instance**: one EggUI process + local data store with one human owner; no tenant service.
- **Provider connection**: saved endpoint, auth reference, transport limits and capability hints. It may point to Eggpool, Ollama/LM Studio via compatible surface, or another direct API.
- **Model reference**: stable connection-scoped model identifier; upstream model names may be duplicated between connections. Display name and feature support are advisory/capability-qualified.
- **Project**: a self-contained workspace that groups conversations and owns project-specific instructions and memory. It is stored as a `folder` in the current schema; “project” is the user-facing term.
- **Conversation**: durable identity, title, timestamps, organization metadata and currently selected branch tip. It is not an upstream Responses conversation ID.
- **Message**: immutable authored content/version with role, parts (text/image/file references), parent/branch relationship and source metadata. Edits make replacement versions.
- **Bot**: a first-class owner assistant object, not a conversation flag. It owns exactly one conversation, one hidden project folder used as its memory scope, and lazily one coding workspace; it has a lifecycle (`active`, `paused`, `retired`), a per-bot daily token budget and its own sidebar row. A fresh install seeds one unconfigured bot named `Eggbot`; otherwise it exists only after an explicit owner action.
- **Bot wake**: one autonomous bot run started by the scheduler from the wake queue, with a trigger (`timer`, `standing`, `task`, `notification`, `owner`, `manual`, `dream`), a bounded brief as its user content, and exactly one terminal outcome. One wake is in flight per bot.
- **Bot check**: a deterministic script a bot owns and schedules. EggUI runs it in an offline check VM with no provider descriptor on an interval, and enqueues a wake only when the script's exit or output matches the check's condition (`nonzero`, `changed`, `always`). A check is not a wake and makes no model call.
- **Bot chat**: the bot's one continuous conversation from the owner's perspective. It is never reset, never duplicated and never presented as a new chat; the model sees a composed working set (summary, recent tail, continuity note, memory) rather than the whole transcript, and the owner can inspect that working set without it appearing as messages.
- **Bot budget**: the per-bot daily token allowance (the daily budget plus a temporary extra until the next local midnight) charged from input plus output tokens once per provider call. Cached tokens are recorded but not charged.
- **Continuity note**: a bounded, versioned self-model a bot's dream writes for its next wake. It is internal context, never a message in the conversation.
- **Branch**: one visible path through the message-version graph. Alternative assistant generations and edits remain navigable.
- **Generation run**: one application-owned attempt to generate an assistant result; persists model, effective settings, lifecycle, event sequence and terminal status.
- **Stream event**: versioned, ordered, idempotently replayable typed change in a run, e.g. text delta, reasoning delta, tool summary, usage update, terminal.
- **Draft**: client-side or explicitly persisted unsent composer contents, tied to conversation context; never a sent message.
- **Attachment**: locally confined stored object with content hash, MIME verified by sniffing, byte length and owner; referenced from immutable message parts.
- **Attachment kind**: the sniffed storage classification of an attachment (`image_png`, `image_jpeg`, `image_gif`, `image_webp`, `pdf`, `text`, `docx`, `xlsx`, `pptx`, `opaque`). It is authoritative over the browser-declared media type and drives display safety and extraction routing.
- **Attachment extraction state**: the derived-text status of an attachment — `ready`, `text_unavailable`, `failed` or `unsupported`. It describes whether readable text exists, not whether the object is stored; a `text_unavailable` PDF remains downloadable.
- **Attachment chunk**: a bounded, page-anchored, heading-labelled slice of extracted attachment text. It is the unit of lexical retrieval and citation, is derived rather than canonical, and is never exported in portable bundles.
- **Attachment grounding**: the bounded manifest plus selected chunks injected into a run as untrusted data. It is independent of whether the model chooses to call a file tool and is never placed in a system instruction.
- **Image capability override**: an owner setting for one `connection_id:model_id` that resolves image input as allowed or blocked. It takes precedence over provider metadata and the existing environment qualification; there is no built-in model list or family heuristic.
- **File tool**: a read-only provider-facing function that lists, searches or reads attachments referenced by the selected branch. Results are JSON-encoded `tool` data, never system instructions, and cannot write, fetch, execute or escape the branch.
- **Search citation**: link between retrieved evidence and the assistant content/run that used it; provenance is kept separate from model-authored text.
- **Deep research clock**: the wall-clock budget of an explicit deep-research run, measured from the start of the server-owned pipeline. It has a default of 20 minutes, an owner-configurable 10–60 minute range, and stage reserves for discovery, writing, verification, and report delivery; no stage starts after its reserve.
- **Evidence rubric**: the bounded list of decision-relevant questions a deep-research planner must answer, with an importance label and at least one query covering each medium/high question. It is a planning and evaluation aid, not a claim that every question was answered.
- **Evidence card (deep research)**: a bounded, untrusted excerpt selected from fetched source text for the writer, carrying a source ID, URL, domain, role, group, freshness/authority metadata, and a fetched date. Cards are passage-selected rather than fixed byte windows.
- **Syndicated source**: a source whose normalized five-gram content is near-identical to another fetched source (64-bit SimHash Hamming distance at most 3). It is collapsed before cards and corroboration and never counts as independent domain support.
- **Claim audit**: the deterministic post-verification check of citation IDs, uncited factual paragraphs, and numeric/date support against the cited evidence (card excerpts or fetched snapshots). A report is `verified` only when the verifier and the claim audit pass; otherwise it is `draft` with visible issue counts.
- **Report export**: one downloadable representation of the verified research report, beginning with PDF and citation-numbered Markdown. Exports share the same first-use citation numbering and reference order and are stored as local attachments; generated bytes are not included in portable export bundles.
- **Context window policy**: app-level rules for selecting historical messages/summaries; not equivalent to Eggpool router context accounting.
- **Project**: a self-contained workspace that groups conversations and owns project-specific instructions and memory. It is stored as a `folder` in the current schema; "project" is the user-facing term.
- **Memory item**: a durable, owner-controlled reference note about a person, preference, decision, relationship, goal, constraint or project fact. It has one scope, provenance, confidence/importance, validity and an editable/deleteable lifecycle. It is reference data, not an instruction.
- **Memory scope**: the isolation boundary for memory items. `global` applies to global chats; `project` applies only to one project. Project memory never becomes global memory.
- **Profile memory**: small, pinned/high-importance memory normally injected first, typically stable identity or communication preferences.
- **Topic memory**: an individual semantic memory item suitable for retrieval and item-by-item editing.
- **Episodic summary**: a bounded derived summary of a conversation branch or project used for continuity; it is not the canonical memory record.
- **Memory source**: provenance linking a memory item or response to a source conversation/message/run, manual action or import. Sources may become unavailable but must not be fabricated.
- **Memory extraction job**: bounded background work that proposes memory items and summaries after a completed run. It never runs on the response hot path and must be idempotent.
- **Retrieval score**: the total weighted value that orders memory candidates within one retrieval call. It combines normalized relevance, importance, recency, confidence, use, pin and profile signals; because relevance is normalized against the current candidate set, scores are comparable only within a run.
- **Relevance (memory retrieval)**: the set-relative BM25 component of the retrieval score, normalized as `clamp(-bm25 / max(-bm25), 0, 1)` over the candidates in one call. A single-candidate set normalizes to 1.0.
- **Evidence quote**: the exact substring of the eligible transcript that an automatically extracted memory must cite. It is whitespace-normalized for comparison, must be at least 12 bytes and four tokens, and is stored as the memory's source excerpt; a candidate without one is rejected rather than defaulted.
- **Evidence role**: the attribution of a memory item to its source turns — `owner`, `assistant`, `mixed` or `unknown`. Owner-stated items gain a retrieval bonus; assistant-only items are capped in confidence and can never supersede owner memory. Historical inferred items are `unknown` because they cannot be re-verified.
- **Tainted assistant turn**: an assistant message produced by a run that has web evidence or a persisted tool-activity event. Assistant-only memory from a tainted turn is rejected, so untrusted web or tool content cannot become owner memory.
- **Near-duplicate supersession**: retiring an active memory item because a new item's token-set Jaccard is between 0.70 and 0.95 and the two share a kind and an entity. At or above 0.95 the new candidate is a NOOP; below the band it is added. The prior row is preserved with a validity end, never deleted or rewritten in place.
- **Memory consolidation**: bounded retrospective background work that groups active items by token-set similarity (Jaccard at least 0.85) with the same kind and a shared entity, keeps one canonical item and archives the rest by supersession. It never deletes rows and never touches pinned, profile, sensitive or owner-edited items.
- **Archived duplicate**: a memory item retired by consolidation or near-duplicate supersession, visible under the Superseded filter and labelled `Archived as duplicate`. It is excluded from ordinary retrieval and remains exportable.
- **Summary drift**: the loss of a known name, number or identifier when a conversation or project summary is rewritten. A replacement that drops two or more distinctive tokens which appear in the previous summary and in an active memory is rejected, counted, and leaves both texts intact.
- **Incognito (memory-off) chat**: a durable saved conversation whose per-conversation incognito switch is on. It neither reads nor creates memory, memory sources, summaries or extraction jobs; every other capability keeps its normal policy. The former ephemeral incognito session, its `#/incognito` route and its API were removed on 2026-11-08 under [ADR-0011](adrs/ADR-0011-incognito-means-memory-off.md); no zero-trace chat mode exists.
- **Scheduled task**: a durable, owner-editable instruction set with a recurrence, IANA timezone, model reference, web-search flag and notification policy that the local server runs without an open browser. It is not a message, a run or a background job queue entry.
- **Task schedule**: the bounded recurrence of a scheduled task — `once`, `hourly`, `daily`, `weekdays`, `weekly` or `monthly` — stored with a local time, weekday/day-of-month fields, an optional end date and a precomputed UTC next-run instant. It is not a cron expression or a general RRULE.
- **Task run**: one durable execution of a scheduled task, linked to exactly one ordinary generation run and one task conversation. Its states are `running`, `completed`, `failed`, `cancelled`, `interrupted` and `skipped`; it records the instruction snapshot, findings, error and notification link.
- **Task state**: the lifecycle of a scheduled task — `active`, `paused`, `needs_attention` or `completed`. Pausing does not cancel an active run; deleting does.
- **Task conversation**: the durable conversation a scheduled task appends its runs to. It is a run log, not the model's full context; deleting or archiving it pauses the task.
- **Task baseline**: the bounded final findings of the most recent successful task run, injected into the next run as untrusted prior model output. A failed or interrupted run never replaces it.
- **Scheduled run context**: the bounded provider context of a task run — task instructions, current local time and timezone, the task baseline, memory and selected web evidence. It does not replay the full task thread and never grants attachments, file tools, plugins or deep research.
- **Notification**: a durable local record created by a task run or the scheduler, with a kind, plain-text title/body, optional HTTP(S) source, optional task/run/conversation link and a read timestamp. It is shown in the in-app bell and, when permitted and the page is open, as a browser notification.
- **Notification dedupe key**: a stable model-supplied identifier for one specific event. A second notification with the same task and key is suppressed; the key is not a schedule identifier.
- **Library asset**: a durable reference from the Library to exactly one attachment, with an origin, display kind, title, optional source conversation/message/run, favorite flag, saved timestamp and soft-delete timestamp. Bytes remain in the attachment store.
- **Asset origin**: the provenance of a Library asset — `uploaded` for a file committed to a message or uploaded directly in Library, `generated` for a server-produced artifact such as an academic research PDF.
- **Library trash**: the soft-deleted state of a Library asset. A trashed asset is hidden from the main Library, remains restorable for 30 days, still counts toward storage, and still counts as an attachment reference until purged.
- **Coding workspace**: an opaque, server-provisioned local Linux VM plus its private root and CodeGG home, owned by EggUI and used by a delegated coding agent. It is not a project, folder or conversation; it is an execution environment that persists until deleted.
- **Coding runtime backend**: the local mechanism that hosts a coding workspace. It is EggUI's `eggui-vm` helper, a signed Swift process built on Apple's `Containerization` framework; it is not Apple's `container` daemon. The backend and the underlying filesystem paths are implementation details, never part of the workspace's user-facing identity.
- **Runtime helper (`eggui-vm`)**: the per-workspace process that boots one Linux VM, mounts the workspace over virtiofs, provides outbound VZ NAT, and starts a command with piped stdio. One helper owns one VM; it exits when its stdin closes or the server stops.
- **Coding run**: one delegated CodeGG prompt turn inside a coding workspace, observed over ACP. It is not an EggUI generation run; it is a nested agent turn initiated by the `build_software` tool inside an ordinary or scheduled run.
- **Coding artifact**: a single-file deliverable declared by a coding run, captured as a generated Library asset and rendered as a chat part. It is metadata over attachment bytes, not a second blob store.
- **Workspace activity**: the `active`/idle state of a coding workspace while an exec or coding turn holds its mutex. An active workspace cannot be deleted or pruned.
- **Delegated coding tool**: `build_software`, the only coding-facing function advertised to the general harness. It returns a bounded summary, changed-file list and artifact metadata; it does not expose CodeGG's internal tools.

## Run states

`queued` -> `streaming` -> one of `completed`, `cancelled`, `failed`, `interrupted`. `queued` may fail/cancel before first event. No state transition from terminal back to streaming. A new retry creates a new run/branch; a transport EOF without final protocol evidence is `interrupted`, not `completed`.

The browser disconnect is not by definition a user cancellation. Server-side work has an explicit ownership/lifetime policy, persisted before dispatch. A user stop action is idempotent and should interrupt upstream work and settle the run as cancelled. Server process crash leaves a run recoverable as interrupted on next startup.

## Dependency statuses

`proposed`, `ready`, `active`, `blocked`, `closing`, `closed`, `conditionally closed`, `superseded`. `ready` means all hard dependencies closed and interface dependencies stable; `closed` requires a closure record and verified evidence. No task in this fresh repository is closed.

Dependencies are **hard** (must close first), **interface** (may build against an agreed contract), **soft** (parallel work possible), or **operational** (landable but needs final device/browser evidence).

Work classes: **invariant**, **capability**, **infrastructure**, **polish**. Infrastructure is never announced as a user capability without its consumer path.
