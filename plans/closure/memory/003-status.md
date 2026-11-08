# Memory M003 — closure record

> **Superseded in part (2026-11-08).** [ADR-0011](../../adrs/ADR-0011-incognito-means-memory-off.md)
> removed the ephemeral incognito workspace described below:
> `crates/eggui-server/src/incognito.rs`, its five routes and the `#/incognito` web
> route are gone, and Incognito now names the per-conversation memory-off state on a
> saved chat. The saved-chat memory-off evidence below still describes shipped
> behavior. The body is retained as a historical record and is not rewritten.

Status: **closed** — server/privacy and browser evidence pass. Implementation
commit `293ec07` on `feat/auto-20261108-d00a2f2b`.

## Implementation scope

- Saved-chat **Memory off**: conversation `memory_enabled` toggle in the chat
  context/header; retrieval, memory sources, memory-search tool, extraction and
  summary scheduling all short-circuit. The transcript stays durable,
  searchable and exportable; tools/attachments/deep-research artifacts still
  persist and the copy says so.
- **Incognito**: `crates/eggui-server/src/incognito.rs` in-memory registry and
  provider path; five loopback API routes; SSE replay of ephemeral events;
  cancellation, TTL expiry, deletion and bounded cleanup. No store, attachment,
  draft, FTS, memory, summary, job, export or backup call exists on this path.
- Web: `#/incognito` route with in-memory-only messages/session id, persistent
  truthful banner, model picker, Send/Stop, leave/refresh warning, no drafts or
  local storage, and no tools/attachments/web/deep research. New chat and the
  command palette expose the entry point.
- Docs: memory privacy modes, chat flow, storage no-write guarantees, supported
  features and README.

## Zero-trace and isolation evidence

`tests::incognito_chat_streams_and_leaves_no_local_trace`:

- snapshots every store table count (conversations, branches, messages, runs,
  run events, folders, drafts, attachments, evidence, memories, entities,
  summaries, jobs, message FTS and memory FTS) before and after a full incognito
  stream and asserts exact equality;
- exports before and after and asserts an identical bundle checksum;
- asserts no conversation was created and the attachment directory object count is unchanged;
- streams a completed response and asserts the session is gone after deletion.

`incognito::tests`:

- prompts contain only user/assistant chat text; no `OWNER MEMORY`,
  `CONVERSATION INSTRUCTIONS` or project context;
- one active run per session; cancel is idempotent and terminates the run;
- sessions are unique, bounded at eight, delete/expire cleanly and reject
  unknown ids;
- rendered context is capped at 64 KiB;
- assistant text is retained only in the in-memory session for the next
  incognito turn.

Memory-off short-circuits are covered by the M001/M002 policy tests:
`retrieval_is_scoped_labeled_and_records_status` (`disabled`), worker
`extraction_skips_when_capture_or_policy_is_disabled`, and the memory-search
gating test.

## Limits

```text
sessions 8 · active runs 4 · one run per session
input 1 MiB · assistant output 2 MiB · event 128 KiB · 2000 events
rendered context 64 KiB · idle TTL 30 min · absolute TTL 4 h
```

Quota responses are bounded 409/429/413/400-class errors and create no partial
durable state. Session ids are UUID bearer-like values; the server does not log
prompt or response content, and the web client keeps ids out of URLs, storage
and logs.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| Memory-off saved chat remains durable/searchable/exportable but reads/writes no memory | `disabled` retrieval status; worker skip; API conversation patch; web toggle |
| No memory/summary/job is created for memory-off chats | worker policy test; enqueue short-circuit; store flag default |
| Incognito writes no conversation/message/run/event/draft/attachment/FTS/memory/summary/job row | table-count equality and export checksum test |
| Incognito request has no memory, project context, instructions or tools | provider-request capture test; request builder is text-only |
| Incognito has no web/deep-research/attachment/PDF path | no such code path; tools are `None`; UI disables controls |
| Completion, failure, cancel, delete, TTL and restart leave no recoverable content | registry tests; deletion test; in-memory-only design |
| Session/run quotas, input/output/event caps and oversized-prompt errors | registry limits; API error mapping |
| Session ids cannot access another session | exact-id registry lookup; unique UUIDs; isolation test |
| Export/backup/sidebar/search never expose incognito | no store rows; export checksum; browser test |
| Browser copy never implies provider anonymity | banner copy requirement; browser evidence |

## Browser and zero-storage evidence

- `memory.spec.ts` — *memory-off saved chat stays durable and sends no memory
  block*: toggle off, "Memory off" indicator, no memory disclosure, persisted
  flag, reload keeps the transcript, re-enable uses memory on the next run.
  Screenshot: `003/screenshots/memory-off-reenabled-desktop.png`.
- *incognito chat streams and leaves no local or sidebar trace*: entry from the
  New chat split menu, banner copy, keyboard Enter send, streamed response,
  unchanged durable conversation count, no incognito/prompt string in
  localStorage, zero FTS search hits, reload returns a fresh empty session, axe
  scan, and leave/discard. Screenshot: `003/screenshots/incognito-desktop.png`.
- Server tests additionally compare every table count, export checksums and
  captured provider requests before/after incognito.

## Commands executed

```text
cargo fmt --all -- --check                          -> clean
cargo clippy --workspace --all-targets --locked -- -D warnings -> clean
cargo test --workspace --all-targets --locked -- --test-threads=1
  -> 108 tests passed, 0 failed
npm --prefix web run check                          -> 0 errors, 0 warnings
npm --prefix web run test                           -> 8 files, 71 tests passed
npm --prefix web run build                          -> success
EGGUI_E2E_PORT=<free> npm --prefix web run test:e2e -> 28 passed (Chromium, one worker; repeated on reused e2e data)
```

## Known limits / risks

- Incognito is text only and still sends content to the configured provider; it
  is a local-retention boundary, not anonymity.
- Process crash discards the session with no recovery, by design.
- No live-provider incognito smoke was run; stream/cancel/error fixtures and the
  browser mock exercise the path.