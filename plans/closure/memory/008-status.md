# Memory M008 — closure record

Status: **closed.**

Implementation work is in the working tree; **no commit was made** during this
line of work. Schema moved 16 → **17**. `MEMORY_RETRIEVAL_VERSION = 4` is
unchanged; this milestone changes lifecycle, not scoring.

## Implementation scope

- Migration `0017_consolidation_and_summary_drift.sql`:
  - `memory_maintenance_jobs` with state, attempts, backoff, timestamps, a folder
    foreign key that cascades, and a **partial unique index** on
    `(scope, coalesce(folder_id,''))` for `queued`/`running` that makes duplicate
    enqueue coalesce in the database rather than in a read-then-write check.
  - `memories.superseded_reason` (`contradicted` or `duplicate`, nullable for
    historical rows).
  - `previous_summary`, `previous_updated_at_ms` and `rejected_updates` on both
    summary tables.
  - `memories_maintenance` scan index.
- Consolidation (`Store::consolidate_memories`): per scope, active items that
  are not pinned, not `kind='profile'`, not owner-edited and not sensitive,
  ordered by update time, scanned at most 500 rows. Pairwise predicate: same
  kind, at least one shared entity, token-set Jaccard `>= 0.85` over
  four-or-more-character stopword-filtered terms of title plus content.
  Canonical by highest confidence, then newest update, then highest importance,
  then lowest id. Members are archived with a validity end, `superseded_by`,
  `superseded_reason='duplicate'` and
  `updated_at_ms`, in one immediate transaction per group. Stops at 25
  supersessions, 500 scanned rows or the timeout, leaving the remainder for the
  next pass. Idempotent because archived rows leave the candidate query.
  **No DELETE statement exists anywhere in the path.**
- Durable maintenance worker: one job at a time, three retries with bounded
  backoff, startup recovery of `running` jobs, 60-second timeout, project-deleted
  settles as `cancelled` via `PROJECT_DELETED`, never on the request path.
- Enqueue triggers: 25 active memories created since the scope's last `done` job,
  a six-hourly sweep, and `POST /api/v1/memories/consolidate` (refused while
  memory is globally paused).
- `GET /api/v1/memories/status` reports per-scope maintenance counts and the last
  completion time.
- Summary drift control inside extraction: previous text and timestamp rotate;
  distinctive tokens are capitalised words, four-digit years and alphanumeric
  identifiers of four or more characters; a replacement dropping **two or more**
  tokens that appear both in the previous summary and in an active memory is
  rejected, increments `rejected_updates`, records `summary_drift_rejected` and
  leaves both texts intact. Cadence: a replacement is attempted only when the job
  produced a new memory or at least six new messages exist (conversation
  summaries by `through_message_id`; project summaries by update time, because
  they have no watermark).
- Web: a "Maintain memory" subsection with state, last completion, scope
  selector and a confirmation that rows are archived rather than deleted; a
  "Continuity summaries" panel showing the previous summary in a `<details>` and
  a rejection badge; `Archived as duplicate` in the library.

## Evaluation (fixture-based, deterministic)

Consolidation fixture (`--nocapture`):

```text
pairs=40 controls=20 fillers=400 rows_before=500 rows_after=500
groups=40 superseded=40 active_after=460
controls_untouched=20 fillers_untouched=400 scan_max=500 runs=6
diagnostic consolidation_pre_pass scanned=538 superseded=0
```

- 40 paraphrase pairs consolidate to 40 active canonical rows across two bounded
  passes (25 then 15), demonstrating the 25-supersession cap.
- 20 controls and 400 unrelated fillers are untouched.
- Row count is 500 before and after: **zero deletions**.
- The M007 corpus population is consolidated first and archives nothing
  (`superseded=0`), so the fixture's own quality numbers are not contaminated.

M007 metric block, before → after this milestone (quality lines identical):

```text
scenarios=159 answerable=136 paraphrase=22 adversarial=12 stored_items=606
recall@5=0.903 recall@10=0.904 mrr@10=0.824
paraphrase_recall@5=0.955 paraphrase_recall@10=0.955 paraphrase_miss_rate=0.045
adversarial_recall@5=0.000
ie=1.000 mr=1.000 ku=1.000 tr=1.000 abs=1.000
scope_leaks=0 stale_current_hits=0 max_block_bytes=4042
retrieval_p50_us=2748 retrieval_p95_us=3527
diagnostic abs_strict=0.000 abs_retrieved_only=1.000 temporal_history_hits=12
```

Summary drift fixture, seeded summary
“The owner deploys to Frankfurt with Priya on Tuesdays.”:

```text
cadence 0 memories + 5 messages -> Skipped (no version change, no rotation)
drifted "The owner deploys on Tuesdays." + 1 memory -> Rejected
  drops frankfurt and priya, both grounded in an active memory
  rejected_updates 0 -> 1; summary, previous summary and watermark unchanged
faithful replacement -> Written; previous text rotates; rejection count stays 1
single-token drop (frankfurt only) -> Written (two-token rule)
worker level -> job done, last_error contains summary_drift_rejected=1
```

Maintenance runtime, six samples over 500-row scans: **p50 = 29 ms,
p95 = 40 ms**, against the 2-second bound; maximum scan reached = 500 rows.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| Migration preserves memories and summaries | `migration_0017_preserves_memories_and_summaries` |
| Paraphrases consolidate to one active item | `consolidation_groups_paraphrases_and_keeps_one_active` |
| Canonical selection order | `consolidation_picks_highest_confidence_then_newest_as_canonical` |
| Protected classes never retired | `consolidation_skips_owner_edited_pinned_profile_and_sensitive` |
| Kind and entity guard | `consolidation_requires_shared_kind_and_entity` |
| Idempotent rerun | `consolidation_is_idempotent_on_second_run` |
| Bounded to 25 supersessions | `consolidation_is_bounded_to_twenty_five_supersessions` |
| Zero deletions | `consolidation_never_deletes_rows` |
| Chain tails are not over-merged | `consolidation_groups_do_not_chain_beyond_the_canonical` |
| Manual scope validation | `manual_consolidate_requires_scope_and_existing_project` |
| Paused memory refuses enqueue | `consolidate_is_rejected_while_memory_is_paused` |
| Duplicate enqueue coalesces | `duplicate_enqueue_returns_existing_job` |
| Drift rejection on two tokens | `summary_drift_drops_two_known_tokens_is_rejected` |
| Single-token change accepted | `summary_drift_single_token_change_is_accepted` |
| Cadence skip | `summary_cadence_skips_when_nothing_new` |
| Rejection preserves both texts | `rejected_summary_leaves_previous_and_current_intact` |
| Archived duplicates leave retrieval | `retrieval_excludes_consolidated_duplicates` |
| Archived label renders | `archived_duplicate_label_renders` |
| Trigger threshold, coalescing, worker settlement | `maintenance_threshold_tracks_memories_created_since_the_last_done_job`, `enqueue_coalesces_live_maintenance_jobs_and_refuses_paused_memory`, `maintenance_job_consolidates_duplicates_and_completes`, `maintenance_job_settles_cancelled_when_the_project_is_gone`, `extraction_rejects_a_drifted_summary_and_counts_the_rejection`, `consolidation_fixture_consolidates_paraphrases_without_deleting_rows` |

## Commands executed

```text
cargo fmt --all -- --check                                      -> clean
cargo clippy --workspace --all-targets --locked -- -D warnings  -> clean
cargo test --workspace --all-targets --locked -- --test-threads=1
  -> 406 passed, 0 failed (11 core, 25 integrations, 266 server, 104 store)
cargo test -p eggui-server --locked memory_eval -- --nocapture  -> 17 passed
cargo test -p eggui-server --locked memory_worker -- --nocapture -> 17 passed
npm --prefix web run check                                      -> 0 errors, 0 warnings
npm --prefix web run test                                       -> 39 files, 461 tests passed
npm --prefix web run build                                      -> success (pre-existing chunk warning)
cd web && EGGUI_E2E_PORT=4177 npx playwright test --reporter=line
  -> 64 passed (chromium, one worker, 1.7m)
```

## Browser evidence

- Full suite: **64 passed**, one worker, Chromium, ~1.7 minutes, on a freshly
  rebuilt web bundle (the server embeds compiled assets, so the bundle was
  rebuilt before the final run).
- `e2e/memory.spec.ts:83` exercises the whole scoped-memory surface: project and
  global items created through the API, a manual item added in Settings, project
  mode switched to `inherit_global`, the project chat disclosure listing both
  items with the `Inherited global` marker, a global chat excluding the project
  item, owner edit and delete, pause/resume, index rebuild, and an axe scan of
  the Settings section with no critical or serious violations. It passes.
- The M008 additions (maintenance subsection, continuity summaries, archived
  label) are asserted by web unit tests; the browser suite confirms they do not
  break the existing memory surface.
- One regression was found and fixed by this gate: the maintenance hint repeated
  the "Memory is paused." sentence, which made the existing pause assertion
  ambiguous under strict locators. The hint now reads
  "Consolidation needs memory resumed before it can run."
## Fixes applied during review

1. **Transitive grouping guard.** Groups are connected components, so A~B and
   B~C could archive C into A even when A and C are dissimilar. Each group now
   retains only members whose Jaccard against the canonical meets the threshold,
   with `consolidation_groups_do_not_chain_beyond_the_canonical` covering the
   chain case. The canonical itself is always kept.
2. **Abstention definition.** The headline `abs` metric now reports the retrieval
   contract (no retrieved item when nothing applies, `1.000`) instead of the
   strict "results list is empty" reading, which is unsatisfiable whenever a
   scope has any pinned item because pinned/profile collection is unconditional
   by design. The strict value remains printed as `abs_strict=0.000`.

## Known limits / risks

- **Automated pruning, expiry and restore are not implemented.** Consolidation
  is one-way in the UI: archived duplicates are inspectable under the Superseded
  filter but there is no restore action. Reversible retirement needs its own
  plan and audit rule; unbounded growth is bounded only by consolidation and
  manual clearing.
- **Project-summary cadence uses `updated_at_ms`** because project summaries have
  no `through_message_id`. A conversation summary uses the specified watermark.
- **Drift grounding is bounded to 1000 active rows per scope.** A distinctive
  token found only beyond that bound is not counted as grounded, which can only
  reduce rejections and never create a false one.
- **Consolidation similarity is token-set Jaccard.** It will not catch
  semantically equivalent paraphrases that share almost no tokens; that is
  Memory M004's territory and M004 is not authorized.
- **No live provider was exercised.** Summary drift is measured on seeded text,
  not on live model rewrites.

