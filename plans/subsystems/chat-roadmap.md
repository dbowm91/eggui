# Chat Experience Roadmap

Status: M001 and M002 closed.
Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, ADR-0001.

## Purpose / owner

Own the everyday browser chat interface and its API-side orchestration of provider runs and persisted messages; not underlying provider transport or SQLite transaction internals.

## Non-regression properties

UI must not mark an interrupted stream complete; stop is idempotent; latency-sensitive rendering uses bounded updates; drafts cannot disappear on navigation; keyboard and mobile use have functional parity for common actions. Markdown and code are sanitized, with copy and keyboard access; changing models does not erase history.

## State / dependencies

M001 is closed against Foundation, Provider and Persistence M001. M002 hard: Chat M001 and Persistence M001; interface: Provider capability flags for reasoning/attachments.

## Milestones

- **M001 — Streaming chat surface and usable conversation navigation** (capability; closed). Responsive navigation, composer, model picker, run lifecycle and durable replay. See `plans/closure/chat/001-status.md`.
- **M002 — Rich messages, edits, regeneration and branch navigation** (capability; closed). Safe GFM/code/math, typed reasoning display, immutable prompt edits and answer regeneration, persistent alternatives, selected-branch context, draft protection and accessible interactions. See `plans/closure/chat/002-status.md`.

## User-visible exit / risks

Browser-driven QA must include desktop and mobile, empty/loading/error/long-message states, keyboard navigation and interruptions. Heavy messages should not degrade typing latency; avoid DOM churn for token-by-token updates. Optional model comparison is future work.
