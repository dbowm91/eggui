# Chat Milestone 001 — Daily-use streaming chat interface

Status: blocked

Repository baseline: `9fffbe2a3e5b815922e7ce3356abb98d2ef80c7b` (planning-only bootstrap; **no EggUI runtime code** at handoff).

Source roadmap: `plans/subsystems/chat-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, governance `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`.

Primary class: capability

## 1. Objective

Make EggUI worth opening every day: model picker, conversation navigation, readable streaming answers, fast responsive composer, accessible controls, usable stop/retry behavior, and durable history across reloads.

## 2. Why this milestone is blocked / dependencies

HARD: Foundation M001, Provider M001 and Persistence M001 closed. Their API/event/DB contracts must be stable before this is ready.

## 3. Current implementation evidence

The repository begins without application code. Eggpool/Provider supplies model and normalized generation events; Persistence supplies conversations and runs. A server test fixture is not a substitute for a functional browser flow.

## 4. Invariants that must not regress

One selected conversation branch is authoritative; send and stop remain correct under slow streaming, retries, network loss and reload. No false success or duplicate assistant messages. Focus, selection and drafts are not destroyed by each token. Keyboard and touch work without hover-only affordances. CSP and Markdown sanitization remain enforced.

## 5. Scope

IN: Svelte app shell, sidebar/responsive navigation, searchable model picker, new/open/rename chats, composer, send, stop, retry failed run (new run ID), incremental response display, status/error/usage indicators, chat history and loading/empty states, baseline Markdown rendering/copy. OUT: edit+branch UI (Chat M002), full folder/FTS organization (Persistence M002), image uploads, voice, agent tools.

## 6. Required production changes

Introduce normalized frontend stores keyed by conversation ID and run ID, typed versioned API client, SSE reconnect Last-Event-ID or explicit cursor replay, bounded animation-frame/coalesced rendering to prevent token-level rerender storms, scroll anchoring respecting reader position, explicit actionable error banners. Use accessible semantics, narrow/mobile breakpoint and persistent draft state; no direct provider API calls from browser. API admission performs per-conversation active-run policy and returns stable run identity before streaming.

## 7. Ordered work packages

### Work package A — navigation and composer

Required changes: Build sidebar/new chat/history, conversation selection and title editing, model picker grouped by connection, composer with Enter/Shift+Enter configurable shortcut, visible send/stop and proper focus.

Acceptance evidence: Keyboard-only creates chat and sends; no crash with zero providers or no conversations; narrow screens have usable navigation.

### Work package B — real streaming integration

Required changes: Connect to application generation route, consume typed event envelope, handle retry/stop/reconnect and restore persisted run partials, terminal status and usage, render reading-friendly Markdown safely.

Acceptance evidence: Browser can interrupt a slow real fixture and remains consistent after refresh; malformed stream and provider 429 are visibly different from success.

### Work package C — UX regression envelope

Required changes: Add deterministic browser flows for long text/code/math placeholders, slow first token, no tokens, connection errors, mobile touch and keyboard; measure composer latency under a large streaming response.

Acceptance evidence: No lost drafts, no forced auto-scroll while reading older content, no duplicate output on event replay.

## 8. Failure, cancellation, restart and contention semantics

Treat browser network loss as disconnected and attempt bounded replay by cursor; stop is explicit cancellation (not disconnect), retry creates new run. Distinguish streaming, interrupted, failed, cancelled and completed. Preserve partial text in visibly labeled run if backend still has it. On backend restart replay source is SQLite, not ephemeral SSE buffer.

## 9. Compatibility and migration

Consumes Foundation API/Provider event v1/Persistence schema; no independent frontend persistence authority for sent messages. Drafts may use local browser state pending the Persistence M002 contract. Backwards-compatible API errors and event version required.

## 10. Required tests

Frontend component tests: model picker, composer keys, scroll anchor, incremental Markdown, terminal labels, error empty state. Browser E2E: desktop and mobile new conversation/send/stop/reload/reconnect/provider failure, keyboard focus + accessibility scan. Rust end-to-end integration fixture with SQLite and model mock.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run. Run the focused suites as the workspace introduces them, then the broad gate; document environment exceptions.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
# run required browser E2E on bundled Rust service
```

## 12. Documentation updates

architecture/chat-flow.md, keyboard shortcuts, frontend accessibility decisions, screenshot/test evidence and updated registry.

## 13. Acceptance criteria

A fresh install plus configured model gives a visually coherent responsive chat; user can compose, send, stop, open history, reload mid/after response, select a different model and understand errors. Browser E2E demonstrates both desktop/mobile.

## 14. Stop conditions

No inference outcome may be simulated in product UI. If backend run replay unavailable, stop and repair Persistence instead of concealing data loss client-side. Avoid adding chat branching before Chat M002.

## 15. Closure evidence required

Desktop/mobile screenshots, browser E2E transcripts, lifecycle matrix including stop/error/reload, performance observations and exact test commands/results.

## 16. Handoff notes

Polish the high-frequency experience, not settings panels. Screen reader announcements should be summarized rather than firing per token.

When code lands, update the source roadmap, this plan's status, `plans/registry.md`, and create `plans/closure/chat/001-status.md` only after evidence has been gathered. Reassess the repository baseline and guard unrelated owner changes.
