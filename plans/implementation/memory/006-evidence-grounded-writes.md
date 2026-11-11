# Memory M006 — Evidence-grounded writes and provenance integrity

Status: **closed** — see `plans/closure/memory/006-status.md`. Schema 16, `MEMORY_RETRIEVAL_VERSION = 4` after the M007 corrective pass.
Primary class: data integrity and privacy invariant.
Refs: ADR-0008, `plans/subsystems/memory-roadmap.md`, `plans/implementation/memory/002-automatic-memory-and-project-policy.md`, `plans/implementation/memory/005-retrieval-ranking-and-budget.md`, `architecture/memory.md`, `plans/000-long-term-specification.md` §13.

## 1. Repository baseline

This plan starts from the closed Memory M005 result. At plan time the expected baseline is:

- schema version 15 (M005 adds no migration);
- `MEMORY_RETRIEVAL_VERSION = 2` with a `MemoryWeights` struct containing a reserved `evidence_role` term;
- automatic extraction via `crates/eggui-server/src/memory_worker.rs`, versioned `m002-v1`, exact-hash dedupe, ADD-only supersession;
- `memories.source_excerpt` bounded to 512 bytes and already rendered by the manager as "Source excerpt";
- `memory_fts` tokenized with `unicode61` over `title, content, retrieval_keys, entities`.

Record the exact commit and schema version at start. If M005 changed the extraction contract — it should not — revise this plan before coding.

## 2. Objective

Make every automatically stored memory verifiable, and make provenance point at the sentence it actually came from.

The current write path accepts a candidate if it shares any single four-character token with the transcript, and it stores the last 300 characters of the transcript as the "source excerpt" for every candidate in the batch. That is not provenance; it is a plausible-looking string. This milestone replaces the token-overlap check with a verbatim-quote requirement, stores that quote as the excerpt, attributes it to an owner or assistant turn, stops near-duplicates from accumulating, and widens contradiction detection from "the eight most important existing memories" to the memories actually nearest the conversation. It also closes the gap between `plans/000-long-term-specification.md` §13 and the code: untrusted web/tool content echoed by the assistant must not become owner memory without owner intent.

## 3. Readiness and typed dependencies

- **Hard:** Memory M005 closed.
- **Interface:** `NewMemory`, `MemoryCandidate`, `apply_memory_candidates`, `MemoryWeights::evidence_role`, `MEMORY_KINDS`, `memory_content_hash`, the extraction JSON schema and `EXTRACTION_VERSION`.
- **Soft:** none.
- **Operational:** this plan owns migration 0016. Confirm no other milestone holds an open migration before starting.

## 4. Inspected current-state evidence

- `grounded()` passes when any normalized four-character term from `title + content` appears anywhere in the transcript (`crates/eggui-server/src/memory_worker.rs:197-200`). One shared common word is sufficient.
- `source_excerpt` is computed once per job as the last 300 characters of the transcript (`memory_worker.rs:460-467`) and then attached identically to every candidate in the batch (`:508-513`).
- The extraction prompt asks for title, content, kind, keys, entities, importance, confidence, sensitivity and supersedes; it never asks for evidence (`memory_worker.rs:247-260`).
- Contradiction detection sees exactly eight existing memories ordered pinned, importance, updated (`memory_worker.rs:414-423`; ordering at `crates/eggui-store/src/lib.rs:849`). A low-importance contradicted fact is usually outside that window.
- `apply_memory_candidates` rejects an exact duplicate by lowercase-trimmed title+content hash only (`lib.rs:1906-1913`); paraphrases of the same fact are stored twice.
- Supersession requires the model to name an id from the eight-item window; otherwise both contradictory rows remain `active` and both can be injected.
- `transcript()` includes user and assistant text and has no notion of which turn a candidate came from, nor of whether an assistant turn echoed web or tool content (`memory_worker.rs:156-187`).
- `run_evidence` exists and links runs to web evidence (`0005_web_evidence.sql:14-19`), so run-level taint is derivable; messages carry no run id.
- The specification requires that memory writes not be sourced from untrusted web/tool content without explicit owner intent (`plans/000-long-term-specification.md:25`).

## 5. Invariants

- A stored automatic memory always has a verbatim quote that occurs in the eligible selected-branch text window, and that quote is what the manager shows as its source.
- Manual owner-created memory is exempt from quote requirements; an owner may write whatever they want.
- Project writes remain project-only; global writes remain global-only.
- Supersession still preserves the prior item with a validity end and a link; nothing is overwritten or hard-deleted.
- Owner-edited items are never auto-superseded and never auto-merged.
- Credentials remain refused before storage, and the sensitive-category gate is unchanged.
- Extraction stays asynchronous, bounded and fail-open; a rejected candidate is recorded in job diagnostics, never as a chat failure.
- Assistant-derived memory can never displace owner-stated memory automatically.
- The retrieval block and scope isolation are untouched except for the one reserved scoring term.

## 6. Non-goals

- Embeddings, semantic similarity services, vector stores, graph memory.
- A model-callable memory write tool. The model still cannot save memory.
- A human review queue, pending status, or approval workflow. Items are still auto-stored; Memory M008 owns retrospective consolidation, and owner feedback has no plan yet.
- Changing `MEMORY_BLOCK_BYTES`, the budget segments, or the M005 weight values beyond enabling `evidence_role`.
- Summaries. Conversation and project summaries keep their current generation path; Memory M008 owns drift control.
- Reworking the Memory settings UI beyond displaying the existing excerpt and role badge.
- Multi-language stemming guarantees.

## 7. Storage and protocol changes

### 7.1 Migration 0016

Additive only; no canonical column is dropped or renamed.

- `memories.evidence_role TEXT NOT NULL DEFAULT 'owner' CHECK (evidence_role IN ('owner','assistant','mixed','unknown'))`.
- Backfill: `UPDATE memories SET evidence_role='unknown' WHERE origin='inferred'`. Historical inferred items cannot be re-verified and must not claim owner attribution.
- Recreate `memory_fts` with `tokenize='porter unicode61'`, preserving the column order `memory_id UNINDEXED, title, content, retrieval_keys, entities`. Porter makes both directions match (`deploy` ↔ `deployment`), which M005's query-side prefix only approximated one way.
- Drop and recreate every trigger that writes `memory_fts` (`memories_fts_insert`, `memories_fts_update`, `memories_fts_delete`, `memory_entities_fts_insert`, `memory_entities_fts_delete`) against the new table.
- Rebuild from canonical rows exactly as `rebuild_memory_fts` does, so no memory is lost.
- Add `prefix='5'` **only if** M005's measured latency at 5,000 items requires it; justify with the measurement in the closure record rather than adding it speculatively.
- Export format 7 adds `evidence_role` to portable memory items. Format selection gains the highest precedence: `7` when any memory exists, then the existing `6` for project data, `5` for widget data, and `4`/`3` otherwise (`crates/eggui-store/src/lib.rs:2094-2103`). Import accepts `1..=7` and the range check at `lib.rs:4754` must be widened; formats 1–6 default the field to `unknown` so a pre-M006 export never claims owner attribution it cannot prove. This follows the same rule as format 3 (memory) and format 6 (project identity): a portable memory field change bumps the format.

Porter is English-only. State in the migration comment and the architecture doc that memory content is assumed English; if the owner expects non-English notes, stop before the migration and re-plan with a different normalisation strategy.

### 7.2 Extraction contract

- `EXTRACTION_VERSION` becomes `m006-v1`.
- Every candidate gains a required `quote` field, at most 512 bytes, and the prompt states that it must be copied exactly from the transcript, not paraphrased.
- The prompt adds: if you cannot quote the transcript, do not return the candidate.
- `parse_extraction` keeps `deny_unknown_fields`; a candidate without a quote is dropped, not defaulted.
- The system prompt keeps every existing rule and adds that assistant text is not an owner statement.

### 7.3 Grounding and provenance

- `transcript()` returns ordered segments `{ role, text, tainted }` plus the concatenated text. Taint is per assistant message: map each assistant message to the run whose `parent_message_id` is the nearest preceding user message on the same branch and whose `created_at_ms` is closest before that message; if no run resolves uniquely — for example a regenerated branch — the message is tainted. A message is tainted when its run has `run_evidence` rows or a persisted tool-activity event.
- `grounded()` is replaced by `quote_is_verbatim(quote, transcript_text)`: collapse runs of whitespace on both sides, then require an exact substring match. Minimum 12 bytes and 4 tokens.
- The quote must resolve to a segment; the resolved segment supplies `evidence_role`:
  - owner turn only → `owner`;
  - assistant turn only → `assistant`;
  - both → `mixed`;
  - unresolved → candidate rejected.
- `source_excerpt` is set to the resolved quote, which already fits the 512-byte bound (`lib.rs:888-890`). `source_message_id` is set to the message the quote resolved to, not the through-message.
- Assistant-only candidates in tainted messages are rejected. Assistant-only candidates in clean messages are stored with `evidence_role='assistant'` and `confidence = min(confidence, 0.6)`.
- Manual `POST /api/v1/memories` writes `evidence_role='owner'` and keeps the excerpt optional.

### 7.4 Near-duplicate resolution

At apply time, within the candidate's own scope and folder:

- tokenize `title + content` to lowercased terms of four or more characters, stopword-filtered;
- compute Jaccard similarity against active items of the same `kind`;
- similarity `>= 0.95` → no write (NOOP), recorded in job diagnostics;
- `0.70 <= similarity < 0.95` **and** at least one shared entity → supersede the best match (if it is not user-edited) and insert the new item;
- otherwise → add.

Exact-hash dedupe stays as the first, cheapest check. Merging text in place is explicitly rejected: the audit trail requires a new row plus a validity end on the old one.

### 7.5 Contradiction window

Replace `limit: Some(8)` ordered by importance with a deterministic union, capped at 16, built before the provider call:

1. up to 12 items from `retrieve_memories_with_policy(scope, false, transcript_tail, 12)`;
2. up to 4 pinned/profile items from the same scope;
3. up to 8 most recently updated active items;
4. dedupe by id, stable order, truncate to 16.

This is the set shown to the model with ids for `supersedes`. Items that are pinned or profile are included because owner-pinned facts are the ones most worth contradicting explicitly.

### 7.6 Ranking integration

- Set `MemoryWeights::evidence_role` so owner-stated items gain a fixed bonus (suggested 0.75) and assistant-only items gain nothing.
- Bump `MEMORY_RETRIEVAL_VERSION` to `3` and record it.
- No other weight changes; a weight retune needs its own measurement.

### 7.7 UI

- Show an `Assistant-inferred` badge next to `Owner-edited` for `evidence_role = 'assistant'`, and `Unverified` for `'unknown'`.
- The source-excerpt `<details>` now shows the verbatim quote; keep the existing markup and add a note that it is the exact stored evidence.
- No new page, no new route, no inline styles; colors come from existing badge variants.

## 8. Ordered work packages

### WP1 — Migration and store fields

- Add migration 0016 with the column, backfill, FTS recreation, trigger recreation and rebuild.
- Thread `evidence_role` through `NewMemory`, `MemoryItem`, insert paths, list/get, export and import mapping.
- Migration tests: v15 → v16 preserves every memory, entity, FTS row and supersession link; an import of a format-3/6 export without `evidence_role` defaults correctly.

### WP2 — Extraction contract and verbatim grounding

- Update the prompt and schema to require `quote`; bump the version constant.
- Implement whitespace-normalised substring verification with the minimum length and token floor.
- Resolve the quote to a message and role; reject unresolved candidates; record per-candidate rejection reasons in diagnostics.
- Store the quote in `source_excerpt` and the resolved message in `source_message_id`.

### WP3 — Taint attribution

- Add a bounded store lookup that, for a set of run ids, reports whether each run has `run_evidence` rows or a persisted tool-activity event. Do not scan the whole event journal.
- Build the run/evidence lookup needed for window taint; prefer per-run attribution with the branch-order rule and fall back to window-wide taint when ambiguous.
- Reject assistant-only candidates from tainted messages.
- Cap assistant-only confidence and set `evidence_role` for `mixed`.
- Tests for clean assistant facts, tainted assistant facts and user-stated facts in the same job.

### WP4 — Near-duplicate supersession

- Implement token-set Jaccard with the kind and shared-entity guards.
- Apply NOOP, supersede and add decisions inside the existing immediate transaction.
- Tests for identical content, paraphrase, same-topic different-kind, and owner-edited collisions.

### WP5 — Contradiction window and ranking term

- Implement the 16-item window builder.
- Enable `evidence_role` in `MemoryWeights`; bump the retrieval version.
- Tests proving a contradicted low-importance fact is now visible to the model and superseded correctly.

### WP6 — UI, docs, verification

- Add the role badges and the evidence note.
- Run all gates, capture browser evidence for the badge and excerpt, write the closure record, update the registry and roadmap.

## 9. Crash, cancel, concurrency and failure semantics

- Candidate acceptance, supersession, entity/FTS writes and summary updates remain in the existing per-batch immediate transaction. A crash leaves either the whole batch or none of it.
- A migration failure rolls back; the store does not report schema 16 until the transaction commits.
- Quote verification is pure and cannot fail the job; an unverifiable candidate is dropped and counted.
- Taint attribution that cannot uniquely resolve a run must degrade to `tainted`, never to `owner`.
- If `run_evidence` is missing because the run predates the table, treat the message as clean but keep `evidence_role='assistant'` and the confidence cap; never upgrade it to `owner`.
- A conversation deleted mid-job still settles as today: the transaction fails or the policy re-check skips, and the job is cancelled rather than retried forever.
- A project deleted mid-job still settles as `PROJECT_DELETED`; the new role column does not change that path.
- Two jobs in the same scope can race on near-duplicate detection. The unique-content check and the transaction make the loser a NOOP or a second supersession; the closure record must show the observed outcome.

## 10. Migration and compatibility

- Migration 0016 only; 0001–0015 are not edited.
- Existing memory rows survive; inferred rows become `unknown`, manual rows become `owner`.
- Existing `source_excerpt` values are the old tail strings and cannot be corrected retroactively. The UI must not present pre-0016 excerpts as verified evidence; gate the new wording on `evidence_role != 'unknown'`.
- Export: `MemoryItem` gains `evidence_role` with `#[serde(default)]` and export format becomes 7. Import accepts 1–7; older formats default to `unknown`. The web `foundation` export assertion that currently accepts `[3, 4, 5, 6]` must accept 7.
- Import merge remaps ids as today; `evidence_role` travels with the row.
- FTS recreation changes tokenisation. Stored `content_hash` values are unaffected because they do not use FTS.
- No provider-context or CSP change.

## 11. Focused tests

- `migration_0016_preserves_memories_entities_and_fts`.
- `export_format_7_round_trips_evidence_role`; `format_6_import_defaults_evidence_role_to_unknown`.
- `quote_must_be_verbatim_and_minimum_length`: paraphrase, near-miss, whitespace-variant, too-short and exact cases.
- `unresolved_quote_rejects_candidate`.
- `source_excerpt_equals_the_verified_quote`: every stored candidate's excerpt is a substring of the transcript.
- `source_message_id_is_the_quoted_message`.
- `assistant_only_candidate_in_tainted_window_is_rejected`.
- `assistant_only_candidate_in_clean_window_is_lower_confidence_and_never_supersedes_owner`.
- `mixed_quote_sets_mixed_role`.
- `near_duplicate_paraphrase_supersedes_and_keeps_prior_row`.
- `identical_candidate_is_noop`.
- `owner_edited_item_is_never_merged_or_superseded`.
- `contradiction_window_includes_low_importance_near_item`.
- `contradicted_fact_is_superseded_and_only_current_fact_is_injected`.
- `porter_retrieval_matches_deploy_and_deployment_both_directions`.
- `evidence_role_weight_prefers_owner_at_equal_relevance`.
- Existing worker, store, route and UI tests updated for the new field and prompt version.

## 12. Evaluation

Extend the reviewed extraction fixture rather than replacing it:

- 16 reviewed candidates: 8 grounded correct, 3 paraphrased-but-ungrounded, 2 assistant-tainted, 2 near-duplicates of existing items, 1 credential.
- Assertions: 8 stored; 3 ungrounded rejected; 2 tainted rejected; 2 duplicates resolved as supersede/NOOP rather than added; 1 credential refused; zero fabricated excerpts.
- Re-run the store dedupe and supersession tests and the 33-scenario retrieval corpus to prove no regression.
- Report the over-rejection rate introduced by conservative taint attribution; if it exceeds 25% of assistant-only correct candidates, re-scope taint to per-run evidence rather than window-wide.

Acceptance thresholds:

- 100% of automatically stored items have an excerpt that is a verbatim substring of the eligible transcript;
- 0 stored candidates from tainted assistant text;
- reviewed extraction precision ≥ 0.90 with the new gate;
- 0 new duplicate rows for the paraphrase fixture;
- 0 scope leaks;
- retrieval and prompt-block gates from M005 unchanged.

## 13. Verification commands

```text
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --all-targets --locked -- --test-threads=1
cargo test -p eggui-server --locked memory_worker -- --nocapture
cargo test -p eggui-server --locked memory_eval -- --nocapture
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
cd web && EGGUI_E2E_PORT=4177 npx playwright test --reporter=line
```

Live smoke: run one global chat with a web-search turn and one clean chat; confirm no memory is created from the assistant summary of web content, that a user-stated fact is stored with a matching excerpt, and that the manager shows the verbatim quote and the correct badge.

## 14. Documentation

- Update `architecture/memory.md` with the verbatim-evidence rule, `evidence_role`, near-duplicate resolution and the widened contradiction window.
- Update `architecture/conversation-storage.md` with migration 0016 and the FTS tokenizer change.
- Update `architecture/supported-features.md` and `docs/local-operations.md` diagnostics with rejection reasons.
- Define "evidence quote", "evidence role" and "near-duplicate supersession" in `plans/001-terminology-and-domain-model.md`.
- Note in the README or privacy section that assistant text derived from web search is not captured as owner memory.

## 15. Acceptance

- Every automatic memory can be traced to an exact quoted sentence in the chat that produced it.
- The manager shows that quote, not a generic transcript tail.
- Untrusted web/tool-derived assistant text cannot become owner memory.
- Assistant-derived memory never overwrites or displaces owner-stated memory.
- Paraphrased duplicates supersede instead of accumulating.
- A contradicted fact outside the old eight-item window is now found and superseded.
- Migration preserves all data and old exports import cleanly.
- M005 ranking, M002 scope policy and M001 manual memory remain green.

## 16. Stop conditions

Stop and re-plan if:

- verbatim quoting proves incompatible with the model output contract after two reviewed prompt iterations;
- taint attribution cannot be made deterministic without a message-to-run schema link (that would be a new plan, not a silent schema addition to this one);
- FTS recreation cannot preserve entities or supersession links;
- near-duplicate supersession collides with owner-edited items in practice;
- the evidence field requires an export format bump that the repository is unwilling to take;
- any probe stores a candidate whose excerpt is not a real substring.

## 17. Closure evidence and handoff

Closure record at `plans/closure/memory/006-status.md` must include: implementation commit, schema 16, migration evidence from v15, the reviewed fixture table, taint over-rejection rate, duplicate-resolution outcomes, the final `evidence_role` weight, browser evidence for badge and excerpt, and known limits (including that pre-0016 excerpts remain unverifiable).

On closure, promote Memory M008. M008 depends on `evidence_role`, on near-duplicate detection existing at write time, and on the widened window, because consolidation reuses the same similarity measure. Memory M007 depends only on M005 and may already be in progress.

Memory M004 remains unauthorised until M007's paraphrase slice produces a measured lexical gap.
