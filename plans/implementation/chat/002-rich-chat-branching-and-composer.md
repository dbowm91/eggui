# Chat Milestone 002 — Rich chat, non-destructive branches and composer

Status: blocked

Repository baseline: `9fffbe2a3e5b815922e7ce3356abb98d2ef80c7b` (planning-only bootstrap; **no EggUI runtime code** at handoff).

Source roadmap: `plans/subsystems/chat-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, governance `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`.

Primary class: capability

## 1. Objective

Provide the mature chat interactions users expect: edit prior messages, regenerate answers with optional alternate model/settings, navigate versions/branches, copy/highlight rich content, display supported reasoning, and protect drafts/context selection.

## 2. Why this milestone is blocked / dependencies

HARD: Chat M001, Persistence M001 closed. INTERFACE: Provider M001 reasoning/capability semantics. Depends on migration-safe message versions already supplied by Persistence.

## 3. Current implementation evidence

No implementation at planning baseline. Branching must build on authoritative immutable versions rather than overwrite previous rows; fallback to flat mutable history is prohibited.

## 4. Invariants that must not regress

Edits/regenerations retain old versions; continuation follows currently selected branch only; all model request context comes from selected ancestor chain, not sibling alternatives. Output/reasoning/tool events are never conflated. Markdown is sanitized and syntax highlighting does not execute code. Keyboard operations do not eat unsent composer content.

## 5. Scope

IN: branching/version controls, regenerate/continue, prior user-message editing, safe GFM Markdown, fenced code/highlighting/copy, math rendering, supported reasoning disclosure, draft persistence, model/settings overrides, context window display and bounded message selection. OUT: automatic semantic summarization/compaction, MCP tool execution, full canvas, document RAG, online collaboration.

## 6. Required production changes

Add selected branch/view DTO and frontend alternate generation arrows, explicit edit-fork semantics, backend context assembler traversing only selected ancestors, token/byte budget and visible truncation warning, rendered Markdown sanitizer, code-copy buttons, math typesetting behind safe parser, reasoning panel only on typed reasoning event, component keyboard/focus behavior. Persist draft per conversation (or browser with documented storage caveat) and use a stable message reference for async generation. Do not expose raw HTML from model or render executable links without safe attributes.

## 7. Ordered work packages

### Work package A — branch/edit model

Required changes: Wire immutable edit/regenerate endpoints to version DAG, view alternatives without mutating history, and change selected tip atomically; preserve historical tool/usage metadata per run.

Acceptance evidence: Edit at an ancestor and regenerate creates a fork; both old and new descendant paths remain navigable after restart.

### Work package B — rich content reader

Required changes: Add GFM tables/lists/code fences, highlighting, code copy, math, long-content virtualization where justified and secure Markdown sanitization; show reasoning only when provider emitted typed reasoning.

Acceptance evidence: Unsafe model HTML/scripts/URLs inert; keyboard + touch code copy works; large histories remain responsive.

### Work package C — context/drafts

Required changes: Build deterministic branch context serializer with explicit budget/error when context exceeds model limit; persist unsent drafts per conversation, preserve on refresh, handle model switch and continue action.

Acceptance evidence: Generated prompt includes only selected branch; draft survives navigation; model change doesn't silently discard conversation.

## 8. Failure, cancellation, restart and contention semantics

If a generation begins on branch A and user selects branch B, completion remains attached to A unless explicit application-owned branch switch logic selects otherwise. Concurrent edits use optimistic revision checks and conflict UI. If context is too large, report before dispatch; do not truncate random middle messages unnoticed. Sanitizer rejects malformed URL/HTML.

## 9. Compatibility and migration

Extend existing schema only through reviewed migrations. Preserve previously emitted run event and message formats. Persisted unsent drafts must not be included in export inadvertently unless opted in.

## 10. Required tests

Branch DAG/edit/regenerate concurrency and restart fixtures; context selected-path exactness, token-budget negative cases, XSS corpus and malicious Markdown, math/code/tables, copy/keyboard/mobile browser E2E; performance with long output and hundreds of messages.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run. Run the focused suites as the workspace introduces them, then the broad gate; document environment exceptions.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
# browser E2E edits, branches, sanitizer and long transcript
```

## 12. Documentation updates

architecture/message-branches-and-context.md, supported Markdown and reasoning contract, keyboard guide, migrations and registry.

## 13. Acceptance criteria

User can edit prior prompt, regenerate with another model, switch between both resulting branches after restart, copy code, read safe math/Markdown and resume drafting without losing text.

## 14. Stop conditions

If storage cannot represent versions without deleting previous content, return to Persistence milestone and create a corrective plan; do not fake branch navigation in the client.

## 15. Closure evidence required

API/data migration evidence, browser record of ancestor edit and version switch after restart, XSS negative results and exact commands.

## 16. Handoff notes

Reasoning controls must display model-exposed reasoning only; no hallucinated thinking transcript or synthetic private reasoning.

When code lands, update the source roadmap, this plan's status, `plans/registry.md`, and create `plans/closure/chat/002-status.md` only after evidence has been gathered. Reassess the repository baseline and guard unrelated owner changes.
