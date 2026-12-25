# 2026-12-24 Rust bug audit

- **Date:** 2026-12-24
- **Baseline:** `84a4e9961949e8c39dfb34bc8876f4d3abd389ab` (`feat/auto-20261224-ac618ae5`)
- **Scope:** Read-only correctness review of production Rust in `eggui-server`, `eggui-store`, `eggui-integrations`, `eggui-core`, `eggui-control`, and `eggui-bench`; test-only code excluded. Review emphasis was authentication and account boundaries, scheduling/queues, persistence and attachments, provider transport, and shared API contracts.
- **Result:** One concrete defect confirmed. Other reviewed paths did not yield additional high-confidence findings; no target count was forced.

## Findings

| ID | Severity | Finding and current evidence | Impact |
|---|---|---|---|
| RUST-01 | Medium | **Eggsearch's RPC response ceiling is checked after the entire body is buffered.** `MAX_RPC_BYTES` is 2 MiB (`crates/eggui-integrations/src/eggsearch.rs:12`), but `post_rpc` first calls `response.bytes().await` and only then compares `bytes.len()` with the ceiling (`crates/eggui-integrations/src/eggsearch.rs:927-929`). The accepted body is subsequently copied with `bytes.to_vec()` (`crates/eggui-integrations/src/eggsearch.rs:931`). | A loopback MCP endpoint that returns a very large body can drive unbounded response buffering before the intended refusal, potentially exhausting EggUI memory. The declared cap therefore does not bound peak memory. Enforce the limit while consuming response chunks and stop before accumulating beyond it. |

## Checked and found clean

- Server authentication/authorization and session caches; account registry/runtime and path-isolation paths; route permission matching.
- Due-work scheduling, recurrence calculation, work-queue claim/lease paths, and the scheduled-task recovery/start/finalization paths inspected in this pass.
- Attachment upload/staging, object-store and blob backends, deletion/reference handling, Library and remote-asset paths.
- Provider catalog validation and secret redaction; OpenAI-compatible request validation, retry and stream handling; SSE framing. The Eggsearch RPC buffering defect above is the exception.
- Shared client DTO/schema and metrics code, plus the inspected SQLite/PostgreSQL control-store contract paths.

Existing research and closure records were checked before reporting. RUST-01 was not found as a documented issue. This is a static audit finding; no source file was changed.

## Validation

- Confirmed the baseline with `git rev-parse HEAD`; `git status --short` was empty before creating this report.
- Re-read the current Eggsearch `post_rpc` implementation and searched the existing research notes for the response-cap issue.
- No tests were run; the parent session is running the test suite as requested.