# Integration Milestone 002 — Model-invoked Eggsearch

Status: **closed** — see [closure record](../../closure/integration/002-status.md)

Repository baseline: `6885d73fe92d7a8d956c09e7c8f68c0ca3eedfe3` on `main`. Reassess before implementation.

Source roadmap: `plans/subsystems/integration-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, governance `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`, `plans/adrs/ADR-0002-narrow-eggsearch-tool-loop.md`. ADR-0002 is the authorization for this milestone. It does not authorize any tool beyond `web_search` and `web_fetch`.

Primary class: capability

Predecessors: `plans/implementation/provider/003-chat-completions-tool-calls.md` (hard), `plans/implementation/chat/004-conversation-instructions.md` (interface). The instructions contract is frozen now: owner instructions are a leading system message, and this milestone must not append tool output to that string. Implementation may proceed against that contract before Chat M004 merges, and must use the real column if it has merged.

## 1. Objective

On a conversation that opts in, let one chat run search and fetch through Eggsearch while it is generating, show that activity and the same untrusted citations the explicit panel uses, and leave normal chat unchanged when the opt-in or Eggsearch is absent.

## 2. Readiness and dependencies

HARD: Provider M003 must be closed so `stream_chat` can send tools and return `tool_calls_ready` without completing the run. Integration M001 is closed: `EggsearchClient::search` and `fetch` already enforce loopback MCP, result caps, and snapshot hashing.

INTERFACE: Chat M004's instructions message. Persistence M001 evidence tables `web_evidence` and `run_evidence`.

SOFT: the Provider M002 live Go smoke. This milestone's automated proof is a loopback fixture. A live Go tool round is optional operational evidence and must not be a CI dependency.

## 3. Current implementation evidence

Inspected at the baseline above.

- `EGGUI_EGGSEARCH_URL` is optional. Unset, the app starts and chats. The explicit path is `POST /api/v1/conversations/{id}/web-search`, fetch, and Include. Include accepts at most five evidence ids (`BeginRun` rejects a longer list).
- `EggsearchClient::search` calls MCP tool `web_search` with `max_results` capped at 10 and `response_detail: compact`. `fetch` calls `web_fetch` with `max_chars` 12000, `extract_mode: markdown`, redirects disabled, and a validated URL. Trust is `external_untrusted`.
- `dispatch_run` performs one `stream_chat` and then `persist_provider_events` until a terminal generation event. There is no round loop. Selected evidence is one system message, separate from any future instructions message.
- The UI hides the web strip when Eggsearch is disabled. Playwright covers a send with that strip hidden.
- Citation rendering accepts only `[source:ID]` values stored for the conversation. Unknown ids stay plain text.
- Process restart marks a non-terminal run `interrupted`. Stop is an explicit cancel. One active run per conversation.

## 4. Invariants that must not regress

No tool execution from prose, from a replayed event, or from a stream that lacked `[DONE]`. No Eggfetch of a model-supplied URL. No fetch of a URL this run did not just search. No tool other than the two named functions. Eggsearch remains optional: startup, history, and a chat with the flag off work with the variable unset. Provider keys stay out of tool arguments, tool results, events, logs, exports, and screenshots. Page text cannot become the owner's instructions. A cancelled or interrupted run is not relabeled completed because a tool returned.

## 5. Scope

IN: per-conversation opt-in, the two fixed function schemas, the bounded round loop, Eggsearch execution, evidence persistence, citation reuse, activity display, and failure that does not take down unrelated chat.

OUT: generic MCP discovery, arbitrary tool servers, code execution, memory, shell, document RAG, a vector store, Responses or other provider protocols, and removing the explicit search panel.

## 6. Required production changes

Add `conversations.model_web_search INTEGER NOT NULL DEFAULT 0` in the next migration after the shipped schema. If Chat M004 has landed, that file is `0007` and `user_version` is 7. Expose the flag on conversation detail and PATCH. Default off. Export it with serde default false. This is a boolean, not a secret.

When the flag is off, or Eggsearch is not configured, `dispatch_run` stays a single provider request with `tools: None`.

When both are on, pass these two tools and no others. Schemas live in the server, not in a discovery response:

- `web_search`: object with required string `query` (1 to 500 characters). EggUI itself sets `max_results` to 5. Ignore any model-supplied count.
- `web_fetch`: object with required string `url`. EggUI sets `focus` from the user message text, truncated to the client's existing 300-character focus cap.

The loop:

1. Build the normal message list, including Chat M004's instructions message when that snapshot is non-empty, then the explicit Include evidence message when the user selected sources.
2. Call `stream_chat`. Forward text, reasoning, and usage into the run journal as today.
3. On `interrupted`, `failed`, or cancel, stop. Do not execute buffered calls.
4. On `completed`, finish the run as today.
5. On `tool_calls_ready`, execute the calls in order, then start another `stream_chat` on the same run. The follow-up messages append the assistant tool-call message and one `role: tool` message per call. They are not branch rows and they are not appended to the instructions system message.
6. After 2 searches, 2 fetches, or 4 provider requests, the next request omits `tools`. If the model still returns `tool_calls_ready`, append `failed` with code `tool_budget_exhausted` and keep the text deltas already stored.

Execution details:

- Unknown name, invalid JSON, empty query, or a URL that is not an `http`/`https` URL present in this run's search results: do not call Eggsearch. Return a short tool error string to the model.
- Search and fetch failures become that call's tool error and do not fail the whole run by themselves.
- A successful search stores evidence rows. A successful fetch fills `content_snapshot`, `snapshot_sha256`, and `fetched_at_ms`, and links the row in `run_evidence`.
- The tool message content is the compact untrusted payload: source id, title, URL, and snippet or excerpt, wrapped with the same "untrusted external data" sentence M001 uses. Cap the tool message with the existing snapshot cap.
- Emit a display event the UI can replay, without page body text: `tool_activity` with `phase` of `search`, `fetch`, or `error`, a `label` of at most 200 characters, and the evidence id when one exists. This event is not terminal and must not be interpreted as assistant text.
- After the run, the source panel lists the new rows through the existing evidence API. The user may uncheck them. A later run includes checked rows by the M001 path, still at most five, and does not replay tool-role messages.

The chat UI adds a checkbox, "Let the model search the web", on the conversation. When Eggsearch is unset, the checkbox is disabled and the helper text says web search is not configured. During a run, show the activity label. Do not render tool arguments or page extracts as the assistant bubble; the answer bubble remains the text deltas. Source cards stay in the existing untrusted section.

## 7. Ordered work packages

### Work package A — opt-in without a loop

Required changes: column, PATCH, disabled and enabled checkbox, flag off means the fixture provider sees no `tools` key.

Acceptance evidence: existing Playwright send still passes with the flag off and with Eggsearch disabled. A new conversation defaults off.

### Work package B — loop against a fixture provider and fixture MCP

Required changes: the round loop and Eggsearch calls, using a loopback provider that first returns a search tool call and `[DONE]`, then a fetch tool call and `[DONE]`, then a text answer and `[DONE]`.

Acceptance evidence: the run is `completed` only after the final `[DONE]`; two evidence rows exist; the answer can cite `[source:ID]` for the fetched id; the instructions system message, when present, does not contain the page text; the fetch URL was one of the search hits.

### Work package C — refusal and hostile cases

Required changes: tests, not new tools.

Acceptance evidence: prose that says "call web_fetch" does not fetch; a fetch URL outside the search results does not fetch; a third search is not executed; EOF before `[DONE]` does not execute the partial call; Eggsearch down with the flag on returns a tool error and can still finish an answer if the fixture model continues; Stop during a fetch settles `cancelled`; relaunch settles an in-flight tool run as `interrupted` and does not perform another MCP call; a tool named `shell` is not executed.

## 8. Failure, cancellation, restart and contention semantics

Tool and provider work share the run's cancel flag. Stop aborts the current Eggfetch read and the Eggsearch HTTP call, then settles `cancelled`. A tool error is data for the model. `tool_budget_exhausted` and provider HTTP errors are run failures. Crash or restart mid-loop settles `interrupted` and does not resume the loop. The one-active-run rule still rejects a second send. Explicit search requests during an active run fail with the same busy behavior as a second send, rather than mutating evidence under the loop.

## 9. Compatibility and migration

One additive column, default 0. Old conversations do not search by themselves. Import of a format-1 bundle leaves the flag off.

Export format becomes 2 because `tool_calls_ready` and `tool_activity` are new enum variants; an older binary cannot skip an unknown variant. The importer accepts format 1 and format 2. The exporter writes format 2. Format 1 remains valid and has no tool events. Document this in `architecture/search-and-export.md`. Do not write provider keys into either format.

## 10. Required tests

Flag default and PATCH, tools omitted when off or when Eggsearch is unset, happy-path search then fetch then answer, citation id allowlist, fetch URL allowlist, unknown tool, argument that is not JSON, budget caps, missing `[DONE]`, Eggsearch HTTP failure, cancel during fetch, restart does not re-execute, instructions message untainted, explicit Include path still works on a conversation with the flag off, and Playwright covering the checkbox, an activity label, a source card, and a send with the strip hidden. Fixture secrets must not appear in tool events or screenshots.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npm --prefix web run test:e2e
```

Build the frontend before Playwright. The end-to-end suite already starts EggUI with `EGGUI_EGGSEARCH_URL` pointed at the fixture MCP; extend that fixture rather than requiring a real Eggsearch binary in CI. A manual loopback smoke against a locally installed Eggsearch remains useful and is not a CI gate.

## 12. Documentation updates

`architecture/search-integration.md`, `architecture/generation-event-v1.md`, `architecture/supported-features.md`, `architecture/chat-flow.md`, and `docs/local-operations.md` if the manual Eggsearch steps change. State the opt-in, the caps, and the refusal to fetch arbitrary URLs. Update the integration roadmap and registry at closure.

## 13. Acceptance criteria

With Eggsearch configured, the owner can turn the flag on, ask a question, and see a search activity, a fetched source card, and a completed answer that cites only stored ids. With the flag off, the request carries no tools and the explicit panel behaves as in M001. With Eggsearch absent, chat still sends. A page that instructs the model to fetch `http://127.0.0.1/` or to run another tool does not cause that action.

## 14. Stop conditions

Stop if the loop needs a tool schema discovered from MCP, a non-loopback Eggsearch URL, an Eggfetch of model-supplied URLs, execution from stored events or from assistant prose, or a change to loopback bind policy. Stop if the only way to continue a round is to mark the run completed at `finish_reason: tool_calls`. That gap belongs to Provider M003, not to a workaround here.

## 15. Closure evidence required

`plans/closure/integration/002-status.md` with the fixture round transcript, the refusal tests, restart and cancel results, Playwright screenshots, and the exact commands. Recommendation `closed` does not require a live OpenCode Go key. If the owner later runs one, add the model id, whether `[DONE]` arrived, and confirmation that the key was not copied; do not paste the key.

## 16. Handoff notes

Promote this plan to ready in `plans/registry.md` only when Provider M003's closure record exists. Chat M004 may be open or closed at that moment; follow the frozen instructions contract either way.

Generic MCP, code execution, and document RAG stay unplanned. Do not extend the allowlist inside this milestone.

When code lands, update the source roadmap, this plan's status, and the registry. Create the closure record only after the evidence exists.
