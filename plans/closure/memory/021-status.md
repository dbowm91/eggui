# Memory M021 — closure record

Status: **closed with exceptions.**

Implementation commit: `5bc3de8` (`feat(memory): add long-running bot memory and bounded
harness self-improvement`, 70 files).

Plan: [Memory M021](../../implementation/memory/021-memory-write-path-unification.md).

## What changed

- A run resolves one `MemoryWriteMode` from identity, autonomy and the final
  allowed tool set. The filter removes the other write tool without widening
  the grants already applied to the run.
- The selected mode drives the tool description, handler outcome and wake brief:
  active, owner proposal, quarantine or no write tool. The result names the
  outcome that the handler actually committed.
- Autonomous main and persistent agents write evidence-backed memory in their
  own folders. `bot_autonomous` defaults to true when no setting exists
  (`crates/eggui-store/src/agent_grants.rs:597-613`).
- Under a non-autonomous bot, the main agent proposes and a persistent agent
  quarantines; the owner applies or rejects a proposal. Ephemeral agents get
  no memory-write tool, and cross-scope writes are refused rather than queued.
- The existing owner manager lists rows and exposes edit/delete controls. M021
  adds no schema migration and no new memory-write tool.

## Requirements to evidence

| Acceptance | Evidence |
|---|---|
| 1. Each run has at most one memory-write tool | `apply_memory_write_filter` removes all but the selected tool (`crates/eggui-server/src/main.rs:6106-6118`); `effective_memory_write_mode_covers_identity_and_grant_matrix` (`crates/eggui-server/src/agents.rs:4877-4928`) and `agent_memory_write_tools_follow_the_final_grants` (`crates/eggui-server/src/main.rs:32568-32740`) cover selection after grants. |
| 2. Tool name, description, brief and result agree | `brief_write_rule_matches_the_effective_mode` (`crates/eggui-server/src/bots/brief.rs:469-510`); `memory_remember_stores_active_or_quarantined_in_the_calling_agent_folder` (`crates/eggui-server/src/main.rs:32744-33008`) checks handler outcomes; the catalog definition is identity-aware (`crates/eggui-server/src/agents.rs:2409-2413`). |
| 3. Autonomous main/persistent agents write active in their own folder without approval | `effective_memory_write_mode_covers_identity_and_grant_matrix` and `memory_remember_stores_active_or_quarantined_in_the_calling_agent_folder` cover the mode and folder behavior. `bot_autonomous` defaults to true when no setting exists (`crates/eggui-store/src/agent_grants.rs:597-613`). |
| 4. Non-autonomous main proposes; persistent agent quarantines; owner reviews | Rust coverage: `memory_remember_stores_active_or_quarantined_in_the_calling_agent_folder` and `memory_propose_is_bot_only_and_refuses_a_brief_quote_or_a_foreign_target` (`crates/eggui-server/src/main.rs:32744-33010`). `web/e2e/bots.spec.ts:724-829` sets autonomy off and exercises proposal/application. The browser does not cover persistent-agent quarantine or the active/reviewed owner-manager rows. |
| 5. Ephemeral agents have none; cross-scope writes are refused | `effective_memory_write_mode_covers_identity_and_grant_matrix` asserts `None` for ephemeral agents; `memory_remember_stores_active_or_quarantined_in_the_calling_agent_folder` refuses cross-scope writes; `agent_memory_write_tools_follow_the_final_grants` checks an absent-tool call is rejected. |
| 6. Owner can inspect/edit/revert/delete active rows; autonomy-off affects the next run only | `web/src/lib/components/settings/MemoryManager.svelte:582-660` lists/filter rows and exposes Edit/Delete. **Partial:** no explicit revert action was found in that manager; the current-run mode is resolved from the final tool set in `crates/eggui-server/src/main.rs:14981-14984`, but the autonomy-off/next-run-only behavior and full owner control were not evidenced by a focused browser gate. |
| 7. No scope/evidence rule changes, schema change or new write tool | The filter only removes `memory_propose`/`memory_remember` alternatives (`crates/eggui-server/src/main.rs:6106-6118`); the existing handler retains its scope/evidence validation (`crates/eggui-server/src/agents.rs:3663-3719`). M021 adds no migration, and introduces no new write tool. |
| 8. Full server/web gates pass; browser covers both paths | **Partial.** The gate block below records the run: core 23 passed, store 295 passed, server 928 passed and 5 ignored, Clippy and rustfmt clean, web check 0 errors/0 warnings, web build pass, web tests 1,047 passed across 103 files, e2e/bots.spec.ts 12 passed and e2e/bot-memory-line.spec.ts 5 passed. `web/e2e/bots.spec.ts:724-829` exercises the non-autonomous proposal/review path, not both autonomous-active and reviewed paths in the owner manager. The active/quarantine and identity matrix are covered by Rust tests listed above. |

## Commands and results

```sh
cargo test --offline -p eggui-core -- --test-threads=1
# 23 passed; 0 failed

cargo test --offline -p eggui-store -- --test-threads=1
# 295 passed; 0 failed

cargo test --offline -p eggui-server --bin eggui -- --test-threads=1
# 928 passed; 0 failed; 5 ignored

cargo clippy --offline -p eggui-core -p eggui-store -p eggui-server --all-targets -- -D warnings
# clean

cargo fmt --all -- --check
# clean

npm --prefix web run check
# 0 errors, 0 warnings

npm --prefix web run build
# pass

npm --prefix web run test
# 103 files, 1,047 passed

npx playwright test e2e/bots.spec.ts
# 12 passed

npx playwright test e2e/bot-memory-line.spec.ts
# 5 passed
```

These are the whole-line gates at the closure commit plus the closure
corrections, not a per-plan subset. One `e2e/bots.spec.ts` run that started
while the web unit suite was still finishing failed two timing-sensitive cases:
the spent-budget case read the bot's first-run charge before it landed
(`remaining_today` 1000 instead of 0), and the dream case waited 90 s for a
wake the scheduler had not started yet. Both pass when the spec runs on its
own, and the recorded runs above are those alone runs.

## Migration and compatibility

No migration or schema change. Existing active rows, proposals and quarantined
rows are not reclassified. The filter exposes one applicable existing write
tool, or none, after the run and agent allowlists have attenuated the catalog.

The autonomy setting is read to resolve a run's mode; changing it does not
rewrite existing memory rows. The focused browser evidence does not verify the
next-run-only transition, so that remains an evidence gap below.

## Known risks and limits

- Browser coverage is partial: the inspected case is the non-autonomous
  proposal/application path in `web/e2e/bots.spec.ts`, not the requested
  owner-manager active and reviewed rows or both write paths.
- `MemoryManager.svelte` exposes inspect/edit/delete controls, but no separate
  revert action was found; the full owner-control criterion remains partial.
- The mode is resolved for the run after tool allowlists are applied. The
  next-run-only autonomy transition is not confirmed by a focused browser test
  in the inspected evidence.
- The server and web gates pass; the gate block carries the numbers.

## Recommendation

**Closed with exceptions.** The run-level filter, behavior, descriptions and
brief share one write mode, and Rust tests cover the identity and scope matrix.
Acceptance criteria 6 and 8 remain partial because revert/next-run-only behavior
and the planned owner-manager browser coverage were not fully evidenced.