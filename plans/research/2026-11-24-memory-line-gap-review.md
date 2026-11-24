# Memory line gap review: canary, write path, contract, episodes, validation, replay

Research note, 2026-11-24. Not a plan and not an ADR. **No code was changed.**
Baseline: `feat/reconcile-agent-web-memory-20261122` at `07e4f87`, schema 51.

Scope: the post-commit review of Memory M015–M021. The line is implemented and
green, but six gaps remain before M019/M020/M021 can close. This note records
what each gap is, the evidence in the committed tree, the options considered and
the corrective plan that follows. It is a read-only inspection of this checkout;
no provider call, browser run or benchmark was made for this note.

---

## 0. Verdict

| Gap | Current state | Judgement |
|---|---|---|
| Canary observation | The canary re-runs the exact shadow fixture and seed | **Not an independent check.** A shadow-passing candidate cannot fail it; automatic revert is effectively unreachable except on model/disable drift. |
| Canary settlement | `settle_memory_harness_canary` is atomic and reverts to previous/default, but both callers discard the result | **Self-healing but not fail-closed.** A persistent store error leaves the applied profile active with no surfaced failure. |
| Write path under grants | `memory_write_mode` resolves Active for any persistent agent under an autonomous bot, before the agent's own tool list is applied | **State can disagree with the final set.** The generated `Harness engineer` declares only `memory_harness_log` yet resolves to a write path. |
| Client contract | Playbooks are typed in `client_api_dtos`; policy, episodes and harness responses are raw store records or ad-hoc `json!` bodies, hand-written in `api.ts` | **Contract drift.** Routes are inventoried; their response shapes are not in the generated schema. |
| Episode fidelity and maintenance visibility | Wake episodes hard-code `Tools: not recorded.`; the maintenance outcome is returned but not persisted | **M016 is partially unobservable.** Tool labels and the last rollup/quota result never reach the owner. |
| Store-boundary validation | The server validates harness config and policy ranges; the store checks length and schema CHECKs only | **Defense-in-depth missing.** A direct store call can persist a value the route would reject. |
| Replay admission | Admission is lexical step coverage over one stored task-result body | **Weaker than the M020 plan.** It does not map steps to evidence or compare with/without outcomes. |

The line's functional surface is sound; these are correctness, contract and
observability gaps, not a redesign. None needs a new ADR: ADR-0031 already
authorizes the canary, the model-keyed resolver, the bounded write path and
provider-free replay; ADR-0029 already governs the client contract. A future
*execution* replay would need a new ADR and is explicitly not planned here.

---

## 1. Canary observation

The M019 plan says every applied candidate enters a canary window and a
regression reverts automatically. The implementation creates a `canary` run and
calls `hard_evaluation_report` with the same `EVALUATION_SET` and
`EVALUATION_SEED` that the shadow gate used
(`crates/eggui-server/src/bots/memory_harness_development.rs:206-315`,
especially `:291-297`). Because the config and fixture are unchanged, a
candidate that passed shadow passes canary. The only reachable revert paths are
a model change, a disable, or a retrieval-version change, which the same
function handles before the metric check.

What the tree does persist per production run is the memory snapshot
(`runs.memory_snapshot_json`, `crates/eggui-store/src/lib.rs:4393-4430`). It
carries the composition status, item ids, scores, rendered bytes, owner-context
status and `own_memory_bytes` (`crates/eggui-server/src/bots/context.rs:1146-1160`).
`bot_wakes` and `memory_episodes` carry completed wake outcomes. These are
unlabelled signals: they can detect a health regression (memory omitted, zero
items, owner-channel failure, truncation) but not a drop in ground-truth recall.

Options considered:

1. **Re-run the same fixture with a different seed.** Cheap, but still synthetic
   and only detects overfitting to one sample; not a production observation.
2. **Sample production snapshots in the canary window and compare with the
   pre-apply window.** Uses existing storage, needs no provider, and detects the
   failure modes a bot actually experiences. It cannot measure recall without
   labels, so the plan must report `unmeasured` rather than invent a score.
3. **Add labelled production telemetry.** Out of scope: it would need owner
   labelling or a model judge, a provider call and new storage.

Decision: **2 as the primary signal, 1 as a deterministic guard.** The canary
gets a distinct fixture/seed that the shadow gate never uses, plus a bounded
production health sample with explicit thresholds and a minimum sample. A small
sample is `unmeasured`, not a pass. A settlement error is retried and, after a
deadline, the resolver fails closed to the previous profile or the default.

---

## 2. Write path under agent grants

`memory_write_mode` returns `Active` for the main agent and every persistent
agent under an autonomous bot (`crates/eggui-server/src/agents.rs:103-136`).
The run-level filter selects the one write tool before any per-agent allowlist
(`crates/eggui-server/src/main.rs:6078-6098`, applied at `:14899-14903`). The
generated `Harness engineer` lead is created with only `memory_harness_log` in
`tools_json` (`crates/eggui-store/src/memory_harness_development.rs:312-325`),
so its declared set and its resolved mode disagree. The brief and the
description specialization both read the mode
(`crates/eggui-server/src/bots/brief.rs:43-58`, `:144-161`;
`crates/eggui-server/src/main.rs:6091-6105`, `:15395`).

Decision: derive the mode from the final effective allowlist, after the memory
filter and any grant restriction, and use that one value for the brief,
description, dispatch and result. No schema.

---

## 3. Client contract coverage

ADR-0029 freezes `/api/v1` and makes the web the reference client. Playbooks are
already typed and registered (`crates/eggui-core/src/client_api_dtos.rs:1898-1960`,
`crates/eggui-core/src/client_api.rs:120-131`). The policy and episode routes
return store records directly (`crates/eggui-server/src/bots/mod.rs:967-1055`),
and the harness routes return `json!` bodies
(`crates/eggui-server/src/bots/memory_harness.rs:452-950`). The web hand-writes
the matching interfaces in `web/src/lib/api.ts:760-850`.

Decision: add named DTOs for the policy, episode and harness shapes, map the
handlers to them, regenerate the schema and generated TS, and remove the
hand-written wire interfaces. No SQL schema and no route behavior change.

---

## 4. Episode fidelity and maintenance visibility

The wake episode body is deterministic but says `Tools: not recorded.`
(`crates/eggui-store/src/agent_memory.rs:573-645`), while the store already
extracts up to three distinct `tool_activity` labels for the wake brief
(`crates/eggui-store/src/lib.rs:6656-6690`). The maintenance outcome
(`BotMemoryMaintenanceOutcome`, `crates/eggui-store/src/bot_memory_maintenance.rs:30-43`)
is returned to the pass and dropped (`crates/eggui-server/src/bots/mod.rs:55-65`).
The policy route returns the policy only (`:1010-1024`); the web panel shows
quotas and episodes but not the last rollup or quota result
(`web/src/lib/components/bots/BotMemoryPanel.svelte:238-280`). Quota edits are
API-only (`:1041-1095`).

Decision: reuse the label query inside the wake's terminal transaction, and add
one additive table (schema 52) holding the last maintenance outcome per bot.
Expose it through the policy response and the panel, and add the quota form with
the same bounds the PATCH route already enforces.

---

## 5. Store-boundary validation

The server parser rejects oversized JSON, unknown keys, wrong types and
out-of-range values (`crates/eggui-server/src/bots/memory_harness.rs:93-220`).
The store checks only length on profile and candidate writes
(`crates/eggui-store/src/memory_harness.rs:129-141`,
`crates/eggui-store/src/memory_harness_development.rs:119-124`, `:211`), and
`set_bot_memory_policy` relies on schema CHECKs for positivity and ordering but
not the route's upper bounds (`crates/eggui-store/src/lib.rs:4688-4725`,
`crates/eggui-server/src/bots/mod.rs:1071-1088`).

Decision: move the one parser/validator into a shared module, call it at every
store write, and keep the server route validation as the first layer. No schema.

---

## 6. Replay admission

`step_covered` admits a step when at least half of its words appear in the
task-result body (`crates/eggui-store/src/memory_playbooks.rs:238-243`).
Admission then requires every step to be covered by that one body and the
recorded outcome not to be a failure (`:306-320`). The M020 plan asks for the
recorded steps to be executed against a stored task or M017 fixture, with and
without the candidate, and the outcome compared; the first pass must be
deterministic and model-free.

Decision: keep the model-free boundary and make the check evidence-based:
every step carries its own stored evidence reference and expected outcome, and
admission compares the mapped "with" result against the unmapped stored "without"
result. No execution, no provider, no tools. An execution replay would need a
new ADR and is a non-goal.

---

## 7. Plan map

| Plan | Gap | Schema | Depends on |
|---|---|---|---|
| [M022](../implementation/memory/022-canary-observation-and-fail-closed-rollback.md) | Independent canary and fail-closed rollback | none | M019, M018 |
| [M023](../implementation/memory/023-memory-write-path-under-agent-grants.md) | Mode and final tool set agree | none | M021 |
| [M024](../implementation/memory/024-client-contract-coverage-for-bot-memory.md) | Typed policy, episode and harness DTOs | none | M016, M018, ADR-0029 |
| [M025](../implementation/memory/025-episode-fidelity-and-maintenance-visibility.md) | Tool labels and maintenance outcome | 52 (additive) | M016 |
| [M026](../implementation/memory/026-store-boundary-validation-for-harness-and-policy.md) | Shared config/policy validation | none | M016, M018 |
| [M027](../implementation/memory/027-playbook-replay-admission-v2.md) | Per-step evidence and outcome comparison | none | M020 |

All six are corrective or hardening passes on the implemented line. They do not
change `MEMORY_RETRIEVAL_VERSION`, add a provider call, add a scheduler, or
authorize M014.

## 8. Not planned here

Closure records and browser gates are closure evidence, not implementation
plans. They remain pending for M015–M021 and should be written after M022–M027
land, because M022 and M025 change the canary and maintenance evidence those
records must cite.
