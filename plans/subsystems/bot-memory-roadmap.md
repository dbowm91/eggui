# Long-Running Bot Memory Roadmap

Status: **closed** for the M015–M027 line, 2026-11-24, schema 54; a 2026-12-24 follow-up adds Bots M032 and corrects Bots M030's acceptance scope (see below).
[ADR-0031](../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md)
authorizes the M015–M021 line. All seven milestones are implemented and carry
closure records; M015 closes outright and M016–M021 close with the exceptions
their records name. A 2026-11-24 gap review added six corrective plans,
M022–M027, which are implemented and closed with their own records and the
browser gates for the reachable UI.
Research:
[2026-11-23 long-running bot memory](../research/2026-11-23-long-running-bot-memory-and-self-improving-harness.md).

Refs: `plans/000-long-term-specification.md`,
`plans/001-terminology-and-domain-model.md`,
`plans/002-long-term-roadmap.md`,
[memory roadmap](memory-roadmap.md), [bots roadmap](bots-roadmap.md),
[autonomy roadmap](autonomy-roadmap.md), ADR-0008, ADR-0019, ADR-0027,
ADR-0030, ADR-0031.

## Purpose / owner

Own the memory a bot has of its own work over months: the separation between
the bot's memory and the owner's context, bot-wake episodes, retention and
quotas, the long-horizon benchmark, a model-keyed memory harness, autonomous
development of that harness, and procedural memory.

The Memory subsystem owns the store, retrieval, extraction and evaluation.
Bots owns the root composition, wake lifecycle and per-bot settings. Autonomy
owns agent scopes, groups, oversight and procedural memory. Web owns the Memory
tab, the Harness section and the owner controls. Local Ops owns the
export/backup boundary.

This roadmap does not own code-level self-modification, an external memory
service, a shared team memory, a retrieval-version change or a new model.

## Non-regression properties

- A bot's own memory is the primary store. Owner memory is read-only, capped and
  clearly labelled; a bot never writes global memory.
- A bot starts with an empty own folder. No owner memory is copied into it.
- Multiple bots, leads and persistent subagents keep separate memory. An
  ephemeral subagent has none. A group is not a memory scope.
- A completed bot wake writes at most one bounded episode; a replay does not
  duplicate it.
- Quotas and retention demote; they never delete. The owner can list, export and
  restore every row.
- Harness development is **on by default**. It needs **no owner approval** for a
  change to the bot's own memory system.
- The active harness is **model-keyed**. A model change falls back to the
  default and starts a new line; a cross-model transfer is not automatic.
- A candidate is evaluated in shadow mode and applied with a canary. A
  regression on a hard metric reverts automatically to the previous profile or
  the default.
- **Disabling** development reverts the bot to the default memory system.
  **Pausing** stops new experiments and keeps the current active harness.
- The bot can see a bounded log of the engineering decisions. The full record
  remains available to the owner.
- The improvement work is a standing task group with a persistent lead and work
  items; no new scheduler and no new wake trigger.
- Memory stays host-side and is never mounted in the shared VM.
- The M004 gate and `MEMORY_RETRIEVAL_VERSION = 4` are unchanged. Dense
  retrieval remains blocked.

## State / dependencies

| Milestone | Class | Status | Schema | Hard dependencies |
|---|---|---|---|---|
| **M015 — Owner context channel and bot memory primacy** | capability / quality | closed | 47 (additive) | ADR-0031 |
| **M016 — Bot-wake episodes, quotas and retention** | capability / quality | closed with exceptions | 48 (additive) | ADR-0031; interface M015 |
| **M017 — Long-horizon bot memory evaluation** | quality | closed with exceptions | none | ADR-0031; interface M015, M016 |
| **M018 — Memory harness profiles and evaluation harness** | capability | closed with exceptions | 49 (additive) | M017 |
| **M019 — Autonomous memory harness development** | capability | closed with exceptions | 50 (additive) | M018 |
| **M020 — Procedural memory and replay admission** | capability | closed with exceptions | 51 (additive) | M016, M017 |
| **M021 — Memory write-path unification (corrective)** | correctness | closed with exceptions | none | ADR-0031; soft M015 |

The schema numbers are planning placeholders. The implementation order in the
global migration ladder is fixed when the first plan is promoted; later plans
take the next free number and do not renumber earlier ones.

## Corrective follow-ups (2026-11-24)

A post-commit review of the schema-51 line found six gaps. These plans are the
closure blockers for M019–M021; none changes the retrieval version, adds a
provider call or authorizes M014. Evidence: [gap review](../research/2026-11-24-memory-line-gap-review.md).

| Plan | Gap | Class | Status | Schema | Depends on |
|---|---|---|---|---|---|
| [M022](../implementation/memory/022-canary-observation-and-fail-closed-rollback.md) | Independent canary and fail-closed rollback | correctness | closed | 53 (additive) | M019, M018 |
| [M023](../implementation/memory/023-memory-write-path-under-agent-grants.md) | Mode and final tool set agree | correctness | closed | none | M021 |
| [M024](../implementation/memory/024-client-contract-coverage-for-bot-memory.md) | Typed policy, episode and harness DTOs | contract | closed | none | M016, M018, ADR-0029 |
| [M025](../implementation/memory/025-episode-fidelity-and-maintenance-visibility.md) | Tool labels and maintenance outcome | quality | closed | 52 (additive) | M016 |
| [M026](../implementation/memory/026-store-boundary-validation-for-harness-and-policy.md) | Shared config/policy validation | hardening | closed | none | M016, M018 |
| [M027](../implementation/memory/027-playbook-replay-admission-v2.md) | Per-step evidence and outcome comparison | correctness | closed | 54 (additive) | M020 |

All six landed before the M015–M021 closure records, because they change the
canary and maintenance evidence those records must cite. M024 and M025 share
the policy DTO: M024 defines it and M025 adds `last_maintenance`. M022 also
adds the truncation flag to the persisted run snapshot, so a canary can read
the truncation signal from existing runs instead of treating it as unknown.

Two closure corrections carry schema changes of their own. `0053` (53) lets a
canary window record the `unmeasured` outcome the M022 plan requires; the
M019 constraint allowed only `pending`, `passed` and `regressed`, so the
plan's own requirement was unsatisfiable as committed. `0054` (54) cascades a
playbook's runs and proposals with the playbook: the `0051` foreign keys were
`ON DELETE RESTRICT`, which made a bot with an admitted playbook impossible to
delete. Both are recorded in the M020, M022 and M027 closure records.

## 2026-12-24 follow-up: M030 acceptance correction and Bots M032

**Bots M030 — Demonstration capture into playbook drafts** (closed; no schema). The original 2026-12-08 closure was conditional because fallback tool-call captures carry no per-step evidence. [Bots M032](../implementation/bots/032-autonomous-memory-correctness.md) B3 narrows acceptance item 1 to verified-work-item captures and keeps deterministic admission refusing fallback captures as `steps_unmapped` by design without weakening admission. The store p95 guard that was red at the milestone closure passes in the merged tree's serial full gate (store 457 passed, including `retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories`), and the aggregate browser suite remains green with Chat M021. See [M030 closure](../closure/bots/030-status.md).

**Bots M032 — Autonomous memory correctness: folder fallback, portable retention, episode provenance, and dream outcomes** (corrective; closed; no schema migration or portable format-version bump). B1 resolves a NULL-folder persistent agent's bot-folder episode scope; B2 round-trips `retention_class` (`hot|warm|cold|archive`) with legacy missing values importing fail-closed as `archive` and older readers refusing the new-shape bundle through the checksum; B3 corrects M030's acceptance scope and admission tests; B4 adds stable `episode:<id>` provenance within the existing 2 KiB/five-line cap; B5 returns distinct dream skip/success/failure outcomes with bounded safe logging. It also records Memory M029's 5-result slice as withdrawn because current `memory_search` defaults to 8. See [the M032 plan](../implementation/bots/032-autonomous-memory-correctness.md) and [closure record](../closure/bots/032-status.md).

## Milestones

**M015 — Owner context channel and bot memory primacy.** Split the bot's single
memory block into **Bot memory** (the bot's own project rows, first) and
**Owner context** (owner global rows, read-only, capped, second). Add a per-bot
`owner_context_enabled` flag, default on. Replace the header that calls every
item "Owner memory". Persist both parts in the run snapshot and show the split
in the disclosure. The bot's `memory_search` searches its own memory; owner
context is injected, not searched. No row is re-scoped.

**M016 — Bot-wake episodes, quotas and retention.** A completed `bot_wakes` row
writes one deterministic episode against the root agent and the bot's folder,
with the trigger, reason, outcome, tools and cost, capped at 4 KiB. A
maintenance pass rolls daily episodes into a summary node and demotes older
episodes to cold. A per-bot policy bounds memories, episodes, nodes and bytes.
Over-quota triggers consolidation and demotion, never deletion. The 180-day
memory eligibility rule stays as it is.

**M017 — Long-horizon bot memory evaluation.** A deterministic simulation of at
least 90 days and 1,000 wakes, with goal changes, failures, owner corrections,
contradictions, stale facts, multiple bots and a lead. It uses the production
composition and retrieval paths, a fake clock and no provider call. Metrics:
recall@k, MRR, stale-hit rate, contradiction resolution, abstention, context
bytes, latency, growth, duplicate rate, review load and cross-bot leakage. The
baseline is recorded before any tuning.

**M018 — Memory harness profiles and evaluation harness.** An immutable,
model-agnostic default profile plus a per-bot overlay with a bounded, validated
configuration space: retrieval weights, candidate limit, block and segment
budgets, owner-context cap, query-expansion flags, consolidation thresholds,
extraction cadence and episode cadence. The overlay is keyed to the connection
and model it was developed under. The bot has `enabled` (default 1) and
`paused` (default 0) controls. The run snapshot records the resolved profile,
version, model key and source. The Memory tab shows the current and previous
profiles, the model key, the last evaluation and the controls. No
self-modification of code.

**M019 — Autonomous memory harness development.** A default-on subsystem that
observes failure logs, proposes one to three bounded config changes, predicts
their effect, evaluates them in shadow mode on a held-out window, applies a
passing candidate **without owner approval**, monitors a canary window and
reverts automatically on regression. Each decision records the problem,
rationale, predicted effect, observed effect, model key and status. A standing
task group with a persistent lead and one work item per experiment manages the
work; the root applies because it owns the bot's harness. The bot sees a
bounded `## Harness development` section and a read-only `memory_harness_log`
tool. The owner can pause development (current harness stays active), disable it
(revert to the default) or roll back to the previous profile or the default.
No new scheduler, no approval queue and no code-level self-modification.

**M020 — Procedural memory and replay admission.** A playbook object with a
goal, preconditions, steps, evidence, version, status and success/failure
history. It is written only from verified experience, scoped to its agent,
retrieved by task similarity and admitted only after a replay or an equivalent
outcome check. Promotion to a parent or the owner is an explicit proposal. No
shared team playbook.

**M021 — Memory write-path unification (corrective).** Each run gets exactly
one model-facing memory-write tool: an autonomous bot's main agent writes active
via `memory_remember`; a persistent agent under an autonomous bot writes active
in its own folder; a non-autonomous bot proposes via `memory_propose` or
quarantines; an ephemeral agent has none. The brief, catalog description and
handler result agree. No schema and no new memory-write tool.

## How autonomous development works

1. **Observe.** The subsystem reads the M017/M018 evaluation artifacts, run
   snapshots, extraction diagnostics and memory tool activity. It groups
   failures by problem key.
2. **Propose.** It creates a candidate config diff with a rationale, a predicted
   effect and the model key. It stores a candidate and a SIM-style edit record.
3. **Evaluate.** It runs the candidate against the base on a held-out window.
   A regression on a hard metric rejects it automatically.
4. **Apply.** A passing candidate becomes active automatically. The previous
   profile is kept as `previous`.
5. **Canary.** The subsystem watches the next bounded window. A regression
   reverts to `previous` or the default and marks the edit `reverted`.
6. **Keep.** A clean canary marks the edit `kept` and the profile `active`.
7. **Record.** The bot sees a bounded summary; the owner sees the full record.

The loop runs on the existing bot maintenance pass and the standing group's
wakes. It is budgeted and off the chat/wake hot path. It does not run while
development is disabled or paused, while memory is globally paused, or while
the bot has no remaining budget.

## Settings and controls

| Control | Default | Effect |
|---|---|---|
| `memory_harness_development` | 1 | 0 disables development and resolves the bot to the default harness; the developed profile is retained but inactive |
| `memory_harness_development_paused` | 0 | 1 stops new experiments and applications; the current active harness stays in use |
| Rollback to previous | — | Restores the previous active profile after a compatibility check |
| Rollback to default | — | Resolves the bot to the immutable default |

Re-enabling after a disable restores the last active profile only after a
model-key and evaluation compatibility check; otherwise the bot starts from the
default. The owner never approves an individual change.

## Sequencing and gates

1. ADR-0031 is accepted. M015, M016, M017 and M021 can start.
2. M015 and M016 may run in parallel; M021 may run in parallel with both.
3. M017 starts as soon as M015/M016 interfaces are frozen; it is the gate for
   M018.
4. M018 cannot start until M017 records a baseline. A profile without a
   benchmark is not evaluable.
5. M019 cannot start until M018 has a default profile, a resolver, the
   model-key controls and an evaluation runner.
6. M020 can start after M016 and M017; it does not depend on M019.
7. No milestone may change `MEMORY_RETRIEVAL_VERSION`, enable hybrid retrieval
   or start M014. A recorded M004 miss remains a separate decision.
8. Auto-apply is limited to M018's config space and the bot's own memory writes.
   Code, schema, tools, permissions and scope are never auto-applied.

## User-visible exit / risks

The owner can see two memory sections in a bot's context, turn owner context off
for one bot, inspect the bot's own episodes and playbooks, set a per-bot
retention policy, see the active and previous harness, the model key and the
decision log, pause development, disable it, or roll back. The default profile
is always available; a bot never loses memory because a profile failed. The bot
sees the bounded decision log so it can reason about what has worked.

Primary risks: auto-apply degrading a bot before the canary catches it; a model
change discarding accumulated tuning; the model still conflating owner context
with its own memory; episode growth and quota churn; a benchmark that does not
represent real work; overfitting a profile to one workload; metric gaming;
evaluation cost; a playbook that encodes a wrong lesson; and active own-memory
writes storing a wrong fact. The plans treat the two-section framing, the
model-keyed resolver, the canary, the automatic rollback, the held-out
evaluation and replay admission as gates, not polish.

## What this roadmap does not authorize

- Code-level self-modification, model-authored schema, or a bot editing its own
  prompts, tools or permissions.
- Auto-apply outside M018's bounded config space or outside the bot's own memory.
- A cross-model harness transfer without an explicit evaluated experiment.
- An external memory service, a vector database or a mandatory embedder.
- A shared team memory or cross-agent retrieval without an explicit promotion.
- Deleting, re-scoping or rewriting an owner memory row.
- Memory in the shared VM, in deep research, or in an incognito chat.
- A retrieval-version change or enabling M014.
