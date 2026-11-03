# Chat Experience Roadmap

Status: proposed; first chat implementation blocked on Foundation/Provider/Persistence M001.
Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, ADR-0001.

## Purpose / owner

Own the everyday browser chat interface and its API-side orchestration of provider runs and persisted messages; not underlying provider transport or SQLite transaction internals.

## Non-regression properties

UI must not mark an interrupted stream complete; stop is idempotent; latency-sensitive rendering uses bounded updates; drafts cannot disappear on navigation; keyboard and mobile use have functional parity for common actions. Markdown and code are sanitized, with copy and keyboard access; changing models does not erase history.

## State / dependencies

No implementation. M001 hard: Foundation M001, Provider M001, Persistence M001. M002 hard: Chat M001 and Persistence M001; interface: Provider capability flags for reasoning/attachments.

## Milestones

- **M001 — Streaming chat surface and usable conversation navigation** (capability). Responsive sidebar, composer, model picker, send/stop, in-flight/terminal state and failure UI, streamed assistant output, history view and keyboard basics.
- **M002 — Rich messages, edits, regeneration and branch navigation** (capability). Markdown/code/math, copy, reasoning display when supported, edit prior message and regenerate into persistent alternatives, continue, draft protection and accessible interactions.

## User-visible exit / risks

Browser-driven QA must include desktop and mobile, empty/loading/error/long-message states, keyboard navigation and interruptions. Heavy messages should not degrade typing latency; avoid DOM churn for token-by-token updates. Optional model comparison is future work.
