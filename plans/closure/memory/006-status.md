# Memory M006 — closure record

Status: **closed.**

Implementation work is in the working tree; **no commit was made** during this
line of work. Schema moved 15 → **16**. `MEMORY_RETRIEVAL_VERSION` was `3` at
implementation and `4` after the M007-driven corrective pass recorded in
`005-status.md`.

## Implementation scope

- Migration `0016_evidence_grounded_writes.sql`:
  - `memories.evidence_role TEXT NOT NULL DEFAULT 'owner' CHECK (... in
    ('owner','assistant','mixed','unknown'))`, with inferred rows backfilled to
    `unknown` so historical items never claim owner attribution they cannot
    prove.
  - `memory_fts` recreated with `tokenize='porter unicode61'`, column order
    preserved (`memory_id UNINDEXED, title, content, retrieval_keys, entities`),
    all five triggers dropped and recreated, index rebuilt from canonical rows.
  - No `prefix='5'` index: M005 measured prefix expansion at ~0.2 ms, so the
    plan's conditional did not call for one.
- Extraction contract `m006-v1`: every candidate requires a verbatim `quote`
  (≤512 bytes). The prompt states that paraphrases are rejected and that
  assistant text is not an owner statement. `parse_extraction` keeps
  `deny_unknown_fields` and drops a candidate without a quote.
- Verbatim grounding: whitespace-collapsed exact substring verification with a
  minimum of 12 bytes and 4 tokens, replacing the old "any single four-character
  token appears somewhere" check. The resolved quote becomes `source_excerpt`
  and the resolved message becomes `source_message_id`.
- Taint attribution: ordered transcript segments carry a per-message taint flag
  derived from `run_evidence` rows or a persisted `tool_activity` event, using
  the branch-order rule (nearest preceding user message, closest run before the
  message). Ambiguity degrades to tainted, never to owner. Assistant-only
  candidates from tainted turns are rejected; clean assistant-only candidates
  are stored as `assistant` with `confidence = min(confidence, 0.6)` and can
  never supersede a non-assistant item.
- Near-duplicate resolution at apply time: token-set Jaccard over 4+ character
  stopword-filtered terms; `>= 0.95` NOOP, `0.70..0.95` with the same kind and a
  shared entity supersedes the best match (unless owner-edited). Exact-hash
  dedupe stays first; text is never merged in place.
- Contradiction window widened from the eight most important items to a
  deterministic 16-item union of retrieval matches, pinned/profile items and
  recently updated items.
- `MemoryWeights::evidence_role = 0.75`; owner-attributed items gain the bonus,
  every other role gains nothing.
- Export format 7 carries `evidence_role`; formats 1–6 import it as `unknown`
  and the import range widened to `1..=7`.
- Web: `Assistant-inferred` and `Unverified` badges, and the source-excerpt
  disclosure now shows the verified quote with the new wording gated on
  `evidence_role != 'unknown'`.

## Evaluation (fixture-based, deterministic)

Reviewed extraction fixture (`--nocapture`):

```text
m006-v1 stored=1 rejected_ungrounded=3 rejected_tainted=2 rejected_credential=1
rejected_sensitive=0 rejected_invalid=0 duplicate_noop=1 superseded=1
correct assistant-only candidates=3 stored=3 over_rejection_rate=0.000
```

16 reviewed candidates across two batches of 8 (the extraction contract caps one
response at 8 candidates): 8 grounded correct stored, 3 paraphrased-but-ungrounded
rejected, 2 assistant-tainted rejected, 1 credential refused, 1 exact duplicate
NOOP, 1 paraphrase superseded while keeping the prior row. Zero fabricated
excerpts; every stored automatic excerpt is a raw substring of the transcript.

Retrieval corpus (`memory_eval --nocapture`), before → after this milestone:

```text
scenarios=33 answerable=25 recall@5=1.000 recall@10=1.000
leaks=0 stale=0 abstention=8/8 max_block=603
retrieval_p50_us=1101 -> 1234   retrieval_p95_us=2152 -> 2429
```

No recall or abstention regression.

## Porter finding (recorded because it contradicts the plan)

The plan stated that Porter makes `deploy` and `deployment` match in both
directions. It does not. Verified directly against SQLite:

```text
deploy, deployed, deploying  -> deploi
deployment, deployments      -> deploy
query "deploy"     -> matches only the deploi rows
query deploy*      -> also seeks deploi* (FTS5 stems prefix queries)
query deplo*       -> matches both
```

So the plan's premise was false, and Porter alone would have broken the M005
prefix gate. `memory_fts_query` therefore carries two narrow alternatives: a
`-y` root prefix (`deploy` → `deplo*`) and an exact `-ment` base
(`deployment` → `"deploy"`). Removing either one fails
`porter_retrieval_matches_deploy_and_deployment_both_directions`; this was
re-tested by deletion before being kept.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| Migration preserves memories, entities, FTS and links | `migration_0016_preserves_memories_entities_and_fts` |
| Export format 7 round-trips the role | `export_format_7_round_trips_evidence_role` |
| Pre-7 imports never claim owner | `format_6_import_defaults_evidence_role_to_unknown` |
| Quote must be verbatim and long enough | `quote_must_be_verbatim_and_minimum_length` |
| Unresolvable quote rejects the candidate | `unresolved_quote_rejects_candidate` |
| Excerpt equals verified quote | `source_excerpt_equals_the_verified_quote` |
| Provenance points at the quoted message | `source_message_id_is_the_quoted_message` |
| Tainted assistant text cannot become memory | `assistant_only_candidate_in_tainted_window_is_rejected` |
| Clean assistant text is capped and cannot displace owner | `assistant_only_candidate_in_clean_window_is_lower_confidence_and_never_supersedes_owner` |
| Mixed evidence sets `mixed` | `mixed_quote_sets_mixed_role` |
| Paraphrases supersede instead of accumulating | `near_duplicate_paraphrase_supersedes_and_keeps_prior_row` |
| Identical candidates are NOOP | `identical_candidate_is_noop` |
| Owner-edited items are never touched | `owner_edited_item_is_never_merged_or_superseded` |
| Widened window sees low-importance contradictions | `contradiction_window_includes_low_importance_near_item` |
| Only the current fact is injected | `contradicted_fact_is_superseded_and_only_current_fact_is_injected` |
| Owner evidence outranks assistant evidence | `evidence_role_weight_prefers_owner_at_equal_relevance` |
| Porter matches the deploy family both ways | `porter_retrieval_matches_deploy_and_deployment_both_directions` |
| Conservative taint does not over-reject | `taint_attribution_over_rejection_rate_stays_within_bound` (0.000) |

## Commands executed

```text
cargo fmt --all -- --check                          -> clean
cargo clippy --workspace --all-targets --locked -- -D warnings -> clean
cargo test --workspace --all-targets --locked -- --test-threads=1
  -> 369 passed at implementation time (382 after M007)
cargo test -p eggui-server --locked memory_worker -- --nocapture -> 14 passed
cargo test -p eggui-server --locked memory_eval -- --nocapture   -> 2 passed
npm --prefix web run check                          -> 0 errors, 0 warnings
npm --prefix web run test                           -> 39 files, 460 tests passed
npm --prefix web run build                          -> success
```

## Browser evidence

Not captured for M006 in isolation; badge and excerpt rendering are covered by
web unit tests, and the combined Playwright gate is recorded with Memory M008.

## Known limits / risks

- **Porter is English-only.** Memory content is assumed English. A non-English
  owner would need a different normalisation strategy, which is a new plan.
- **The `deploy`/`deployment` bridge is narrow by design.** It covers `-y` roots
  and `-ment`/`-ments` bases, not general morphology. It is query-side only and
  bounded.
- **Pre-0016 excerpts are unverifiable.** They are the old transcript tails and
  cannot be corrected retroactively; the UI gates the "exact stored evidence"
  wording on `evidence_role != 'unknown'`.
- **Assistant-only capture is conservative.** Per-run attribution avoids
  over-rejection (measured 0.000 on the fixture), but a run that cannot be
  attributed uniquely is treated as tainted and its assistant text is dropped.
- **Reviewed fixture uses two batches.** The extraction contract caps one
  response at 8 candidates; the fixture was not raised to fit the 16 reviewed
  cases in one call, because that would change the contract for a test
  convenience.
- **No live provider was exercised.** Quote compliance is a prompt contract
  measured on reviewed fixtures, not on live model output.
