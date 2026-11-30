# Bots M019 — closure record

Status: **closed** with recorded operational and guarded-fallback limits.

Implementation commit `f7f939d` on branch
`feat/reconcile-agent-web-memory-20261122`. Schema remains **56**; no migration was added. The `Maintenance` work source was already in the ledger schema.

Plan: [Bots M019](../../implementation/bots/019-metered-model-assisted-summary.md).

## Implementation scope

- `compact_bot` passes the selected owner branch to the model-capable path; generic branch/conversation compaction passes no bot. The background transcript remains deterministic. Only user/assistant closed-segment text is rendered; wake briefs are skipped (`crates/eggui-server/src/bots/compaction.rs:106-149, 403-414`).
- `summary_model.rs` builds a prompt with a 48 KiB closed-segment budget, 4 KiB previous-summary carry, 4,096-byte output cap, temperature 0 and a 20 s timeout. It supplies no tools; the fixed instruction treats conversation content as untrusted data. Output is trimmed, non-empty, byte-capped and checked by the store drift guard (`crates/eggui-server/src/bots/summary_model.rs:8-14, 38-72`; `crates/eggui-server/src/bounded_generation.rs:140-148`).
- `generate_ids(state, run_id, conversation_id, ...)` removes the need for a `RunRecord` on the provider path. The two `search_worker.rs` call sites migrated at lines 1414 and 1459. The unused `generate` wrapper is deliberate: it remains the documented run-based compatibility entry point, is `#[allow(dead_code)]`, and delegates rather than duplicating the request (`crates/eggui-server/src/bounded_generation.rs:104-129`). The search-worker retry/error paths were otherwise retained.
- `BoundedFailure` carries input/output counters with the failure, so counters already reported before timeout, cancellation, interruption or oversize remain chargeable (`crates/eggui-server/src/bounded_generation.rs:48-61, 224-271`).
- Before a provider stream opens, the code re-reads bot state and checks active status, model binding, provider connection, budget pause and positive remaining allowance (`crates/eggui-server/src/bots/compaction.rs:263-300`). The charge uses `BotWorkSource::Maintenance`, index 1 and `summary:{bot_id}:{branch_id}:{through_message_id}`; reported usage is charged even if the response is refused, while an attempted call without counters records explicit `none`. `ConnectionMissing` is not charged (`crates/eggui-server/src/bots/compaction.rs:318-375`).
- The read-only `conversation_summary_drift_allowed` shares the archive writer's folder-to-scope mapping and two-dropped-grounded-token rejection threshold; its preflight does not write summary state (`crates/eggui-store/src/lib.rs:8086-8112, 15481-15500, 8247-8265`). A concurrent writer refusal retries once with the deterministic candidate (`crates/eggui-server/src/bots/compaction.rs:219-249`).
- `bot_memory_work` and `bot_memory_work_by_bot` now sum extraction plus maintenance; `charge_bot_call` remains the daily-budget source and uses `INSERT OR IGNORE` (`crates/eggui-store/src/lib.rs:5509-5583, 5656-5705`). The Settings label is “Background memory work” (`web/src/lib/components/bots/BotBudgetEditor.svelte:64-66`).
- The deterministic digest format was not changed; its existing commitment/decision/question extraction test remains `the_summary_carries_commitments_decisions_and_questions` (`crates/eggui-server/src/bots/compaction.rs:549-635, 1188-1234`).

## Requirements to evidence

| # | Requirement | Evidence |
|---|---|---|
| 1 | Valid bot response is bounded, accepted by the drift check and installed as the handoff. | `bots::compaction::tests::selected_bot_summary_uses_model_once_and_charges_reported_usage` (`crates/eggui-server/src/bots/compaction.rs:1942-2009`): capture backend called once and its “Model handoff preserves the owner's open commitments.” response was written. `bots::summary_model::tests::output_at_byte_cap_is_accepted_and_trimmed` (`crates/eggui-server/src/bots/summary_model.rs:132-141`) accepts exactly 4,096 bytes; the fixed prompt requests commitments, decisions, owners, dates and unresolved questions (`summary_model.rs:14`). The deterministic summary test separately covers commitments, decisions and questions (`compaction.rs:1188`). The model fixture explicitly demonstrates an open commitment; it does not assert that one model response contains every requested category. |
| 2 | One maintenance charge per episode; provider counters (or explicit none) enter the ledger and daily budget. | In the same capture test, the row is `maintenance`/index `1` with 12 input + 7 output tokens (19 charged tokens); `bot_budget.used_today == 19`. Replay leaves one call, one row and summary version 1 (`compaction.rs:1990-2041`). `empty_model_output_falls_back_and_records_explicit_unmetered_usage` records 0/0 and source `none` (`compaction.rs:2045-2073`). Store aggregators include maintenance (`eggui-store/src/lib.rs:5657-5694`).
| 3 | Failed, empty, oversized, timed-out or drifting response uses the deterministic fallback; reported usage remains chargeable. | `empty_model_output_falls_back_and_records_explicit_unmetered_usage` and `failed_provider_call_falls_back_and_keeps_reported_usage` (11 input + 5 output) cover empty and provider failure (`compaction.rs:2045-2103`). `collector_returns_reported_usage_with_timeout_failure` (13+5) and `collector_returns_reported_usage_with_oversized_failure` (21+8) cover counters retained on those failures (`bounded_generation.rs:410-459`); the shared compaction path chooses the digest on a failed result (`compaction.rs:192-208, 377-398`). Drift edge: `model_drift_refusal_falls_back_to_the_guarded_digest` charges 8+5 but the store also rejects the deterministic candidate because it drops two grounded tokens; previous summary remains and archived count stays 0 (`compaction.rs:2212-2295`). Therefore the digest is attempted, not always committed when the canonical guard refuses it.
| 4 | Paused/retired bot, spent budget, missing binding or connection makes no call. | `every_model_gate_failure_uses_the_digest_without_a_provider_call` covers unbound, missing connection, budget paused, no allowance, owner paused and retired; each writes the digest with 0 backend calls and 0 ledger rows (`compaction.rs:2106-2173`). Gate ordering is visible at `compaction.rs:274-300`.
| 5 | Ordinary chat, lead, subagent and background branch make no model call. | Structurally only `compact_bot` supplies `Some(bot)`; `compact_conversation`/`compact_branch` pass `None`, and the candidate call is gated on `Some` (`compaction.rs:106-149, 192-205`). `branch_and_conversation_compaction_never_call_the_model` asserts 0 provider calls and 0 charges (`compaction.rs:2176-2210`). Lead/subagent exclusion follows the entry-point boundary; this focused test does not exercise each of those types separately.
| 6 | Same watermark replay neither charges twice nor rewrites the summary. | `selected_bot_summary_uses_model_once_and_charges_reported_usage` replays after the first write: no new compaction, still 1 provider call, 1 row and version 1 (`compaction.rs:2018-2041`). Store idempotence is `INSERT OR IGNORE` (`eggui-store/src/lib.rs:5542-5560`).
| 7 | Full gate set passes. | Final-tree results are recorded verbatim in the Gates section below. No test suite was rerun for this closure-file task.

## Fallback matrix

- Inactive/retired bot, missing binding or connection, paused budget, or no remaining allowance — deterministic digest committed; no provider call and no charge (`compaction.rs:2106-2173`).
- Connection disappears between the gate and generation — deterministic digest; `ConnectionMissing` is not charged (`compaction.rs:337-375`).
- Provider stream/call failure — deterministic digest; charge reported counters, otherwise an explicit `none` charge. Capture test: 11+5 provider tokens (`compaction.rs:2076-2103`).
- Timeout, cancellation, interruption or oversized response — deterministic candidate; reported counters are charged, otherwise `none`. The collector retains counters on failure (`bounded_generation.rs:224-271, 410-459`).
- Empty text or output over the byte cap — deterministic candidate; charge counters if reported, otherwise `none` (`summary_model.rs:62-72`; `compaction.rs:377-398`).
- Model drift preflight refusal — deterministic candidate submitted; charge already recorded if the provider reported usage. If the writer's canonical guard also rejects that candidate, the old summary remains and no prefix is archived (observed by `model_drift_refusal_falls_back_to_the_guarded_digest`, `compaction.rs:2212-2295`).
- Drift-preflight/charge-store error — model candidate is abandoned for the deterministic candidate; a charge-write error is warned and leaves no ledger row. If the transaction rejects/errors after a model candidate, compaction retries the deterministic candidate once; if that retry also fails, no summary/archive is committed (`compaction.rs:219-249, 365-373, 384-398`).
- Same watermark replay — no provider call, no new row and no summary rewrite (1 call/row, version 1; `compaction.rs:2018-2041`).

## Gates

Results run by the parent on the final tree:

| Command | Recorded result |
|---|---|
| `cargo test --offline -p eggui-core -- --test-threads=1` | 23 passed; 0 failed/ignored. |
| `cargo test --offline -p eggui-store -- --test-threads=1` | 302 passed; 0 failed/ignored. |
| `cargo test --offline -p eggui-server --bin eggui -- --test-threads=1` | 966 passed; 0 failed; 5 ignored. The final count includes the Local Ops M002 import-assembly test added after this plan's implementation; the M019 tests are unchanged. |
| `cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings` | Clean, `-D warnings`. |
| `cargo fmt --all -- --check` | Clean; no output. |
| `npm --prefix web run check` | Generated API types match; Svelte check: 0 errors, 0 warnings. |
| `npm --prefix web run build` | Built in 5.47 s. |
| `npm --prefix web run test` | 104 files / 1,054 tests passed (15.85 s). |

Browser gate command and the 21-test result are detailed below. All recorded gates passed; none were executed again here.

## Browser evidence

The recorded Playwright command used throwaway data/config directories, ports 4193-4196 and Node 22:

```
$ cd /Users/davidbowman/projects/eggui/web
$ export PATH=/opt/homebrew/opt/node@22/bin:$PATH
$ DATA=$(mktemp -d /tmp/eggui-e2e-data.XXXXXX); CFG=$(mktemp -d /tmp/eggui-e2e-cfg.XXXXXX)
$ EGGUI_E2E_PORT=4193 EGGUI_MOCK_PROVIDER_PORT=4194 EGGUI_WIDGET_PORT=4195 \
  EGGUI_FIXTURE_PLUGIN_PORT=4196 EGGUI_E2E_DATA_DIR=$DATA EGGUI_E2E_CONFIG_DIR=$CFG \
  npx playwright test e2e/bots.spec.ts e2e/bot-memory-line.spec.ts e2e/m018-context-bound.spec.ts --retries=1

21 passed (6.6m); the final run passed on the first attempt without using a retry.

```

`web/e2e/m018-context-bound.spec.ts:212-254` test “M019 Settings labels the recorded bot usage as background memory work” asserted Settings showed “Background memory work” and not the old “Memory work” label. The UI showed 1,280 tokens across 1 call today. This was a real recorded background **extraction** call, not a summary-maintenance call; the browser did not exercise the new model handoff. The test generated a screenshot, but no screenshot is retained in the repository.

The migrated live dev server (`127.0.0.1:4173`) was then opened in a real browser: the app renders the bot row, the real chat list and a connected composer with the model picker, and the page reported no console errors or warnings. The bot list on the live server shows `twentyracoons` active with a budget of 999,977,827 of 1,000,000,000 tokens remaining, and the other two bots retired.

Known pre-existing load flake: `web/e2e/bots.spec.ts:424` waits for transient `[data-bot-working]`. The failure moved among lines 282, 303 and 424 across runs; standalone runs passed, and the final full suite passed all 21 tests on its first attempt. This is recorded as a timing race, not a deterministic M019 failure.

## Measured limits

- Prompt limits are structural, not measured provider tokens: closed segment 48 KiB; previous carry 4 KiB; output ≤4,096 bytes; temperature 0; timeout 20 s; no tools (`crates/eggui-server/src/bots/summary_model.rs:8-14`). The capture-backend fixture recorded 12 input + 7 output tokens (19 budget tokens); failure fixtures recorded 11+5, 13+5 and 21+8. These are test-provider values, not production usage.
- No real production provider exercised the M019 handoff in this pass. The capture backend is the server evidence; the browser evidence above is extraction-only.
- **The live database was migrated on 2026-11-30** with the `f7f939d` binary. Backups first: a byte-exact SQLite copy and the CLI archive (manifest, 18 attachments, database) at `~/.local/share/eggui/backups/eggui-20261130-052708-pre-schema56.{sqlite3,tar.gz}`. The migration was rehearsed on an isolated copy of the live database before the real data directory was upgraded. Schema 54 → 56, `eggui doctor` green, and all 694 messages, 146 conversations, 148 branches, 7 summaries, 522 runs, 3 bots and 28 memories preserved. The dev server runs the new build on 127.0.0.1:4173. Rollback stays restore-only, because an older binary refuses a schema-56 database.
- `generate` has no caller after migration of both search-worker sites; it was intentionally retained, marked `#[allow(dead_code)]` and delegates to `generate_ids` (`bounded_generation.rs:104-119`).
- `eggui-store` has no logging dependency (`crates/eggui-store/Cargo.toml:8-18`). The malformed-summary import warning uses `eprintln!` at `crates/eggui-store/src/lib.rs:16957-16960`, the crate's only production `eprintln!`; this deviates from the normal logging style. The validator counts dropped rows internally, but the exposed preview has no `dropped_summaries` field: it returns valid summary/archive counts plus `ignored_archived_messages`; invalid-summary count is not directly surfaced (`crates/eggui-store/src/portable.rs:731-735`; `crates/eggui-store/src/lib.rs:2456-2458, 16953-16960`).
- The canonical drift guard can reject the deterministic fallback too: the verified drift test leaves the old summary and live prefix unchanged. This is safer than losing grounded memory, but it is not “digest installed” for that case. A failed deterministic archive retry can likewise leave compaction uncommitted.
- Ordinary-chat model summaries remain a separate opt-in future decision. This pass did not alter the deterministic digest format.

## Recommendation

`closed` with recorded limits — implementation and recorded gates are complete; production-provider behavior and the live schema-54 upgrade remain unverified, and the guarded double-refusal case prevents claiming that every drift failure commits the digest. The live schema backlog predates this plan and was already outstanding for Bots M015 and M016, so it is recorded as a limit rather than as a condition on this milestone.
