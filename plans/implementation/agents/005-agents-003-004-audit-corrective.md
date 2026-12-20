# Agents 005 — Agents 003/004 audit corrective pass

Status: **closed** (evidence recorded 2026-12-18).
Corrective pass for [Agents 003](003-autonomous-memory-write-path-and-learning-loop.md)
and [Agents 004](004-long-horizon-continuity-and-wake-resilience.md). The
originals remain closed for WP1–WP4 and the delivered wake/question work;
this plan fixed defects found by the 2026-12-18 review. Closure record:
[005-status](../../closure/agents/005-status.md).

Repository baseline: commit `8fd8325` with the uncommitted memory and agents
tree, schema 52 at audit open (Memory M016 later adds migration 0053, schema 53). No new migration is required by Agents 005; the existing migration 0051
tool-evidence table and migration 0052 wake/question/span columns support
the fixes. `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off.

Source roadmap: [autonomy-roadmap](../../subsystems/autonomy-roadmap.md).
Applicable ADRs: [ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md),
[ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md)
and [ADR-0029](../../adrs/ADR-0029-local-frontend-client-contract.md).
Process: [planning process](../../003-planning-process.md) §2 and §5.

Primary class: correctness and evidence-integrity corrective with no new
auto-apply authority or schema change.

## 1. Objective

Make the delivered Agents 003/004 behavior match its plans:

- classify real provider/transport/5xx failures as transient and permanent
  missing-connection failures as terminal, and make retries respect the
  bot's daily wake cap;
- record tool-result evidence only for successful tool results, never for
  disabled, refused, failed, cancelled or duplicate results;
- make bulk apply and the proposals panel agree about protected proposals;
- keep compaction span extraction markers truthful as jobs complete or fail;
- show the owner when an answered durable question scheduled no wake.

Agents 003 WP5 auto-apply remains deferred and is not implemented by this
plan.

## 2. Readiness and dependencies

HARD: none open. Agents 003/004 are delivered; this plan edits their files.
INTERFACE: store `continuity.rs`, `lib.rs`, `proposal_batch.rs`,
`agent_grants.rs`; server `main.rs`, `bots/{mod,wakes,compaction}.rs`,
`agents.rs`; web `app-state.svelte.ts`, `QuestionCard.svelte`,
`BotMemoryProposals.svelte` and API types. Memory M016 changes shared
memory scope/cold helpers but does not change these contracts.
SOFT: [Memory M017](../memory/017-m015-evaluation-integrity-corrective.md)
does not evaluate these agents issues.

## 3. Inspected evidence and why the original tests missed it

- **Retry classifier misses real provider codes.** `is_transient_wake_failure`
  matches exact codes `timeout`, `rate_limit`, `transport`,
  `provider_failed`, `connection_not_found` and message substrings
  (`crates/eggui-store/src/continuity.rs:63,100-116`). Provider failures
  report `provider_timeout`, `provider_rate_limited`,
  `provider_unreachable` and `provider_error`
  (`crates/eggui-integrations/src/openai.rs:162-172`); only timeout and rate
  limiting accidentally match message text. Transport ("EggUI could not
  connect to the provider.") and HTTP 503 ("The provider returned HTTP
  503.") match neither list, so the wake settles failed without a retry
  (`crates/eggui-store/src/lib.rs:7542-7565`). Conversely a deleted
  provider connection is recorded as `connection_not_found`
  (`crates/eggui-server/src/bots/wakes.rs:600-605`), is classified
  transient, and is retried four times. The original tests used synthetic
  codes rather than the actual provider error codes.
- **Retry bypasses the daily wake cap.** `enqueue_bot_wake` checks
  `created_today >= wake_cap_per_day` (`crates/eggui-store/src/lib.rs:6862-6871`),
  but the retry insert in `finish_bot_wake` checks only bot state, model
  binding and token budget, not the wake cap (`lib.rs:7542-7565`). A
  transient failure at an owner-set cap of 1 creates a second wake.
- **Evidence is attached to failed/refused/cancelled tool results.**
  `attach_run_tool_evidence` checks memory policy, persistent agent and a
  non-empty excerpt, then records every tool message
  (`crates/eggui-server/src/main.rs:13877-13920`). It is called after
  ordinary tool batches and on cancellation returns
  (`main.rs:12499,12673,12687,13063,13394,13438,13539,13779,13808`), with
  no success flag. A `tool_disabled` refusal, an error payload or a
  cancelled call can be quoted as "tool evidence". Agents 003 §5.2 and §7
  explicitly say to skip failures. The tool result shape carries no success
  metadata, and the original tests did not cover failure/refusal/cancel
  paths.
- **Bulk apply is a dead end for protected proposals.**
  The store preflight rejects a `requires_owner` proposal unless
  `confirm_protected` is true
  (`crates/eggui-store/src/proposal_batch.rs:148`), but the bulk route
  hard-codes `false` (`crates/eggui-server/src/bots/mod.rs:1218`) and
  the bulk API body sends only `{ids}` (`web/src/lib/api.ts:788`). The
  proposals panel makes every pending, unexpired proposal selectable,
  including protected ones (`BotMemoryProposals.svelte:21`), while only
  the single-item action offers the protected confirmation
  (`BotMemoryProposals.svelte:121`). Selecting a protected proposal makes
  the whole batch 409. The single-item test covered the confirmation; the
  bulk tests used unprotected fixtures only.
- **Compaction span extraction markers never leave `queued`.**
  Migration 0052 defines `queued`, `done`, `failed` and `unextractable`
  (`crates/eggui-store/migrations/0052_wake_continuity.sql:24-36`).
  `apply_compaction_summary` inserts `queued` or `unextractable`
  (`crates/eggui-store/src/lib.rs:8410-8420`), and the retry sweep resets
  failed/unextractable to `queued`
  (`crates/eggui-store/src/continuity.rs:467-485`). No code updates a span
  to `done` or `failed` when its `memory_job` completes or fails. A
  failed job leaves a permanent `queued` marker; the sweep selects only
  `failed`/`unextractable`, so it never retries. The span tests covered
  creation and idempotence, not job completion/failure synchronization.
- **No-wake answers look identical to successful wakes.**
  The server returns optional `wake_scheduled`
  (`crates/eggui-server/src/main.rs:17085`) so the owner can see when an
  inactive/paused bot stored an answer without scheduling a wake (Agents 004
  §5.3). `answerQuestion` in `web/src/lib/app-state.svelte.ts:4022-4030`
  ignores the response, and `question-card.test.ts:111` explicitly asserts
  that optional `wake_scheduled` metadata is ignored. The browser test
  therefore encoded the missing owner notice instead of catching it.

## 4. Invariants and non-goals

Invariants:

- One open wake per bot remains authoritative; retries are bounded to four,
  use the defined 60 s / 5 min / 30 min / 2 h backoff, preserve the
  `retry_of` link and attempt count, and never create a second open wake.
- A retry is created only for a transient provider/transport/timeout/
  rate-limit/service failure. Cancelled, paused, retired, budget-paused,
  no-model, auth, policy, invalid-request and missing-connection failures are
  never retried. An inactive, paused, over-budget or model-less bot at
  schedule or claim time is not retried.
- The retry insert respects the owner's daily wake cap; a cap-exhausted bot
  keeps the failed wake and schedules no additional wake.
- Tool-result evidence is stored only for a successful result from the
  same agent, current run, persistent policy and memory-enabled tool set.
  Failed, refused, disabled, invalid and cancelled results never receive an
  evidence id or a stored excerpt.
- Bulk apply/reject remain one immediate transaction; any stale, foreign,
  expired, resolved or conflicting item rolls back the whole batch with
  per-item errors. A protected proposal requires explicit owner confirmation
  before apply; reject remains content-free.
- Compaction span markers are truthful: a span is `queued` while its job is
  pending/running, `done` only after successful extraction, `failed` after
  a failed extraction, and `unextractable` only when no job can be
  enqueued. A failed/unextractable span remains eligible for the bounded
  sweep.
- Agents 003 WP5 auto-apply, bulk promote, auto-answering and protected
  target auto-apply remain unimplemented. No new ADR is created by this
  corrective pass.
- Scope, privacy, owner-only routes, freeze-on-quarantine and
  `MEMORY_RETRIEVAL_VERSION = 4` remain unchanged.

Non-goals:

- Adding auto-apply, a new capability grant, a new wake trigger or a new
  question route.
- Changing the retry backoff, max retries, wake concurrency range or
  fairness order.
- Changing budget accounting, model binding, owner-only permissions or
  export format 10.
- Moving proposals, questions, evidence or spans into exports or model
  context.
- Rewriting Agents 003/004 closure history; only corrected evidence is
  appended.

## 5. Expected changes

### 5.1 Retry classification and daily cap

- Replace the ad-hoc wake code list with one shared provider-failure
  classification: treat `provider_timeout`, `provider_rate_limited` and
  `provider_unreachable` as transient; treat `provider_error` as
  transient only when it represents HTTP 5xx (use the typed
  `ProviderError::Upstream { status }` or a recorded retryable flag, not a
  message substring alone). Treat `provider_unauthorized`,
  `provider_forbidden`, `provider_response_too_large`,
  `provider_malformed_response`, `invalid_connection`, `missing_secret`
  and `connection_not_found` as terminal. Preserve explicit terminal
  policy/cancel/auth/budget/model precedence.
- Ensure the wake runner passes a structured retryable failure/status to
  the store rather than only a free-form error string. Keep a stable
  `error_code` in the DTO; do not retry a permanent missing connection.
- Pass the owner-local day bounds into the wake-settlement path (or compute
  them before the transaction). In `finish_bot_wake`, before inserting a
  retry, read `wake_cap_per_day` and today's created count with the same
  rule as `enqueue_bot_wake` and skip the retry when the cap is reached.
  Keep the failed wake settled and record the cap as the reason no retry was
  scheduled.
- Tests: transport, timeout, rate limit and HTTP 503 each schedule exactly
  one retry at attempt 1; 401/403/400/malformed/connection-not-found never
  retry; cap=1 with a transient failure leaves one wake and no retry;
  active but over-budget and inactive bots do not retry; one open wake is
  preserved.

### 5.2 Tool-result evidence only on success

- Carry an explicit success flag from tool dispatch to
  `attach_run_tool_evidence`. Prefer a small per-call outcome map keyed by
  call id (success, refusal, failure, cancelled) populated by the tool loop;
  do not infer success from the message text.
- Record evidence only for successful handler results. Skip
  `tool_disabled`/`tool_unavailable` blocks, JSON error results, provider
  tool errors, refused capability calls, invalid-argument results and
  cancelled calls. Do not call `attach_run_tool_evidence` on a cancellation
  return path for an unfinished call; if a previously completed successful
  message is already in `out`, it may retain its earlier evidence id.
- Keep the existing 32-row / 48 KiB per-run budget and 4 KiB redacted
  excerpt. When the same call id is seen again, reuse the stored id only if
  the redacted excerpt is identical; if the text differs, do not attach the
  first id to the new text.
- Keep the model-visible result unchanged except for one `[evidence id=...]`
  line appended only to a successful result. Failure/refusal payloads must
  not acquire an evidence line.
- Tests: successful result stores one row and appends one id; disabled,
  error, refused and cancelled results store zero rows; duplicate identical
  call does not create a second row; same call id with different text does
  not reuse the first id; the row/byte cap still holds; a quote from an
  error payload is refused by `memory_remember`.

### 5.3 Bulk proposals and protected confirmation

- Make bulk apply agree with the proposals panel. Choose one policy and
  implement it consistently: recommended is to allow protected proposals in
  a bulk apply only after an explicit count-bearing confirmation. Add an
  optional `confirm_protected` boolean to the bulk request body; default
  false. The route passes the client value to
  `bulk_apply_memory_proposals` instead of hard-coding `false`.
- In `BotMemoryProposals.svelte`, when the selection contains
  `requires_owner` proposals, the confirmation must name the protected
  count and require the owner's explicit confirmation before sending
  `confirm_protected: true`. Without that confirmation, do not send the
  protected ids; either exclude them from selection or show the required
  confirmation. A batch must never reach a guaranteed 409 because the panel
  offered a protected row without a way to confirm it.
- If the smaller policy is chosen instead, exclude `requires_owner`
  proposals from bulk selection and keep protected proposals single-apply
  only; document that choice and keep the panel and API consistent.
- Keep bulk reject unchanged for protected proposals (reject changes no
  content) and keep the single-item protected confirmation.
- Tests: server accepts `confirm_protected`; false returns per-item
  `needs_confirmation` with no partial apply; true applies the whole batch
  atomically; mixed protected/unprotected respects confirmation; foreign,
  expired or stale items still roll back; browser test selects a protected
  proposal and completes the confirmation path with no dead end.

### 5.4 Truthful extraction-span markers

- Update `memory_compaction_spans.extraction_state` when the linked
  `memory_jobs` row changes. In the same immediate transaction that marks
  the job `done` or `failed`, update the span selected by
  `extraction_job_id` to `done` or `failed`. Keep `queued` while the
  job is queued/running; keep `unextractable` only for the enqueue-failure
  case; never mark a span done because a row was inserted.
- When a span is retried by the bounded sweep, set the span back to
  `queued` only after a new job is enqueued; if the job cannot be
  enqueued, leave `unextractable` and record the attempt bound. Do not
  update a span that already reached a terminal state for a different job.
- Tests: successful job completion moves queued -> done; failed job moves
  queued -> failed; a failed span is selected by the sweep; an unextractable
  span with no model is not marked done; a retry enqueues no more than the
  fixed attempt cap; no span is ever deleted.

### 5.5 Owner visibility when no wake was scheduled

- Make `answerQuestion` return the `QuestionAnswerResult` (including
  optional `wake_scheduled`) through `app-state.svelte.ts` instead of
  discarding it. Keep answer errors as errors.
- In the existing `QuestionCard.svelte`, after a successful durable answer
  with `wake_scheduled === false`, show an accessible non-error notice
  stating that the answer was saved and no wake was scheduled because the
  bot is paused, retired or unavailable. If `wake_scheduled` is true or
  absent (ordinary chat/old server), do not show the notice. Do not turn the
  saved answer into a failure.
- Update the old test that asserts `wake_scheduled` is ignored. Add tests
  for true, false and undefined, and a browser/keyboard check that the
  notice is announced and the card still clears.

## 6. Ordered work packages

- **WP1 — Retry classification and cap.** Add the shared provider-failure
  classification, pass structured failure metadata and owner-local day
  bounds to settlement, enforce the cap before retry insertion, and test
  actual provider codes and cap=1.
- **WP2 — Evidence success boundary.** Add per-call success/refusal/failure/
  cancel outcomes, record only successful results, stop recording on
  cancellation paths, dedupe only identical excerpts and test quote refusal
  from an error payload.
- **WP3 — Bulk protected proposals.** Add `confirm_protected` to the API and
  route, make the panel confirmation count-aware, or exclude protected rows
  with an explicit alternative; test atomic apply and the browser flow.
- **WP4 — Span marker synchronization.** Update span state in the job
  completion/failure transaction, keep the sweep truthful and test done/
  failed/unextractable/retry bounds.
- **WP5 — No-wake owner notice.** Return and consume `wake_scheduled` in
  app state, render the accessible notice in `QuestionCard.svelte`, and
  replace the ignoring test with true/false/undefined coverage.
- **WP6 — Validation and closure.** Run the focused store/server/web tests
  and broad gates, update Agents 003/004 closure records, and confirm WP5
  auto-apply remains absent and ADR-gated.

## 7. Crash, cancel, error and concurrency semantics

- Wake settlement and retry insertion remain one immediate transaction; a
  crash leaves either the failed wake with a retry or the failed wake with
  no retry, never a partial row. The one-open-wake index remains the final
  guard; two concurrent settlements cannot create two retries.
- The retry cap check uses the same day-bound and count rules as enqueue; a
  retry created near local midnight is counted in the day its
  `created_at_ms` falls in.
- A tool process cancelled before completion records no evidence for the
  unfinished call. A successful result already recorded keeps its evidence
  if a later call in the same batch cancels.
- Bulk proposal apply and reject use immediate transactions; a protected
  confirmation is sent with the request, not stored as a pending approval.
  Concurrent single and bulk applies still resolve through the existing
  pending-state check and partial unique guards.
- Job completion/failure and span state update are atomic; a crash leaves
  the job state and span marker consistent. The sweep is bounded and
  idempotent.
- Answer storage remains committed even when no wake is scheduled; the
  notice is informational and never rolls back the answer.

## 8. Migration and compatibility

No migration is required: migration 0051 has `run_tool_evidence` and
migration 0052 has `bot_wakes.retry_of/attempt`, `bot_questions` and
`memory_compaction_spans`. The bulk request gains an optional
`confirm_protected` field; old clients that omit it keep the safe false
behavior. The question answer already has optional `wake_scheduled`; the
web client learns to display it. Export format 10 remains unchanged and
omits evidence, questions, spans and proposals. `SCHEMA_VERSION` stays unchanged by Agents 005 (`52` at audit open, `53` after
Memory M016's additive covering-index migration) and
`MEMORY_RETRIEVAL_VERSION = 4` stays unchanged.

## 9. Focused and broad verification

Focused tests:

- Store: provider transport/timeout/rate-limit/5xx retry; permanent-code
  no-retry; cap enforcement; one open wake; span queued/done/failed/
  unextractable transitions and bounded sweep; protected bulk apply with
  confirm false/true and atomic rollback.
- Server: actual provider error codes reach the wake classifier; evidence
  only for successful results (disabled/error/refused/cancelled/duplicate
  cases); bulk route parses `confirm_protected`; answer route returns
  `wake_scheduled`.
- Web: protected bulk confirmation no dead end; `QuestionCard` notice for
  `wake_scheduled === false` and no notice for true/undefined; keyboard
  and accessible announcement.

Commands to run (record actual output):

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
cargo test -p eggui-store --locked
cargo test -p eggui-server --locked memory_remember -- --nocapture
cargo test -p eggui-server --locked ask_question -- --nocapture
npm exec --yes --package=node@22 -- npm --prefix web run check
npm exec --yes --package=node@22 -- npm --prefix web run test
npm exec --yes --package=node@22 -- npm --prefix web run build
cd web && ./node_modules/.bin/playwright test \
  e2e/agents-003-memory-proposals.spec.ts \
  e2e/agents-004-durable-questions.spec.ts
```

## 10. Acceptance criteria

1. Actual provider transport, timeout, rate-limit and HTTP 5xx failures
   retry at most four times with the defined backoff and attempt link;
   auth, policy, malformed, invalid, budget, paused, retired, no-model and
   missing-connection failures never retry.
2. A retry cannot exceed the bot's daily wake cap; one open wake remains
   true and fairness is unchanged.
3. Only successful tool results receive evidence ids; failed, refused,
   disabled, cancelled and duplicate/different-text calls do not; the
   32-row/48 KiB cap and verbatim quote binding still hold.
4. Bulk apply and the proposals panel agree on protected proposals; a
   protected batch is applied only after an explicit count-bearing
   confirmation and never fails by construction; reject stays content-free
   and atomic.
5. A compaction span's extraction marker is truthful after job completion
   or failure; failed/unextractable spans are retried within the bound; no
   span is deleted or falsely marked done.
6. An answered durable question with no scheduled wake shows the owner an
   accessible notice while keeping the answer stored; successful and
   ordinary chat answers are unchanged.
7. No new migration, no schema change, no export change, no retrieval
   version/default change and no Agents 003 WP5 auto-apply code exist.
8. Focused and broad checks pass, and Agents 003/004 closure records carry
   the corrected evidence.

## 11. Stop conditions

Stop for: a retry of a permanent failure or a retry above the daily cap; a
second open wake; evidence stored for a failed/refused/cancelled tool result;
a bulk protected proposal silently applied or still guaranteed to 409 from
the UI; a span marked done without a successful extraction; a missing-owner
notice that appears as an error or rolls back the answer; a new migration,
capability grant, export field or WP5 auto-apply path; or a test claimed as
passing without being run.

## 12. Closure and handoff

Write `plans/closure/agents/005-status.md` with the requirements-to-evidence
matrix, exact commands/results, provider-code cases, cap tests, evidence
success/failure tests, bulk/browser evidence and span/worker evidence.
Update `plans/closure/agents/003-status.md`,
`plans/closure/agents/004-status.md`, the autonomy roadmap and
`plans/registry.md`. WP5 auto-apply remains deferred until a new ADR
defines eligibility, caps, audit, reversal and kill switch; no code or
setting for it is added here.
