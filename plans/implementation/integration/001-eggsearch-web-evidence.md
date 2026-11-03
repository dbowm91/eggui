# Integration Milestone 001 — Optional Eggsearch web evidence and citations

Status: closed

Repository baseline: `fc5e5a9627e8ee591f0709adc93d44ec7c62b302` (uncommitted runtime; Foundation, Provider, Persistence M001/M002, Chat M001/M002 and Attachments M001 closed).

Source roadmap: `plans/subsystems/integration-roadmap.md`

Long-term requirements: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, governance `plans/003-planning-process.md`.

Applicable ADRs: `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`.

Primary class: capability

## 1. Objective

Offer an explicit per-conversation web-search action that retrieves bounded, citable external evidence through Eggsearch and includes appropriately marked source material in a generation, without making ordinary chat dependent on search.

## 2. Readiness and dependencies

HARD: Chat M001 and Provider M001 are closed. Persistence M001 has stable run and event APIs; Attachment M001 leaves a clear boundary between untrusted external evidence and local files. Eggsearch remains optional and absent by default.

## 3. Current implementation evidence

Eggsearch 0.4.3 exposes `web_search`/`web_fetch` over MCP Streamable HTTP. The adapter negotiates MCP 2025-03-26, validates tool capability, restricts its configured endpoint to loopback HTTP, and delegates source retrieval to Eggsearch's guarded fetcher. A real loopback smoke confirmed search and fetch against the installed Eggsearch binary.

## 4. Invariants that must not regress

No search unless user requested or explicitly enabled in that chat; never present model-generated URL as verified citation; provenance retained, source text untrusted; bounded result count/text/URL size and context; offline/timeout failures do not block standalone chat; no executing model-suggested arbitrary tools.

## 5. Scope

IN: optional Eggsearch connection configuration, health check, search/fetch UX, citations sidebar/inline references, persisted evidence association, safe context packaging, targeted tests. OUT: autonomous agent tool loops, generic MCP tools, whole-web crawling, vector RAG, local document indexing.

## 6. Required production changes

Implement SearchBackend trait with MCP client adapter initially (Streamable HTTP loopback or configured endpoint), optional native Eggsearch SDK behind feature after size/perf check. Add /api/v1/search style bounded operation, per-chat search request state and evidence refs. Normalize source cards with title/URL/content snapshot hash/timestamp/ID; model context includes trust-marked excerpts, not instructions; citation rendering references only stored evidence IDs, and unverified model citations are marked plain text. Separate source acquisition failures from model response failures.

## 7. Ordered work packages

### Work package A — optional adapter

Required changes: Implement explicit Eggsearch MCP connection and version/capability check, timeouts and bounded result transformation. No startup dependency.

Acceptance evidence: App works unchanged without Eggsearch; configured search produces typed, bounded cards, with per-source failure warnings.

### Work package B — evidence in chat

Required changes: UI search action and source preview, context insertion with provenance, citation parser/resolver bound to recorded evidence IDs, persisted run evidence references.

Acceptance evidence: A response referencing a fetched source displays clickable source card; nonexistent source ID cannot acquire a fabricated verified badge.

### Work package C — hostile-content qualification

Required changes: Test prompt-injection strings in fetched pages, SSRF denial through Eggsearch, malformed/oversize URLs and no-search/offline behavior.

Acceptance evidence: Model output does not gain tool privilege from page text; source text cannot be interpreted as a system role by application code.

## 8. Failure, cancellation, restart and contention semantics

Search failure after some sources returns partial evidence with error state, not total chat outage. Interrupted generation retains source refs for provenance. If Eggsearch is disabled or unreachable the user receives a clear optional-feature error, not model dispatch failure. URL redirects handled only by Eggsearch's guarded fetcher.

## 9. Compatibility and migration

Add optional evidence tables via versioned migration; older runs need no citations. Explicitly label citation support from a specific backend version; do not retrofit previously generated model URLs as verified.

## 10. Required tests

Mock MCP protocol compatibility, timeout/disconnect, SSRF denial, prompt-injection content handling, malformed sources, provenance persistence/reload, source citation ID mismatch, browser search/offline/no-provider cases.

## 11. Required verification commands

These are **planned commands**, not tests claimed to have run. Run the focused suites as the workspace introduces them, then the broad gate; document environment exceptions.

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets -- --test-threads=1
npm --prefix web run check
npm --prefix web run test
# Eggsearch optional loopback integration and browser citation E2E
```

## 12. Documentation updates

architecture/search-integration.md, explicit model context trust boundary, optional configuration, provider/Eggsearch failure behaviors, registry.

## 13. Acceptance criteria

Without Eggsearch app is normal chat. With Eggsearch owner searches, sees sources, generates an answer with linked trustworthy source references, and can revisit citations after restart.

## 14. Stop conditions

No generic model-triggered tool calls until separate permissions architecture; no raw URL fetch through Eggfetch on behalf of user content; no fabricated citations.

## 15. Closure evidence required

Negative security tests, fixture source-to-citation trace, failed/offline behavior, browser evidence and exact commands.

## 16. Handoff notes

Embedded Rust SDK is a possible follow-up optimization, not a condition for user-facing M001 closure.

When code lands, update the source roadmap, this plan's status, `plans/registry.md`, and create `plans/closure/integration/001-status.md` only after evidence has been gathered. Reassess the repository baseline and guard unrelated owner changes.

Closure evidence: `plans/closure/integration/001-status.md`.
