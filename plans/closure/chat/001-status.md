# Chat M001 Closure — Streaming chat surface and conversation navigation

Status: **closed**

## Implementation revision and dependencies

Implementation is in the uncommitted worktree based on repository HEAD `fc5e5a9627e8ee591f0709adc93d44ec7c62b302`; no commit was created. Foundation, Provider and Persistence M001 are closed. Chat consumes the frozen event contract, durable run IDs, model backend and SQLite APIs without making browser state a second history authority.

## Requirements and browser evidence

| Requirement | Evidence |
|---|---|
| New chat, history navigation, rename and empty state | `/api/v1/conversations` browser API coverage; native UI controls and keyboard activation of Chat/New conversation; detail loads the selected branch chain |
| Model choice and provider failure state | E2E adds a mock connection, discovers/selects models, and confirms the distinct rate-limit error |
| Incremental stream display, stop and retry | Playwright consumes streamed mock text, stops a slow active stream, observes upstream disconnect, and retries a failed run under a new run ID without duplicating the user message |
| Reload and replay | E2E reloads during generation, reopens the same conversation, restores the saved partial output and model identity, then stops the original run |
| Draft persistence and keyboard basics | A draft survives page reload; Enter submits; Shift+Enter remains available for a newline; stop leaves the composer usable |
| Rendering safety and copy | User-supplied HTML remains text (no injected `img` element); escaped Markdown subset renders; assistant message has a Copy control |
| Responsiveness | Desktop and 390 px browser captures are `screenshots/desktop.png` and `screenshots/mobile.png`; mobile test checks no horizontal overflow and the composer remains reachable |
| Long-stream typing behavior | Fixture streams 80 × 1,000-character deltas. The test fills the composer while the stream is active and asserts the fill completes in under 1,000 ms; the draft remains after completion |
| Bounded rendering and screen-reader behavior | Output deltas are coalesced to animation frames; the live region announces only run status, not each token |

The browser fixture is an OpenAI-compatible local server and does not simulate successful responses in the product UI. Server integration tests separately prove run admission, SQLite commit, provider event persistence and SSE replay.

## Verification

The complete gate passed:

```text
rtk cargo fmt --all                                      passed
rtk cargo test --workspace --all-features                26 passed
rtk cargo clippy --workspace --all-targets --all-features -- -D warnings   passed
rtk npm --prefix web run check                            passed, 0 diagnostics
rtk npm --prefix web run test                             3 passed
rtk npm --prefix web run build                            passed
rtk npm --prefix web run test:e2e                         7 Chromium tests passed
```

## Compatibility limits and known risks

The chat renderer supports a deliberately small Markdown subset (emphasis and code); raw HTML and links are escaped/omitted, and math is displayed as source text. Drafts are local browser storage and are not synchronized. Search, organization, branching/edit alternatives, attachments and export/import remain separate milestones. The long-stream test uses an 80 KiB response and a 1-second typing threshold; this is a regression check, not a general browser performance benchmark.

## Recommendation and handoff

**Closed.** The Phase 1 chat path is operational with durable history, reconnect, stop and retry. Promote Chat M002 and Persistence M002; Chat M002 owns rich content and branch interaction, while Persistence M002 owns search and portability.
