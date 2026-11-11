# Memory M003 — Memory-off chats and true incognito

> **Superseded in part (2026-11-08).** [ADR-0011](../../adrs/ADR-0011-incognito-means-memory-off.md)
> removed the ephemeral-incognito half of this plan: the in-memory workspace, its
> five API routes and the `#/incognito` web route are gone, and Incognito now names
> the per-conversation memory-off state on a saved chat. The saved-chat memory-off
> work described here shipped and remains. The body below is the historical plan
> and is not rewritten; see `plans/closure/memory/003-status.md` for what closed.

Status: **closed** — see [the closure record](../../closure/memory/003-status.md); the ephemeral-incognito half was superseded by ADR-0011.
Primary class: capability with privacy invariants.
Refs: ADR-0008, `plans/subsystems/memory-roadmap.md`, `plans/implementation/memory/001-scoped-memory-foundation.md`, `plans/implementation/memory/002-automatic-memory-and-project-policy.md`.

## 1. Repository baseline

This plan starts from the closed M001 result and may run in parallel with M002 after M001 freezes the policy/extraction interface. At plan time the expected baseline is schema version 9 or 10 with:

- `conversations.memory_enabled` present and default 1;
- global/project memory and bounded prompt retrieval;
- run memory snapshots and memory-source parts;
- optionally, M002's background extraction/summary jobs and project modes.

Record the exact commit and schema version at start. If M002 is not complete, this plan still implements policy short-circuits that M002's worker must honor when it lands.

## 2. Objective

Provide two explicit privacy modes without weakening ordinary chat:

1. **Memory-off saved chat** — a normal durable conversation that reads no memory, writes no memory, creates no summaries/extraction jobs and can be searched/exported like any other chat.
2. **Incognito chat** — an ephemeral text chat that reads/writes no memory and leaves no local conversation, message, run, event, draft, attachment, FTS, summary, export or backup trace. Closing/refreshing the chat or crashing the server discards it.

The owner must clearly understand the difference: memory-off keeps a local transcript; incognito does not. Both still send content to the configured model provider.

## 3. Readiness and typed dependencies

- **Hard:** Memory M001 closed.
- **Interface:** M002 extraction/summary policy must expose a pre-provider “memory disabled” check that prevents job creation and discards job results if policy changes.
- **Operational:** no uncommitted migration from another milestone.
- **Soft:** M003 may proceed in parallel with M002 once the interface contract is frozen; the saved-chat memory-off portion can ship independently of true incognito.

## 4. Inspected current-state evidence

- The current chat pipeline is durable by design: `Store::begin_run` inserts the user message, run and evidence before provider dispatch (`crates/eggui-store/src/lib.rs:1047-1112`), and `dispatch_run` owns the provider/tool loop (`crates/eggui-server/src/main.rs:2852-3144`).
- Durable runs journal every provider event and support reconnection by sequence (`main.rs:3238-3305`).
- `branch_messages_for_provider` reads the selected branch from SQLite (`main.rs:1868-1955`). A genuinely ephemeral path cannot call it unchanged.
- Drafts persist in both SQLite and localStorage; pending attachments are uploaded before send (`web/src/lib/app-state.svelte.ts:412-418`, `835-876`, `1245-1255`). All are local persistence surfaces.
- Conversation deletion leaves registered-but-unreferenced attachments and localStorage draft keys in known cases; incognito must not rely on cleanup-after-write.
- FTS triggers index every inserted message (`0003_search_organization_drafts.sql:30-41`), and backups include the whole SQLite database (`crates/eggui-server/src/local_ops.rs`).
- There is no incognito, temporary-chat, hidden-conversation or no-memory concept today.

## 5. Invariants

### Memory-off saved chat

- The conversation remains in the sidebar, FTS, exports and backups.
- No memory block is injected, no memory source part appears for new responses and no extraction/summary job is created.
- Existing historical memory-source metadata remains readable but is not reused.
- Changing the toggle affects future runs only. Re-enabling does not retroactively learn from the chat.
- Tools, attachments and deep research remain available under their normal policies.
- Deep research may still persist evidence and PDF artifacts because the chat is durable; the memory-off label must not claim otherwise.

### Incognito

- No local persistence of conversation content, prompts, responses, run state, events, drafts, pending attachments, memory, summaries, evidence or extraction jobs.
- No memory read, write, summary or memory-search tool.
- No web search, deep research, attachments or generated artifacts in the first release.
- No sidebar/history/search entry, no export/backup entry and no restore path.
- Browser refresh, navigation away, session expiry or server crash discards the chat. There is no recovery record.
- Provider egress remains explicit and visible; incognito is a local-retention boundary, not anonymity.
- The server must not log content. Error reporting must redact prompt/output text.
- A hidden SQLite conversation deleted later is not acceptable. No rows may be written in the first place.

## 6. Non-goals

- Saving an incognito chat to history.
- Personalized incognito that reads existing memory. ADR-0008 requires no memory reads.
- Incognito web search, deep research, file attachments, images, PDFs, model tools or MCP.
- Incognito in a project or with project instructions/summaries.
- Local encryption, OS-level secure memory, provider-side retention controls or anonymous networking.
- Deleting ordinary chats or memory as part of entering incognito.
- Automatic transcript import into memory after leaving incognito.
- A new migration unless a missing policy column is discovered during implementation; M001 is expected to provide `conversations.memory_enabled`.

## 7. Protocol and UI changes

### Memory-off saved chat

- Extend conversation PATCH with `memory_enabled` boolean.
- Expose the flag in conversation detail/list types and Settings? The primary control belongs in the chat context panel/header, not global Settings.
- Retrieval, memory-search tool availability and extraction/summary scheduling consult the flag.
- Add a visible “Memory off” indicator on the conversation and in the context panel.
- Export format 3 already carries the flag from M001; verify round-trip.
- No schema change if M001 shipped the column.

### Incognito session API

Use an explicit ephemeral namespace rather than overloading durable run endpoints:

- `POST /api/v1/incognito/sessions` creates an in-memory session and returns an unguessable session ID plus limits/TTL.
- `POST /api/v1/incognito/sessions/{id}/runs` accepts a bounded text prompt and starts one provider run.
- `GET /api/v1/incognito/sessions/{id}/events?after=N` streams in-memory event frames for that run.
- `POST /api/v1/incognito/sessions/{id}/cancel` cancels the active run idempotently.
- `DELETE /api/v1/incognito/sessions/{id}` discards the session immediately.
- Session IDs are bearer-like secrets held only in client memory; they are not written to URL history, localStorage, IndexedDB or logs.
- All routes remain behind loopback Host/Origin admission. No cross-session access is allowed.

### Ephemeral server state and limits

- Add an `EphemeralChatRegistry` to `AppState` (`crates/eggui-server/src/main.rs:108-126`) or an adjacent server module owned by that state.
- Per session: ordered in-memory messages, one active run, bounded event buffer, cancellation watch and timestamps.
- Global limits: at most 8 sessions and 4 active incognito runs per process; at most one active run per session.
- Per input: 1 MiB; per assistant output: 2 MiB; per event: 128 KiB; at most 2,000 events per run; at most 64 KiB of rendered context metadata.
- Idle expiry: 30 minutes without activity. Absolute expiry: 4 hours. Cleanup runs on a bounded timer and at session access.
- The event buffer is replayable only while the process and session live; after a crash, there is nothing to recover.
- The session is not assigned a durable conversation, message, branch or run ID. Event IDs are ephemeral sequence numbers only.

### Ephemeral provider path

- Extract a pure prompt-construction helper from the normal branch path so an in-memory message list can be converted to provider messages without reading SQLite.
- The ephemeral path uses the selected connection/model settings but not conversation, project or memory instructions.
- It uses a plain streaming provider request with no tools, no evidence, no attachments and no deep-research planner.
- It handles provider errors, terminal completion, cancellation and client disconnect with the same user-visible states as normal chat, but without durable replay.
- It must not duplicate or bypass provider request validation, output caps, abort propagation or secret handling.
- Shared provider-event translation may be reused; persistence and SQLite-backed tool loops may not.
- No auto-title, draft, attachment or search write occurs.

## 8. Ordered work packages

### WP1 — Saved-chat memory-off

- Add/verify `memory_enabled` in the conversation contract and PATCH validation.
- Short-circuit retrieval, memory source use, memory-search tool and extraction/summary scheduling.
- Add chat header/context-panel control and indicator.
- Add tests proving saved history/search/export remain intact and no memory job is created.
- Document that tools and deep-research artifacts still persist in this mode.

### WP2 — Ephemeral registry and policy

- Add the in-memory session registry with IDs, limits, TTL, cleanup and cancellation.
- Add memory-policy assertions: incognito sessions never call memory retrieval, memory search, extraction or summary code.
- Add quota/backpressure and clear error responses for too many sessions/runs or oversized input.
- Add unit tests for expiry, deletion, concurrent cancel and session isolation.

### WP3 — Pure prompt path and ephemeral streaming

- Factor prompt construction for an arbitrary message list without SQLite access; preserve normal path behavior.
- Add plain text streaming, event relay, error handling, output caps and cancellation.
- Reuse provider validation and redact logs.
- Add server tests with loopback streaming fixtures for completion, failure, abort and client disconnect.
- Ensure no store method is called on the incognito path; assert with test instrumentation or store access audit.

### WP4 — Incognito browser experience

- Add an “Incognito chat” entry point from new chat.
- Render a persistent banner: not saved locally, not searchable/exportable, provider still receives content, no memory/tools/attachments.
- Keep all state in memory; do not read/write drafts, pending attachments or sidebar keys.
- Disable attachment, web/deep-research and tool controls with an accessible explanation.
- Add leave/refresh warning when a conversation exists.
- Handle TTL/expiry/server restart by returning to a clean incognito state without a recovery prompt.
- Add keyboard/mobile and accessibility coverage.

### WP5 — Zero-trace verification and documentation

- Snapshot every local persistence surface before and after an incognito session: conversations, branches, messages, runs, events, drafts, folders, memory items, summaries, jobs, FTS tables and attachment objects.
- Assert no SQLite rows, attachment files, localStorage keys or index entries changed.
- Assert export/backup output taken after the session contains no incognito content.
- Assert provider request contains no memory block and no project context.
- Update architecture docs with the ephemeral lifecycle and explicit limits.
- Capture browser screenshots and closure evidence.

## 9. Crash, cancel, concurrency and failure semantics

### Memory-off saved chat

- A toggle change during an active run affects the current run only if policy is re-checked before provider dispatch; otherwise it affects the next run. The chosen behavior must be documented and tested.
- A run that started with memory on keeps its snapshot; a later toggle does not mutate the prompt mid-stream.
- Extraction jobs queued before the toggle are skipped/discarded if the conversation is memory-off at apply time.

### Incognito

- One active run per session; a second start returns a conflict.
- Cancellation is idempotent and aborts upstream provider work through the existing watch/abort pattern.
- Client disconnect does not create durable work; the session may finish or be cancelled by policy, but no recovery record exists.
- Server shutdown, TTL expiry or `DELETE` aborts active provider work where possible and clears all in-memory state.
- Provider failure yields an ephemeral error event; the session remains usable unless the owner deletes it.
- Process crash loses the entire session; no startup recovery task may recreate it.
- Concurrent access to the same session is serialized; session IDs cannot enumerate or access other sessions.
- Quota exhaustion returns a bounded 429/409-class error without creating partial state.

## 10. Migration and compatibility

- Expected: no new migration. M001 provides `conversations.memory_enabled`; M003 uses it.
- If the column is missing, stop and add a corrective M001/M003 migration rather than storing the flag in ad hoc settings.
- Export format 3 already includes the flag; incognito is never exported.
- Existing conversations default to memory on and remain compatible.
- No provider event envelope change for durable runs.
- The ephemeral event shape may reuse frontend event types but must not create `run_events` rows.
- Deep research, attachments and ordinary search remain unchanged.

## 11. Focused tests

- Memory-off saved chat sends no memory block and creates no extraction/summary job.
- Memory-off saved chat remains in the sidebar, FTS and export and can be re-enabled for future runs.
- Incognito start creates no conversation/message/run/event/draft/memory/summary/job/attachment/FTS rows.
- Incognito provider request contains no memory or project context.
- Incognito has no memory-search tool, web/deep-research tool, attachment path or PDF generation.
- Incognito completion, provider error, cancellation, client disconnect, TTL expiry, delete and server restart leave no recoverable content.
- Session limit, run limit, input/output/event caps and oversized-prompt rejection are enforced.
- Session IDs cannot access another session.
- No localStorage/IndexedDB keys are created for incognito drafts or attachments.
- Export/backup taken after incognito contains no incognito content.
- Browser warning/indicator states are accessible and truthful.
- Existing durable chat, memory, project modes, search, exports and deep research remain green.

## 12. Verification commands

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
EGGUI_E2E_PORT=4183 npm --prefix web run test:e2e
```

Add a database-surface audit that records row counts and FTS contents for all tables before/after an incognito run, plus a filesystem check for attachments and a browser-storage check. Run a live smoke that starts incognito, streams a response, cancels one run, lets another complete, deletes the session, restarts the server and verifies no trace.

## 13. Documentation

- Update `architecture/memory.md` with both privacy modes and their exact boundaries.
- Update `architecture/chat-flow.md` with the ephemeral run path and shared prompt helper.
- Update `architecture/conversation-storage.md` with no-write guarantees and backup/export exclusions.
- Update README and `architecture/supported-features.md` with the incognito limitations: text only, provider egress, no save/restore.
- Document that memory-off saved chats still persist transcripts, tools and attachments.

## 14. Acceptance

- The owner can start an incognito chat from the normal new-chat surface and sees a clear provider/local-retention explanation.
- Incognito streams, stops and errors without writing any local conversation, run, event, draft, attachment, FTS, memory, summary or job row.
- No memory or project context reaches an incognito provider request.
- Refreshing, navigating away, TTL expiry, delete and server restart discard the incognito session with no recovery record.
- Export/backup/search/sidebar never expose incognito content.
- Memory-off saved chats remain durable/searchable/exportable but do not use or create memory.
- Browser, storage, filesystem, provider-request and concurrency tests pass.
- The UI copy never implies incognito hides content from the provider.

## 15. Stop conditions

Stop and re-plan if:

- the ephemeral path requires writing prompts, messages, events or drafts to SQLite or browser storage;
- incognito could inherit project/global memory or project instructions;
- the durable run path cannot be bypassed without duplicating unsafe provider/abort logic;
- the implementation relies on deleting rows or files after the fact;
- attachments/tools/deep research are enabled without a complete ephemeral evidence/artifact design;
- a refresh/server restart can recover incognito content;
- memory-off and incognito copy become ambiguous;
- session isolation or quota behavior cannot be verified.

## 16. Closure evidence and handoff

Closure record at `plans/closure/memory/003-status.md` must include implementation commits, memory-off saved-chat evidence, incognito session lifecycle, pre/post database and filesystem snapshots, browser storage inspection, provider-request fixtures, restart/crash behavior, browser screenshots, known limitations and a recommendation.

On closure, update the memory roadmap and registry. Any later request for incognito web search, attachments, deep research, save-to-history or personalized incognito needs a new plan and privacy review; it must not be added opportunistically to this path.
