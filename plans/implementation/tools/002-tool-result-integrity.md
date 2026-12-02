# Tools M002 — Tool result integrity and disclosure

Status: **closed** (2026-12-02): implemented in the uncommitted working tree on 2026-12-02; commit pending. See [closure record](../../closure/tools/002-status.md). No schema.
Repository baseline `e11d6f7`, schema 60. Companion research:
[2026-12-01 audit](../../research/2026-12-01-bot-memory-delegation-and-tool-use-audit.md) (F3).
Primary class: correctness, trust.

Source roadmap: [tools-roadmap](../../subsystems/tools-roadmap.md).
Applicable decisions: [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(the search payloads), [ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the catalog this
repairs), [ADR-0037](../../adrs/ADR-0037-eggsearch-0-4-5-canonical-fetch-and-model-facing-knowledge-brief.md)
(the brief whose upstream flags are already disclosed). Process:
[planning process](../../003-planning-process.md) §2.

## 1. Objective

No tool result is shortened without saying so. When a payload does not fit its bound, the
model receives the visible part plus one line naming what was omitted and how to get the
rest. A complete-looking result that is not complete is the defect; a disclosed short one
is acceptable.

## 2. Readiness and dependencies

- **Hard:** none. No ADR, no schema, no new dependency.
- **Interface:** `execute_tool_calls` (`crates/eggui-server/src/main.rs:13236`),
  `MAX_TOOL_PAYLOAD_CHARS` (`:94`), `truncate_payload` (`:8126`) and
  `knowledge_brief_payload` (`:9297`).
- **Soft:** [Tools M003](003-concurrent-tool-execution.md) touches the same function and
  should land after this one, so the effect extraction works against the disclosed shape.
- **Operational:** none.

## 3. Inspected current-state evidence

- `MAX_TOOL_PAYLOAD_CHARS = 12_000` (`main.rs:94`) is applied with
  `.chars().take(...)` and no marker in the `web_search` branch
  (`:14056-14059`) and the `knowledge_brief` branch (`:14237-14240`).
- The `web_fetch` branch applies the same cut at `:14471-14474`, but each per-URL body has
  already gone through `truncate_payload` (`:8126-8133`), which appends `…`, so its final
  cut is a backstop rather than the primary loss.
- `memory_search` appends items until `payload.len() >= 8 * 1024` and then returns
  `payload.chars().take(8 * 1024)` (`:13578-13690`), so the last item can be cut
  mid-sentence with no marker.
- `knowledge_brief_payload` already discloses the *upstream* omissions: a note for
  `budget_exhausted` and one for `truncated` (`:9321-9334`). That is the wording
  precedent; the transport cut below it has none.
- Commit `b8660a4` fixed the same defect class for those upstream flags and added the
  sentence in `architecture/search-integration.md:59`. The tree therefore already holds
  the rule this plan applies to every tool payload.
- The payload builders are unbounded by construction: a `web_search` result carries up to
  eight cards with a snippet and two excerpts (`web_search.rs:186-197`), and the brief
  carries up to eight rows with a snippet each.

## 4. Invariants and non-goals

Invariants:

- A tool result never exceeds its existing bound. The bound is not raised.
- A shortened result names the omission in the same payload, in the untrusted-data frame
  the tool already uses, and never looks like an instruction.
- Truncation prefers a line boundary and never splits a `[source:ID]` or `URL:` line, so a
  citation token the model can see is a token it can cite.
- Tool budgets, evidence persistence and every handler's behaviour are unchanged.
- The disclosure is deterministic, so a stored transcript replays identically.

Non-goals:

- Raising `MAX_TOOL_PAYLOAD_CHARS` or the 8 KiB memory bound.
- Pagination or continuation tokens for tool results.
- Changing what any tool returns when it fits.
- A generic response-size policy for non-tool messages (attachments and documents own
  their own bounds).
- Cost or token accounting of the omitted bytes.

## 5. Expected changes

**Helper.** In `main.rs`, next to `truncate_payload`:

```rust
fn bounded_tool_payload(text: &str, limit: usize, hint: &str) -> String
```

- Returns `text` unchanged when `text.chars().count() <= limit`.
- Otherwise takes at most `limit` characters, backs up to the last newline when that keeps
  at least half the budget, and appends one line:
  `\n[tool result truncated: {shown} of {total} characters shown. {hint}]\n`.
- The marker itself counts against the limit.
- `hint` is a constant per call site: `"Narrow the query or ask for fewer results."`
  (`web_search`), `"Raise max_items (up to 8) or narrow the topic."` (`knowledge_brief`),
  `"Request fewer URLs or fetch one URL per call."` (`web_fetch`),
  `"Use a narrower query."` (`memory_search`).

**Call sites.** Replace the three `.chars().take(MAX_TOOL_PAYLOAD_CHARS)` expressions and
the `memory_search` cut with the helper. Keep `truncate_payload` for the per-URL body; the
helper wraps the assembled fetch payload.

**Enumeration guard.** A unit test walks a list of every branch that builds a model-facing
payload and asserts that a maximal synthetic payload either fits or contains the marker.
The list is a constant beside the helper, so a new branch that forgets to register is
visible in review rather than silent.

## 6. Ordered work packages

- **WP1 — Helper.** `bounded_tool_payload`, its unit tests (exact fit, one over, multibyte
  boundary, line-boundary preference, marker counted in the limit) and no call site yet.
- **WP2 — Apply.** Switch `web_search`, `knowledge_brief`, `web_fetch` and `memory_search`.
  Each branch gains a focused test that builds an oversized synthetic payload and asserts
  the marker and the retained prefix.
- **WP3 — Enumeration guard.** The branch list and the maximal-payload test; a deliberately
  unregistered branch makes the test fail.
- **WP4 — Citation safety.** A `web_search` payload whose last card would be split asserts
  that the retained text ends on a line boundary and that any `[source:ID]` retained is
  complete.
- **WP5 — Docs and registry.** `architecture/tools.md` states the rule once;
  `architecture/search-integration.md` points at it; the roadmap and registry record the
  milestone.

## 7. Crash, cancel, error and concurrency semantics

- Truncation is pure and synchronous; there is no partial state to recover.
- A cancelled run produces no tool message, as today; the helper is not reached.
- Concurrent tool calls (Tools M003) each apply the helper to their own payload, so the
  disclosure is per result and never merged across calls.
- An empty or one-character over-limit payload still gets a marker; a payload with no
  newline falls back to a hard character cut and says so by the same marker.

## 8. Migration and compatibility

No schema, no route, no setting. A stored transcript written before this change keeps its
unmarked result; only new runs are disclosed. Exports are unchanged because tool messages
are already stored as text. A client that renders tool activity is unaffected: the marker
is part of the tool result, not a new event.

## 9. Focused tests

- Helper: exact fit returns input; one over returns the marker; multibyte content never
  panics and never splits a scalar; a trailing newline is preferred when available.
- Per branch: `web_search`, `knowledge_brief`, `web_fetch` and `memory_search` each return
  a marked payload at their maximum synthetic size and an unmarked one below it.
- Citation safety: no retained `[source:ID]` token is partial.
- Enumeration: the registered branch list covers every payload builder in
  `execute_tool_calls`; an unregistered builder fails the test.
- Regression: the existing knowledge-brief budget/truncation notes still appear alongside
  the transport marker when both apply.

## 10. Broad tests and verification commands

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
```

Live check, on the existing development data directory: run one search that returns eight
cards and confirm the model-facing result either fits or ends with the marker; repeat for
`knowledge_brief`. No browser evidence is required because no UI changes.

## 11. Docs

`architecture/tools.md` gains one paragraph: every model-facing tool result is bounded and
a cut is disclosed in the payload. `architecture/search-integration.md:59` gains a clause
that the transport cut follows the same rule as the upstream brief flags. The tools
roadmap and the registry record M002.

## 12. Acceptance

1. No model-facing tool result ends with a silent `.chars().take(...)`.
2. An over-limit result carries one marker naming shown and total characters and a
   tool-specific next step.
3. A retained `[source:ID]` token is never partial.
4. The existing knowledge-brief upstream notes still render when both cuts apply.
5. The full gate set passes, and the live check shows a marked payload.
6. No tool budget, handler or stored transcript shape changes.

## 13. Stop conditions

- The helper cannot be applied without changing a tool's semantics or budget.
- A branch's payload is built by more than one owner in a way that makes one marker
  ambiguous; stop and give that branch a structured result instead.
- The marker would exceed a provider's tool-result size limit on its own.
- A test can only prove the change by lowering a bound elsewhere.

## 14. Closure evidence and handoff

Closure record at `plans/closure/tools/002-status.md` with a requirements-to-evidence
matrix for the six acceptance items, the exact commands and results, the per-branch
oversized-payload tests, and the live marked payload. Handoff: [Tools M003](003-concurrent-tool-execution.md)
consumes the helper and must not reintroduce a raw cut while extracting handlers.
