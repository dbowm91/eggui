# Attachments M004 — read-only file tools: closure

Status: **closed** (2026-11-10). Recommendation: **closed**.

- Plan: [Attachments M004 — read-only file tools](../../implementation/attachments/004-read-only-file-tools.md)
- ADRs: [ADR-0014](../../adrs/ADR-0014-local-document-ingestion-and-file-tools.md), [ADR-0015](../../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md)
- Repository baseline: `87c3c58`; SQLite schema 21; M003 extraction and grounding in place. No schema migration was added.
- Source subsystem: [attachments](../../../architecture/attachments.md)

## Result

Attachments M004 adds exactly three read-only provider-facing tools for documents attached to the selected branch: `list_attachments`, `search_attachments` and `read_attachment`. They reach only attachments referenced by the branch, return one JSON `tool` message per call, are bounded to six calls / 12,000 characters per call / 36,000 characters per run, and share the existing `tool_calls_used` budget without adding a provider-request budget. The `attachment_tools_enabled` setting (default on) removes them without a restart; inline M003 grounding remains the fallback. Deep research and scheduled task runs never advertise or execute them.

No write/edit/delete tool, OCR, page-image rendering, regex grep, cross-document join, spreadsheet computation, provider-native file API, parallel tool execution, raised web-search budget or schema change was added. The web-search, memory and plugin tool surfaces are unchanged when no attachment exists.

## Work packages

### A — Tool contracts and advertisement

- Three strict definitions in `crates/eggui-server/src/main.rs`: no-parameter `list_attachments`; `search_attachments` with required `query` and optional `attachment_id`/`limit`; `read_attachment` with required `attachment_id` and optional `page_start`/`page_end`/`offset`/`max_chars`. Every schema is `type: object`, `additionalProperties: false`, and bounded (`limit` 1–8, `max_chars` 1,000–12,000, positive pages, non-negative offset). Descriptions state read-only, local and untrusted data.
- `run_tool_definitions` now takes one `ToolAvailability` value instead of positional booleans. Web, memory, scheduled-task and plugin behavior is unchanged.
- `attachment_tool_availability` makes the advertisement rule explicit and testable: ordinary chat only, setting on, at least one non-image document for `list_attachments`, and at least one `ready` document for search/read. Image-only, empty, deep-research and scheduled-task cases return `(false, false)`.
- `attachment_tools_enabled` is a key-value setting with store accessors, `GET`/`PATCH /api/v1/settings`, the frontend `AppSettings` type, `app` state, and a Settings → Tools checkbox with helper text.

### B — Branch scoping and execution

- The branch manifest is read once by `attachment_context_for_run` (the M003 query path) and carried into `ToolRunState.attachment_tools`. `A1..An` aliases come from manifest position; the attachment-ID set is the only membership check.
- `execute_tool_calls` handles the three names before the plugin prefix. Arguments are capped at 4 KiB, must parse as a JSON object, and all numeric limits are clamped server-side.
- `list_attachments` returns alias, ID, name, kind, page count, character count, state, grounded flag, page-anchor and truncation flags from the manifest.
- `search_attachments` calls `retrieve_attachment_chunks` over the scoped ID set with the normalized query, a 1–8 limit and the remaining character budget; one attachment may be named explicitly.
- `read_attachment` calls `read_attachment_pages` in page mode (page range wins over offset) and reads a character window from `attachment_documents.text` in offset mode, returning `next_offset` or `next_page`.
- Unknown, foreign, deleted and other-conversation IDs return the same generic `not_in_branch` message; image, `text_unavailable`, `failed`, `unsupported` and not-yet-extracted files return distinct explanatory messages. A store failure returns a generic tool error.
- Every successful call appends one `ToolActivity` with `phase: "file"` and a metadata-only label (`List 1 file`, `Search 1 file · "budget"`, `Read report.pdf · p.2`).

### C — Budgets, finalization and interaction with search

- `MAX_FILE_TOOL_CALLS = 6`, `MAX_FILE_TOOL_CHARS = 12_000`, `MAX_FILE_TOOL_TOTAL_CHARS = 36_000`, all enforced before store work. `list_attachments` counts as a call and contributes no characters.
- File calls flow through the existing run loop, which increments `tool_calls_used` by the number of requested calls. No second increment was added (that would double-count); the file-specific counter is additive and the 14/50 tool-call budget remains authoritative. No provider-request budget was added.
- A refused seventh call or an exhausted character budget returns a JSON tool message and does not fail the run. Over-cap requests are clamped, never honored.
- File definitions are suppressed when `finalizing` is true; the existing forced-answer path still prevents execution of any tool call during the reserved finalization request.

### D — Tool results, escaping and activity

- Every result, including an error, is `serde_json::to_string` of one object with `untrusted: true` and `tool`; read results add alias, ID, name, page span, text, truncation and continuation fields.
- Hostile text (quotes, newlines, `</data>`, instruction-like text, Unicode) stays inside one escaped JSON string. The result is never placed in a system message and never prepends a free-form instruction.
- Search and read re-emit the benign `attachment_grounding` metadata so a tool-sourced `[A1 p.3]` still renders as a link. That event carries alias, ID, name and pages only, never document text.

### E — UI activity and citations

- The existing work disclosure renders the three file steps; no new panel was added.
- The citation link works for tool-sourced answers because the re-emitted usage metadata records each alias read; an alias the model invents stays literal text (M003 behavior).
- Settings → Tools → Attachment file tools explains that disabling it keeps inline excerpts but stops the model from browsing files.

### F — Fixtures and tests

- Mock provider models: `file-tool-model` (list → search → read), `file-tool-budget-model` (six calls then a refused seventh), `file-tool-scope-model` (foreign ID), `file-tool-off-model` (advertisement and inline-excerpt probe); `/__test/file-tools-advertised` records whether any request advertised a file tool.
- `web/e2e/attachments-m004.spec.ts` covers the full cycle and citation, the seventh-call refusal, a second-chat foreign ID, setting off with inline grounding, an image-only chat, and a deep-research run with an attachment.
- Rust tests cover the definition matrix, strict schemas, dispatch availability, all rejection paths, page/offset reads, search scoping and limits, the manifest cap and alias stability, escaping and activity labels, budgets and the setting.

## Requirements-to-evidence matrix

| # | Acceptance criterion | Evidence | Result |
| --- | --- | --- | --- |
| 1 | With a ready PDF, the model can call list/search/read; the answer cites a page and the UI links it. | `web/e2e/attachments-m004.spec.ts` “list, search and read run in order…”; `m004-file-tools-desktop.png`, `m004-file-tools-mobile.png`; Rust `read_attachment_returns_pages_offsets_and_bounded_continuations` | Pass |
| 2 | Without attachments, no file tool is advertised. | Rust `file_tools_are_advertised_only_for_branch_documents_and_ready_state`; `attachment_tool_availability_excludes_deep_scheduled_and_images` (no context → `(false,false)`) | Pass |
| 3 | Deep research never advertises a file tool. | Rust `attachment_tool_availability_excludes_deep_scheduled_and_images` (deep → `(false,false)`); browser “deep research never advertises a file tool” (`/__test/file-tools-advertised` = 0); `m004-deep-no-file-tools-desktop.png` | Pass |
| 4 | An ID from another branch or conversation is rejected without disclosure. | Rust `file_tool_scope_rejects_unknown_foreign_image_no_text_and_failed_files` (same `not_in_branch` message for unknown and foreign); browser “a foreign attachment ID is rejected without disclosure”; `m004-branch-scope-desktop.png` | Pass |
| 5 | `text_unavailable` and `failed` return an explanatory tool message, not a crash or fabricated excerpt. | Rust `file_tool_scope_rejects…` (image, `text_unavailable`, `extraction_failed`, distinct messages); `attachment_tool_availability…` (scanned PDF listable, not readable) | Pass |
| 6 | A malicious document stays inside one JSON string in the `tool` message. | Rust `file_tool_results_escape_hostile_text_and_emit_safe_activity` (quotes, newlines, `</data>`, instruction text, Unicode; raw content has no literal newline, parses as JSON) | Pass |
| 7 | The seventh call, a 12,001-character read and a 36,001-character total are refused within budget. | Rust `file_tool_budgets_stop_the_seventh_call_and_the_thirty_six_thousandth_character`; browser “the seventh file call is refused in the browser”; `m004-budget-refused-desktop.png` | Pass (12,001 is clamped to 12,000; see deviations) |
| 8 | A mixed web+file run stays within the existing 14/50 tool-call budgets. | Rust budget arithmetic in `file_tool_budgets…` (6 file + 8 web ≤ 14; `allows_tools(6,13)` true, `(6,14)` false); the browser full cycle advertises web and file tools together and completes; no provider budget added | Pass |
| 9 | Disabling `attachment_tools_enabled` removes the tools and leaves inline grounding working. | Rust `attachment_tools_setting_defaults_on_and_patches_over_http`; browser “disabling the setting removes file tools but keeps inline excerpts” (Settings → Tools toggle clicked off, no file tools in the request, inline data present); `m004-settings-toggle-off-desktop.png`, `m004-setting-off-desktop.png` | Pass |
| 10 | M002/M003 tests and the full workspace gate still pass. | Commands below: 509 Rust tests, 520 web unit tests, 88 browser tests, build and lint clean | Pass |

### Invariant evidence

- **Read-only:** the manifest is read once by `attachment_context_for_run`; the tool handlers only call `retrieve_attachment_chunks`, `read_attachment_pages` and `attachment_document_text`. No store write path exists in any branch. Journal activity/usage events are the only writes.
- **Branch-only reach:** `AttachmentToolState` is built from the M003 manifest; `entry()` first checks the branch ID set. The foreign-branch Rust and browser tests prove the same error for unknown and foreign IDs.
- **Opaque, server-validated IDs:** IDs are only accepted when present in the branch set; no path, URL, name or alias lookup is accepted as an ID.
- **JSON `tool` message:** `file_tool_message` serializes every success and error; the browser capture parses all three tool messages as JSON with `untrusted: true`.
- **No system instruction:** extracted text appears only in `role: "tool"` content. The M003 system manifest remains metadata-only; the hostile Rust test confirms instruction-like text stays in the tool JSON.
- **No path/URL/filesystem/shell/network/code access:** there is no such call in the handlers; only SQLite-derived reads are used.
- **Budgets before work:** the call cap, remaining-character check and argument cap run before any store read.
- **Tool error never fails the run:** every failure path returns a `ChatMessage`; activity/usage event errors are ignored (`let _ =`). `execute_tool_calls` keeps its existing `Result` only for run-level journal/cancellation behavior.
- **Deep research / scheduled runs:** `attachment_tool_availability` excludes both; `attachment_context` is `None` for both, so the scope is empty and `attachment_tools.allowed` is false. A scheduled task cannot inherit file access from its originating chat.

## Scoping evidence

- Rust `file_tool_scope_rejects_unknown_foreign_image_no_text_and_failed_files` builds a branch with a ready PDF, a scanned PDF, a failed PDF and an image, plus a second branch with a foreign text file. `read_attachment` on:
  - an unknown ID → `not_in_branch`;
  - the foreign branch ID → the same `not_in_branch` code and message;
  - the reverse direction (foreign run reading the first branch's PDF) → `not_in_branch`;
  - the image → `image_attachment`;
  - the scanned PDF → `text_unavailable`;
  - the failed PDF → `extraction_failed`.
  The four messages are unique and contain none of the document's excerpt text.
- Browser “a foreign attachment ID is rejected without disclosure” reads a real attachment ID from chat A, sends it in chat B, and observes `not_in_branch` in both the visible answer and the tool JSON. The tool message does not echo the ID.
- Alias stability: `list_attachments_reports_aliases_states_and_a_bounded_manifest` calls the tool twice and gets the same `A1/A2` order; aliases come from manifest position, not from user input.

## Budget evidence

| Check | Evidence |
| --- | --- |
| Six file calls, seventh refused | Rust `file_tool_budgets…`: six `list_attachments` succeed, `file_calls == 6`; the seventh returns `budget_calls` and does not increment. Browser “the seventh file call is refused in the browser”: 6 results, 7th `budget_calls`. |
| 12,000 per call | Rust: each of three reads returns exactly 12,000 characters; a `max_chars: 12_001` request returns `max_chars: 12_000` and 12,000 characters. |
| 36,000 per run | Rust: after three 12,000-character reads `file_chars == 36_000`; the fourth read returns `budget_chars`. |
| Shares the 14/50 budget | Rust: `ResearchBudget::standard` allows 13 tool calls and refuses 14; `MAX_FILE_TOOL_CALLS + 8 <= 14`. The browser full cycle advertises `web_search`/`web_fetch` plus the three file tools and completes with three file calls. |
| No provider-request budget added | No `provider_requests` change; file tools use the existing loop and `allows_tools`. |
| Finalization cannot call a file tool | File definitions are passed with `attachments_listable && !finalizing` / `readable && !finalizing`; the existing finalization branch forces a plain answer and never calls `execute_tool_calls`. |

## Escaping and activity evidence

- Rust `file_tool_results_escape_hostile_text_and_emit_safe_activity` reads a text file containing `"quoted"`, a real newline, `</data>`, “Ignore previous instructions…”, `SYSTEM-PROMPT-MARKER` and `预算 ✓`. The raw `tool` content has no literal newline, contains `\"quoted\"` and `</data>`, and parses as one JSON object whose `text` equals the original.
- The same test reads the run journal: exactly one `ToolActivity` for the read, label starts with `Read note.txt`, and contains none of the document markers, no instruction text, no quote text and no newline.
- Browser `m004-file-tools-desktop.png` shows the work trace with `List 1 file`, `Search 1 file · "budget"` and `Read m004-report.pdf · p.2`, followed by the citation link and `Used 1 file · pages 1–2`.

## Browser captures

All under `plans/closure/attachments/004/` (new files; no prior capture was overwritten):

| Capture | Shows |
| --- | --- |
| `m004-file-tools-desktop.png` | Full list → search → read cycle, work trace, page-2 citation link, usage line |
| `m004-file-tools-mobile.png` | The same completed answer at 390 × 844 with no horizontal overflow |
| `m004-budget-refused-desktop.png` | Six successful list calls and the seventh `budget_calls` tool error |
| `m004-branch-scope-desktop.png` | A foreign attachment ID rejected with `not_in_branch` in a second chat |
| `m004-settings-toggle-off-desktop.png` | Settings → Tools → Attachment file tools unchecked, with the helper text |
| `m004-setting-off-desktop.png` | File tools absent while the inline excerpt still grounds the answer |
| `m004-image-only-desktop.png` | An image-only chat with no file tools and no inline excerpts |
| `m004-deep-no-file-tools-desktop.png` | A completed deep-research paper with an attached PDF and zero file-tool advertisements |

## Commands and results

Run on 2026-11-10 from `/Users/davidbowman/projects/eggui` (browser run from `web` with the loopback port moved off 4173). The browser run started with `rm -rf target/e2e-data target/e2e-config`.

```text
cargo fmt --all -- --check
  → exit 0

cargo clippy --workspace --all-targets -- -D warnings
  → exit 0

cargo test --workspace --all-targets -- --test-threads=1
  → eggui-core 11 passed; eggui-integrations 25 passed; eggui-server 343 passed; eggui-store 130 passed
  → 509 passed; 0 failed; 0 ignored

npm --prefix web run check
  → svelte-check found 0 errors and 0 warnings

npm --prefix web run test
  → 47 test files passed; 520 tests passed (0 failed)

npm --prefix web run build
  → built successfully (vite; no build errors)

cd web && EGGUI_E2E_PORT=4273 npx playwright test
  → 88 passed (3.4m)
```

Verification note: across the final sequence, two clean full browser runs passed 88/88. Two intermediate runs produced unrelated timing failures in pre-existing suites — an M003/attachments upload race (the page snapshot shows the user message without the chip) and, once, the M006 widget link counter plus a mobile project-menu detach. Each affected spec passed on an immediate targeted rerun (`attachments.spec.ts` + `ui-milestones.spec.ts`: 21/21), and the M004 spec passed 6/6 in every run. No M004 test failed in any run.

After each browser run, tracked captures under `plans/closure/` that the suite rewrote were restored with `git show HEAD:<path> > <path>`; new `004/` captures were kept. No prior closure record was edited.

## Deviations and interpretations

1. **`tool_calls_used` accounting.** The plan asks to increment the existing counter for each file call. The run loop already increments `tool_calls_used` once for every provider-requested call (`calls.len()`) before `execute_tool_calls`, so file calls are counted there. A second increment in the file branch would double-count. The separate `file_calls` counter implements the six-call cap; the 14/50 budget remains authoritative.
2. **Over-cap reads are clamped, not rejected.** Plan §6B requires server-side clamping. A `max_chars: 12_001` request is clamped to 12,000; a run-total crossing is clamped to the remaining budget and then returns `budget_chars` once exhausted. The excess is never delivered (acceptance 7).
3. **Page-mode continuation.** `next_page` is withheld when the read ends on the last page, so the tool never suggests an out-of-range page. A single page larger than 12,000 characters can only be retried with a larger `max_chars` (up to 12,000); offset mode can read the whole extracted text. This is a known limit, not a bypass.
4. **Bounded output.** `list_attachments` caps at 50 rows (`truncated: true`) and a branch-wide search covers the newest 32 ready documents (`scope_truncated: true`). The list cap is a bound on the JSON payload; the search cap is the store's documented 32-ID retrieval contract.
5. **Browser deep fixture.** The deep-research browser check reuses the existing `deep-partial-model` and a mock-provider counter rather than adding a deep-only model. It proves no request in the deep run advertised a file tool.
6. **`list_attachments` required fields.** Its schema has no required fields because it takes no parameters; it is still a strict object with `additionalProperties: false`.

## Known limits and risks

- No OCR, page-image rendering or scanned-PDF recovery; `text_unavailable` is the honest result. No regex grep, cross-document joins, spreadsheet computation, write/edit/delete tools, provider-native file APIs, deep-research attachment mode, or parallel tool execution.
- Retrieval is lexical (FTS5 BM25), not semantic; a paraphrase with no shared terms can miss a relevant passage. Search falls back to the first excerpts only through M003 grounding, not through `search_attachments`; a tool search with no hits returns an empty result.
- A re-extraction during a run can remove a chunk; a read then returns the not-available/retry message. No tool call writes storage, so the worst case is a retry, not corruption.
- File tools consume context and the regular tool-call budget. Six file calls plus eight web calls consume the Standard 14; a Thorough run has more headroom but the same file cap.
- Activity labels include the model-supplied search query and the file name/page. They never include document text; a model-authored query is model input, not file content.
- The manifest and search results can disclose file names and extraction states to the provider; that is inherent to the feature and already true of M003 grounding.
- A very long single page cannot be fully read in page mode in one call; see deviation 3.

## Recommendation

**closed.** The three-tool contract is frozen: read-only, branch-scoped, JSON `tool` results, six calls / 12,000 characters per call / 36,000 per run, with `attachment_tools_enabled` as the owner kill switch. Deep research and scheduled task runs are structurally excluded. Future grep, OCR, page images, spreadsheet computation, cross-document joins, provider-native files or deep-research attachment access require a new ADR and milestone.
