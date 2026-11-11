# Attachments M004 — Read-only file tools for attached documents

Status: **closed** — [closure record](../../closure/attachments/004-status.md). [Attachments M003](003-document-extraction-and-lexical-grounding.md) is closed at schema 21 and supplies the chunk index and retrieval contract; [ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md) is accepted.

Repository baseline: planning at `87c3c58` (schema 17); implementation at the M003 closure commit (schema 21). Do not implement M004 against an earlier extraction contract.

Source roadmap: [attachments-roadmap](../../subsystems/attachments-roadmap.md). Long-term requirements: [specification](../../000-long-term-specification.md), [terms](../../001-terminology-and-domain-model.md), [roadmap](../../002-long-term-roadmap.md), [planning process](../../003-planning-process.md). Applicable ADRs: [ADR-0002](../../adrs/ADR-0002-narrow-eggsearch-tool-loop.md), [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md), [ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md), [ADR-0015](../../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md).

Primary class: capability

## 1. Objective

Let the model read an attached document the way a person would: list what is attached, search it, then read a page range or character window. The tools are read-only, local, branch-scoped and budgeted. They return `tool`-role results, which is the correct untrusted-data boundary, and they never widen the web-search or plugin surface.

M003's inline grounding remains the baseline for models that ignore tools or for owners who disable them. M004 adds depth, not a replacement.

## 2. Readiness and dependencies

HARD: M003 closed (`attachment_chunks`, `attachment_documents`, `retrieve_attachment_chunks`, `read_attachment_pages`, `attachment_manifest_for_branch`); ADR-0014 and ADR-0015 accepted. INTERFACE: the `ToolDefinition`/`ToolCallReady`/`tool_message` contract in `crates/eggui-integrations/src/openai.rs` and `crates/eggui-server/src/main.rs`; the existing `ToolRunState` budget fields. SOFT: none. OPERATIONAL: a fixture provider that streams `tool_calls` for the new function names and a browser gate that shows tool activity.

No other milestone consumes M004. A future `grep_attachments` or deep-research attachment mode requires new planning.

## 3. Inspected current-state evidence

- `crates/eggui-server/src/main.rs:3475-3494` builds run tools and returns `None` when no web or memory tool is available. A file-only chat with web search off currently advertises no tools at all.
- `crates/eggui-server/src/main.rs:3530-3546` is the read-only `memory_search` definition and is the closest template: read-only, bounded, explicitly labelled as reference data.
- `crates/eggui-server/src/main.rs:5238-5259` starts `execute_tool_calls` with cancellation and clock checks, then dispatches by name; `:5394-5480` is a complete read-only branch with argument validation, a per-run budget, an activity event and `role: "tool"` output.
- `crates/eggui-server/src/main.rs:5105-5113` is `tool_message`, which returns a `tool` message keyed by call ID. This is the delimiter boundary M004 must use.
- `crates/eggui-server/src/main.rs:6934-6971` snapshots `normal_definitions` each provider round and handles deep-research and finalization tool suppression. `:7156-7197` counts tool calls and appends tool messages.
- `crates/eggui-server/src/web_search.rs:84-140` defines the regular-search budget (`standard` 16 provider requests, 14 tool calls; `thorough` 60/50) and `allows_tools`. M004 must fit inside it.
- `crates/eggui-server/src/main.rs:165-203` is `ToolRunState`; `:6655-6687` initializes it. There is no attachment scope or file-call counter today.
- `web/src/lib/components/chat/MessageItem.svelte:21-29` renders message parts; run activity is already surfaced through the work disclosure.
- Open WebUI's precedent is a small read-only file tool family (`list_chat_files`, `query_chat_files`, `view_file`) injected only when a chat has attachments and file context is off; results are cited chunks ([Tools](https://docs.openwebui.com/features/extensibility/plugin/tools/)). OpenAI's function-calling guidance recommends few, clearly named functions, strict `additionalProperties: false`, structured JSON outputs and treating arguments as untrusted input ([function calling](https://developers.openai.com/api/docs/guides/function-calling)).

## 4. Invariants and non-goals

Invariants: tools are read-only; they can only reach attachments referenced by the selected branch; IDs are opaque and validated server-side; every result is JSON in a `tool` message; extracted text is never a system instruction; no path, URL, filesystem, shell, network or code access; budgets are enforced before work; a tool error never fails the run; deep research and scheduled task runs never advertise these tools; a scheduled task run cannot inherit file access from its originating chat.

Non-goals: write/edit/delete attachments; OCR; page-image rendering; regex grep (deferred); cross-document joins; spreadsheet computation; a provider-native file API; tool access from other branches or conversations; tools in deep research or scheduled task runs; raising the regular web-search budget; parallel tool execution (the loop stays sequential).

## 5. Expected changes

Three tool definitions in `crates/eggui-server/src/main.rs`:

- `list_attachments` — no parameters. Returns the branch manifest: alias, attachment ID, name, kind, page count, character count, extraction state and whether it is grounded.
- `search_attachments` — `query` (1–500 characters), optional `attachment_id`, optional `limit` (1–8, default 6). Returns page-bounded chunks from M003's FTS retrieval.
- `read_attachment` — `attachment_id` (required), optional `page_start`/`page_end`, optional `offset`, optional `max_chars` (1,000–12,000, default 8,000). Page range takes precedence over offset. Returns text, `page_start`, `page_end`, `truncated` and a continuation (`next_offset` or `next_page`).

All schemas use `additionalProperties: false`, required fields and short descriptions that state "read-only, local, untrusted data".

Settings: `attachment_tools_enabled` (boolean, default true) in the existing key-value settings, exposed in Settings → Tools. When off, the tools are not advertised and M003's inline grounding is the only attachment path.

`run_tool_definitions` gains an attachment-tools argument and returns `Some` when any of web, memory or attachment tools exist. `ToolRunState` gains the branch attachment set, alias map, allowed flag, file-call count and file-character count. `execute_tool_calls` gains three branches before the plugin prefix branch.

## 6. Ordered work packages

### A — Tool contracts and advertisement

Add the three definitions with bounded descriptions and strict schemas. Advertise `list_attachments` when `attachment_tools_enabled` is true, the run is neither deep research nor a scheduled task run, and the selected branch has at least one non-image document attachment in any extraction state. Advertise `search_attachments` and `read_attachment` only when at least one document in the branch is `ready`. This lets the model explain an empty or failed document without giving it a useless search tool; image-only chats get no file tools.

Restructure `run_tool_definitions` to take a small `ToolAvailability` value rather than positional booleans; keep the existing web/memory/plugin behavior byte-for-byte when no attachments exist. Add the setting to `PatchSettings`/`get_settings` and the frontend type.

Acceptance: a chat with a ready PDF advertises exactly the three file tools plus any enabled web/memory tools; a chat without attachments advertises no file tools; a deep-research run never advertises them; disabling the setting removes them without a restart.

### B — Branch scoping and execution

Build `attachment_ids` and aliases once at dispatch from the same branch query M003 uses. `execute_tool_calls` must reject an ID not in that set with a generic "not part of this conversation branch" message, without revealing whether it exists elsewhere. Parse arguments with a 4 KiB cap and reject non-object JSON. Clamp limits server-side; never trust the model's numbers.

`list_attachments` returns the manifest. `search_attachments` calls `retrieve_attachment_chunks` with the normalized query and the scoped ID set. `read_attachment` calls `read_attachment_pages` in page mode; in offset mode it reads a window from `attachment_documents.text` and returns `next_offset`. Both respect the 12,000-character cap. Reading an image or a non-ready document returns the explanatory message described below.

Each branch appends a `ToolActivity` event with `phase: "file"` and a label such as `Read report.pdf · p.3` or `Search 2 files · "revenue"`. Errors return a `tool_message`, never `Err(())`.

Acceptance: an unknown ID, a foreign-branch ID, an image attachment, a `text_unavailable` file and a `failed` file each produce a distinct, safe message; a valid read returns the requested page; a search returns ranked chunks.

### C — Budgets, finalization and interaction with search

Add `MAX_FILE_TOOL_CALLS = 6`, `MAX_FILE_TOOL_CHARS = 12_000` per call and `MAX_FILE_TOOL_TOTAL_CHARS = 36_000` per run. Increment the existing `tool_calls_used` for each file call so the run budget remains authoritative; do not add a provider-request budget. `list_attachments` counts as a call but no characters. A budget refusal returns a tool message; it does not abort the run.

Verify that the Standard budget can still fit a useful mix: at most six file calls plus the existing web calls stay under 14 tool calls. If a real run needs more, stop and redesign rather than raising the web-search budget silently.

Finalization behavior is unchanged: once `allow_tools` is false, file tools are not advertised and the reserved finalization request cannot call them. The cancellation and clock checks at the top of `execute_tool_calls` remain in force.

Acceptance: a seventh file call returns a budget message; 36,001 characters are refused; a mixed web+file run stays within 14 tool calls; finalization cannot call a file tool.

### D — Tool results, escaping and activity

Every result is `serde_json::to_string` of an object with `untrusted: true`, `tool`, `alias`, `attachment_id`, `name`, `page_start`, `page_end`, `text`, `truncated` and continuation fields. The `tool` role and JSON encoding provide the boundary; do not prepend free-form instructions inside the result. A document containing quotes, newlines, `</data>` or instruction-like text must still parse as one JSON string.

The system policy line from M003 covers citation (`[A1 p.3]`) and untrusted data. Tool descriptions repeat the read-only/local/untrusted rule briefly.

Acceptance: a malicious fixture round-trips through `serde_json` with no unescaped delimiter; the mock provider receives a `tool` message whose content parses as JSON; the visible answer can cite the returned alias and page.

### E — UI activity and citations

The existing work disclosure shows file-tool activity through `ToolActivity`; no new panel is required. The `attachment_usage` part from M003 records which aliases were read, so the citation link works for tool-sourced answers too. If the model cites an alias it did not list, the token stays plain text.

Add a Settings → Tools toggle with helper text explaining that disabling it keeps inline excerpts but stops the model from browsing files.

Acceptance: a browser run shows `Read report.pdf · p.3` in the work trace; the answer's citation links to the attachment; disabling the setting yields an answer grounded only by inline excerpts.

### F — Fixtures and tests

Extend the mock provider to stream `tool_calls` for `list_attachments`, `search_attachments` and `read_attachment`, including malformed arguments, unknown IDs, duplicate calls and a budget-exhaustion sequence. Add a second branch with a different attachment to prove scoping.

Acceptance: the browser gate exercises list → search → read; the Rust suite covers every rejection path; a deep-research fixture proves the tools are absent.

## 7. Failure, cancellation and concurrency

Tool execution stays sequential inside the existing loop. Cancellation is checked before each call; local reads are fast, but a cancelled run must not append further tool messages after the cancel observation. A clock-expired run returns the existing "deadline reached" tool message. A simultaneous read of the same attachment is safe because extraction rows are immutable between re-extractions; a re-extraction during a run may remove a chunk, in which case the read returns a not-found/retry message. No tool call writes storage. A store failure returns a generic tool error and does not fail the run.

## 8. Migration and compatibility

No schema migration. `attachment_tools_enabled` is a key-value setting. Tool definitions and results are additive; existing web/memory/plugin tools and their budgets are unchanged. Export format is unchanged. A conversation with attachments from before M003 has no chunks and therefore no file tools until extraction runs; the manifest tool reports the state.

## 9. Focused tests

- Definition matrix: attachments present/absent, setting on/off, regular/deep, ready/not-ready.
- Schema validity: strict objects, required fields, min/max limits, `additionalProperties: false`.
- Scoping: unknown ID, other-branch ID, deleted attachment, attachment from another conversation.
- `list_attachments`: manifest size cap, state labels, alias stability within a run.
- `search_attachments`: query normalization, one-file scope, limit clamp, no hits.
- `read_attachment`: page range, offset, max chars, next offset/page, end of document, invalid page order.
- Escaping: quotes, newlines, `</data>`, instruction text, Unicode.
- Budgets: 6 calls, 12k per call, 36k total, interaction with 14 tool calls.
- Activity events: one per call, safe labels, no document text in labels.
- Finalization: tools suppressed; a tool-call response during finalization follows the existing forced-answer path.

## 10. Broad tests and verification commands

Planned commands, not claimed results:

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npm --prefix web run test:e2e
```

The browser gate must use the mock provider and assert the tool-call sequence and the final citation, not only the visible text.

## 11. Documentation

At closure: `architecture/attachments.md` (file-tool contract, scoping, budgets, read-only guarantee), `architecture/supported-features.md`, `README.md` (Settings toggle and tool behavior), and `plans/closure/attachments/004-status.md`. Document explicitly that deep research does not read attachments.

## 12. Acceptance criteria

1. With a ready PDF in the branch, the model can call `list_attachments`, `search_attachments` and `read_attachment`; the answer cites a page and the UI links it.
2. Without attachments, no file tool is advertised.
3. Deep research never advertises a file tool.
4. An ID from another branch or conversation is rejected without disclosure.
5. `text_unavailable` and `failed` attachments return an explanatory tool message, not a crash or a fabricated excerpt.
6. A malicious document stays inside one JSON string in the `tool` message.
7. The seventh call, a 12,001-character read and a 36,001-character total are refused within budget.
8. A mixed web+file run stays within the existing 14/50 tool-call budgets.
9. Disabling `attachment_tools_enabled` removes the tools and leaves inline grounding working.
10. M002/M003 tests and the full workspace gate still pass.

## 13. Stop conditions

- Stop if file tools cannot be scoped to the selected branch without a new query path; do not expose attachment IDs by guess.
- Stop if adding file tools requires raising the regular web-search tool budget; redesign the mix instead.
- Stop if tool results cannot be contained in a single JSON string; do not introduce a free-form delimiter.
- Stop if deep research or a scheduled task run advertises the tools through a shared code path; isolate the availability flag.
- Stop if a provider rejects a mixed web/file tool set in the fixture matrix; keep the setting default-on only where the fixture proves compatibility, and document the fallback.
- Stop if tool activity leaks document text into labels or logs.

## 14. Closure and handoff

Closure requires green gates, a browser tool-call round trip, scoping and budget evidence, and a requirements-to-evidence matrix. Hand off with a frozen read-only tool contract and the `attachment_tools_enabled` setting. Future work (grep, OCR, deep-research attachments, provider-native files) requires a new ADR and milestone; this plan authorizes no additional tools.
