# Memory M002 — closure record

Status: conditionally closed — implementation and deterministic evaluation pass;
the working tree is not committed because the owner did not request a commit.

## Implementation scope

- Migration `0010_memory_extraction.sql`: schema v10, derived conversation and
  project summaries, durable extraction jobs, capture settings, owner-edit lock,
  exact normalized-content hash and the `inferred` origin. The canonical memory
  table is rebuilt without losing rows, entities or FTS entries.
- Worker: bounded durable job queue with coalescing, 90-second debounce and
  ten-minute maximum delay, two concurrent jobs, 120-second timeout, three
  retries, startup recovery, policy re-checks and no tools.
- Extraction: strict JSON, grounding against eligible selected-branch text,
  credential refusal, sensitive-topic opt-in, exact-hash dedupe, ADD-only
  temporal supersession and owner-edit protection. Summaries are bounded and
  model-derived.
- Retrieval: project `project_only | inherit_global | off`, project summary and
  items before inherited global items, temporal historical items with validity
  labels, and 8 KiB total block.
- Tool loop: local read-only `memory_search`, four calls per run, 8 KiB per call,
  allowed scopes only, absent for paused/memory-off/off/incognito/deep research.
- Web: automatic/sensitive capture controls, job status/counts, project memory
  modes and clear actions, inherited-global indicators, origin/owner-edit labels
  and summary sources.
- Docs: memory architecture, chat flow, storage, supported features, README and
  local-operations diagnostics.

## Evaluation (fixture-based, deterministic)

Command: `cargo test -p eggui-server --locked memory_eval -- --nocapture`

```text
scenarios=33 answerable=25
recall@5=1.000 recall@10=1.000
scope_leaks=0 stale_current_hits=0
abstention=8/8
max_memory_block_bytes=673 (separate unit test proves the 8192-byte cap)
retrieval_p50_us=1143 retrieval_p95_us=1493
```

Corpus coverage: preferences, person facts, multi-session recall, project
decisions/open loops, contradictions and updates, temporal queries, abstention,
global/project/other-project/inherited isolation, and noise from web/tool/
reasoning-shaped queries.

Extraction fixture (`memory_worker::tests::reviewed_extraction_fixture_has_high_precision_and_no_duplicates`):

```text
8 candidates reviewed: 7 grounded correct, 1 ungrounded decoy
stored=7; unsupported stored=0; reviewed precision=1.000
rerun duplicates=0
malformed JSON and ungrounded-only output write nothing and retry
owner-edited items are not superseded; contradictions preserve the prior item
```

Live thresholds that could not be measured without a live provider:
extraction p50/p95 latency, token cost, and live reviewed precision/recall. The
fixtures measure deterministic validation and retrieval behaviour, not model
quality; these remain known limits rather than claimed results.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| Extraction asynchronous, never delays/fails response | `enqueue_memory_extraction` after terminal completion; worker tests; chat gates |
| Only selected-branch user/assistant text eligible; reasoning/tool/web/file bodies excluded | transcript builder uses `message_text` only; worker tests |
| Project writes never appear globally/other project | scope validation; `automatic_candidates...`; eval leaks=0 |
| `project_only` excludes global; `inherit_global` adds it after project; `off` excludes both | `inherited_global_retrieval_keeps_project_priority_and_isolation`; `project_modes_and_summaries_shape_the_prompt_snapshot`; API test |
| Supersession preserves prior item with validity/end and link | store tests; worker fixture |
| Owner-edited memory never auto-superseded | `automatic_candidates_dedupe_supersede_and_respect_owner_edits` |
| Credentials refused; sensitive auto-capture off by default | store detector; worker filter; settings tests |
| Idempotent enqueue, duplicate completion, retries, recovery | `summaries_jobs_and_candidate_batches_are_durable_and_idempotent` |
| Summaries bounded/scoped; missing summary does not break chat | store caps; prompt test; fail-open worker |
| Memory-search tool read-only, budgeted, scope-correct, unavailable when disabled | `memory_search_tool_is_read_only_scope_aware_and_budgeted`; dispatch gating |
| Temporal queries retrieve historical items with labels | retrieval temporal path; eval temporal scenarios |
| Block stays ≤8 KiB with summaries/inherited items | render budget test; eval max block |
| Mode changes never delete memory; deletion cascades jobs/project memory | store tests; API test |
| M001 manual memory/export/search/chat remain green | workspace + browser gates |

## Commands executed

```text
cargo fmt --all -- --check                          -> clean
cargo clippy --workspace --all-targets --locked -- -D warnings -> clean
cargo test --workspace --all-targets --locked -- --test-threads=1
  -> 108 tests passed, 0 failed
npm --prefix web run check                          -> 0 errors, 0 warnings
npm --prefix web run test                           -> 8 files, 71 tests passed
npm --prefix web run build                          -> success
EGGUI_E2E_PORT=<free> npm --prefix web run test:e2e -> 28 passed (Chromium, one worker; repeated on reused e2e data)
```

## Browser evidence

- `memory.spec.ts` project/inherit path: project mode select changes to
  `inherit_global`, project chat shows "Used 2 memories" with the inherited
  badge, and a global chat excludes project memory.
- Owner-edited protection is visible in the manager (`Owner-edited`).
- Automatic-capture and sensitive-topic controls, job-count badges and project
  modes are covered by type/unit tests and the Settings screenshot
  `002/screenshots/memory-settings-desktop.png`; no browser wait spans the
  90-second extraction debounce, so live background extraction is fixture-tested
  in Rust rather than browser-timed.

## Known limits / risks

- Deterministic fixtures, not live-model quality or cost measurements.
- Summary refresh depends on a model-provided summary; a null summary leaves the
  prior summary intact.
- Project-count labels in the web manager are based on the loaded list (capped
  at 100) and are labelled as such.
- Working tree is not committed.
