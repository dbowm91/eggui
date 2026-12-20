# Memory M015 — gate dossier

> **Reconciliation note (2026-12-20).** This record was written on the parallel audit line at schema 53. In the reconciliation merge its migrations were renumbered after Space migration 0071 (`0047`→`0072`, `0048`→`0073`, `0049`→`0074`, `0050`→`0075`, `0051`→`0076`, `0052`→`0077`, `0053`→`0078`); the merged schema is 78. Historical schema and migration numbers below refer to the original audit-line tree.

Status: **closed; M004 remains unauthorized.** Initial evidence recorded 2026-12-17; corrected post-M016 evidence recorded 2026-12-18 by [Memory M017](017-status.md).

Plan: [Memory M015](../../implementation/memory/015-long-horizon-evaluation-at-months-scale.md). Full closure record: [015-status](015-status.md).

Baseline commit: `8fd8325`. Schema at M015: `SCHEMA_VERSION = 52`; corrected post-M016 tree: `SCHEMA_VERSION = 53` with additive migration `0053_memory_awareness_upper_index.sql`. Default retrieval version: `MEMORY_RETRIEVAL_VERSION = 4`; v5 remains default-off (`0`). M015 made no migration, route, UI or export-format change.

## Gate decision

**M004 remains unauthorized.** At Months scale (2,011 scenarios, 69,252 stored items, 180 simulated days), the measured v4 paraphrase numbers stay inside the gate:

| Metric | Value | n | Threshold | Outcome |
|---|---:|---:|---|---|
| `paraphrase_recall@5` | 0.909 | 22 | `< 0.80` | not met |
| `paraphrase_miss_rate` | 0.045 | 22 | `>= 0.15` | not met |

The report records `decision = M004 remains unauthorized`, `enabled = false`, and `retrieval_version_default = 4`. M004 is not authorized and no dense channel is enabled. A future pass would still require a new ADR and plan.

## v4/v5 comparison

| Variant | `paraphrase_recall@5` | n | `paraphrase_miss_rate` | n | Result |
|---|---:|---:|---:|---:|---|
| v4 default | 0.909 | 22 | 0.045 | 22 | M004 remains unauthorized |
| v5 opt-in | 0.000 | 22 | 1.000 | 22 | `default_flip = not_authorized` |

v5 was measured through its opt-in setting, not by changing the default. The retained report records v5 `paraphrase_recall@5 = 0.000` and `paraphrase_miss_rate = 1.000` (n=22) against v4 `0.909` / `0.045` (n=22), with `default_flip = not_authorized`. An earlier closure diagnostic's exact v5 FTS row counts, retrieval version and top-ten lists were not retained as a test or artifact and are not claimed here. A default flip is not justified.

## Supporting M015 evidence

- **Awareness:** hidden-only denominators over 6 hidden targets (injected 6, hidden 6): coverage 6/6, map-then-search recall@5 6/6, no-map ablation 0/6, hidden-answer rate 6/6, 6 successful searches.
- **Agent:** goal recall 3/3, summary recall 1/1, unified newest-100 baseline across facts, episodes and summary nodes (top-5 cutoff) 2/3, root summary visible, descendant leaks 0/2.
- **Lifecycle:** cold search 1/1, warm on citation 1/1, restore 1/1, protected-not-cold 4/4, duplicate supersession 1/1, ordinary cold rows 0.
- **Replay:** 60 compactions, 500 wakes, 60 immutable span nodes, max rolling summary 2,632 bytes; 30/90/180-day checkpoints all show durable fact survived, unextracted fact absent and bounded context.
- **Consolidation:** scanned 0 rows and superseded 0 rows after the fixture build.

## Latency gate at 50k

Measured in a `test-debug` build on `os=macos arch=aarch64 cpu=Apple M4 Pro cpu_count=14 memory_bytes=25769803776`, seed `5561998553747177804`, 8 queries, 5 warm-ups, 40 samples per operation, 0 failed samples (post-M016 schema-53 run):

| Operation | p95 (ms) | Target (ms) | Outcome |
|---|---:|---:|---|
| Fact v4 | 183.452 | 75 | missed |
| Awareness snapshot | 3.815 | 15 | met |
| Unified search | 302.100 | 100 | missed |

The awareness snapshot meets its 15 ms reference target at 50k (p95 3.815 ms; 100k p95 4.875 ms). The fact v4 and unified search misses still block any default retrieval flip. Awareness is stale above the 10,000-row bounded reconciliation cap at 50k and 100k. The full 1k/10k/50k/100k matrix, with p50/p95/p99 and sample counts, is in [015-status](015-status.md); the final report is `/tmp/eggui-m017-report.json`.

## Known limits

- The corpus is deterministic, seeded, provider-free fixture evidence; no live model, provider, owner dataset or network retrieval call is used.
- Standard was re-run and unchanged at 163 scenarios / 612 items with `paraphrase_recall@5 = 0.955` (n=22); Large remains the opt-in 317-scenario / 4,436-item baseline and was not freshly re-run in the final pass.
- The retained v5 comparison measured 0.000 recall / 1.000 miss (n=22); an earlier diagnostic was not retained, and the comparison must not be presented as a reason to flip the default.
- M004 remains unauthorized. Any future authorization requires a new ADR and plan; no default retrieval, schema, route, UI or export change is authorized here.
