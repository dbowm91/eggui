# Bots M025 — Triage the pets spec failure against the base commit

Status: **ready** (2026-12-03), planning only; nothing here is implemented. No schema,
no API, no event, no export change. Repository baseline `56e0bab` plus the
uncommitted seven-milestone working tree (schema 61). Preserve all of it.

Companion plan: [Bots M024](024-surface-run-budgets.md) (the milestone whose budget
widening is one of the two hypotheses under test).
Companion research: [2026-12-01 audit](../../research/2026-12-01-bot-memory-delegation-and-tool-use-audit.md) (F4).
Origin: the 2026-12-02 implementation review of the seven-milestone audit line (owner
session), finding 18, recorded there as an untriaged risk rather than a defect.

Primary class: verification — a failure in the browser suite that has never been
attributed.

Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
Applicable ADRs: [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(the run budget M024 widens on the autonomous surfaces),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md).
Process: [planning process](../../003-planning-process.md) §5.

## 1. Objective

One of the eight failures in the full browser suite,
`web/e2e/pets.spec.ts`'s `the chat window shows the history of the bot and scrolls
through it` (`:400`), was never triaged against the base commit. The other seven
were reproduced at `56e0bab` or live in components this line does not touch; this one
was not, because the base run exceeded the reviewer's command window.

Until it is triaged, the suite's failure list cannot be described honestly, and one
of the two hypotheses stays open:

- **Pre-existing.** The failure is in the base tree too, and the eight-failure list is
  complete as it stands.
- **A regression of this line.** The most plausible source is M024, which gave bot
  wakes and delegated agent runs the Thorough profile — 60 provider requests, 50 tool
  calls, 20 searches, 30 fetches and a 600-second deadline — where they had Standard's
  16, 14, 6, 8 and 180 seconds. The observed failure mode is the composer's Send
  button staying disabled, that is, a run that never settled.

The second hypothesis cannot be dismissed on the current evidence: M024's
`resolve_run_surface` keeps an owner chat inside a bot conversation on the **Chat**
profile, so the widened envelope does not obviously reach this run — but "not
obviously" is not a triage.

**This plan triages. It does not fix.** If the verdict is a regression, the fix is a
new numbered corrective plan that references this one, per the process.

## 2. Readiness and dependencies

- **Hard:** none.
- **Interface:** the mock provider fixture the pets specs use
  (`web/e2e/test-config.ts` and the spec's own provider setup).
- **Operational:** the owner's dev server occupies port 4173 and must not be
  disturbed. The triage runs on **alternate ports** (4273 for the base worktree,
  4274 for the working tree) and must not reuse the owner's data directory.

## 3. Inspected current-state evidence

- The failing test is `web/e2e/pets.spec.ts:400`,
  `the chat window shows the history of the bot and scrolls through it`. It creates
  a bot, binds a model, sends six numbered questions in a loop and waits for six
  assistant answers; the suite's 300-second test timeout expires first.
- The recorded symptom is the composer's Send button staying disabled, which is the
  shape of a run that never reached a terminal state.
- The other seven failures are attributed in
  `plans/closure/chat/012-status.md`'s failure table: the A004 delegation-cycle
  spec, the A007 queue-actions spec, the bots model-binding spec, the
  foundation context-label spec, and the three chart and widget axe specs. Each was
  reproduced at `56e0bab` or lives in a component this line does not touch.
- The full-suite tally is 172 passed, 8 failed, 1 skipped.
- M024's budget change is recorded in
  `plans/implementation/bots/024-surface-run-budgets.md` and in
  `plans/closure/bots/024-status.md`: the Thorough profile for bot wakes and agent
  runs, Standard for an ordinary chat, the exhaustive profile for deep research.

### Why the original work missed it

The eight failures were classified in one pass, and seven were reproduced at base
within the command window. The eighth was recorded as "untriaged at base (the base run
exceeded my command window)" rather than being given its own procedure. The
classification is therefore honest but incomplete, and an incomplete classification
cannot support a claim that the remaining failures are pre-existing.

## 4. Invariants and non-goals

**Invariants.** The verdict is produced by running the spec, not by reading it. The
base reproduction uses the base commit's own code, its own build and its own data
directory. The two runs use the same fixture, the same provider and the same timeout.
The verdict names the milestone that owns the failure, or says that none does.

**Non-goals.** Changing the spec, its timeout or its expectations to make it pass.
Widening a budget. Changing M024. Re-running the whole suite; the triage is one
spec. Changing the owner's dev server, its port or its data directory.

## 5. Expected changes

- A recorded triage, not a code change: the commands, the outputs, the base result,
  the working-tree result and the verdict, in
  `plans/closure/bots/025-status.md`.
- If the verdict is **pre-existing**, the eight-failure list in
  `plans/closure/chat/012-status.md` becomes complete and its attribution stands;
  no code changes.
- If the verdict is a **regression**, a new numbered corrective plan is written that
  references this plan and the milestone that owns the defect, and the affected
  closure record is corrected to say the failure is not pre-existing.
- If the verdict is **flaky or provider-timing**, the spec's attribution is recorded
  as such, with the evidence, and the suite's failure list is annotated.

## 6. Ordered work packages

**WP1 — Prepare a base checkout.**
Deliverable: a clean worktree at `56e0bab` with its own build and its own data
directory, served on port 4273. The owner's 4173 server is untouched.

**WP2 — Run the spec at base.**
Deliverable: the pets spec's history test is run at base with the same fixture and
timeout, and its output is captured. A run that does not finish inside the timeout is
recorded as **not reproduced at base within the window**, which is not a verdict.

**WP3 — Run the spec on the working tree.**
Deliverable: the same spec is run alone against the working tree on port 4274, with
the same fixture, and its output is captured.

**WP4 — Compare and attribute.**
Deliverable: a verdict — pre-existing at base, a regression of this line (with the
milestone named), flaky, or provider-timing — with the evidence that supports it.

**WP5 — Record the consequence.**
Deliverable: the closure record states the verdict; if it is a regression, the new
corrective plan exists and the affected closure record is corrected.

## 7. Crash, cancel, error and concurrency semantics

- The triage runs one spec at a time. Running it alongside the owner's server or
  against a shared data directory would contaminate the result.
- A provider or network failure during the triage is recorded as such, not as a
  verdict. The mock provider fixture exists so that this failure mode does not
  happen.
- If the base worktree cannot be built in the available time, the plan stays open. A
  partial run is not a triage.

## 8. Migration and compatibility

None. This plan changes no schema, no code, no API, no event and no export.

## 9. Focused tests

The spec under triage is the test:
`web/e2e/pets.spec.ts`'s `the chat window shows the history of the bot and scrolls
through it` (`:400`), run at base and on the working tree with identical fixtures.

**Why the earlier suite missed it.** The triage is not a new assertion; it is the same
spec run in two trees with the result written down.

## 10. Broad tests and verification commands

The two runs must not share a checkout, a server, a database or a mock provider, so
the base run gets its own detached worktree and its own port set. The base commit is
`56e0bab1bcf48278706000de16bceaee01539532`, and the scratch worktree follows the
repository's existing `/private/tmp/eggui-wt-*` convention.

```bash
# 1. A detached worktree at the base commit.
git -C /Users/davidbowman/projects/eggui worktree add --detach /private/tmp/eggui-wt-base-56e0bab 56e0bab

# 2. Base run: app 4273, mock provider 4274, widget 4275, fixture plugin 4276.
cd /private/tmp/eggui-wt-base-56e0bab
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web ci
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run build
cd web
EGGUI_E2E_PORT=4273 EGGUI_MOCK_PROVIDER_PORT=4274 EGGUI_WIDGET_PORT=4275 \
EGGUI_FIXTURE_PLUGIN_PORT=4276 EGGUI_E2E_DATA_DIR=target/e2e-data-base \
EGGUI_E2E_CONFIG_DIR=target/e2e-config-base \
npx playwright test e2e/pets.spec.ts

# 3. Working-tree run: a second port set, 4277-4280, and its own data directory.
cd /Users/davidbowman/projects/eggui
PATH=/opt/homebrew/opt/node@22/bin:$PATH npm --prefix web run build
cd web
EGGUI_E2E_PORT=4277 EGGUI_MOCK_PROVIDER_PORT=4278 EGGUI_WIDGET_PORT=4279 \
EGGUI_FIXTURE_PLUGIN_PORT=4280 EGGUI_E2E_DATA_DIR=target/e2e-data-worktree \
EGGUI_E2E_CONFIG_DIR=target/e2e-config-worktree \
npx playwright test e2e/pets.spec.ts

# 4. Remove the scratch worktree.
git -C /Users/davidbowman/projects/eggui worktree remove /private/tmp/eggui-wt-base-56e0bab
```

Port 4173 and the 4174-4176 defaults belong to the owner's dev server and are left
alone, so each run takes a distinct four-port set and its own data and config
directory. The base run compiles the server from the base commit, so budget the
build; and if the lockfile at that commit does not match its `package.json`, use
`npm --prefix web install` instead of `ci`.

Both runs must see identical fixtures — the same spec file, the same seed and the
same seeded data directory — otherwise the comparison proves nothing. The
implementer records the exact invocation, the server command and the resulting
output for both runs in the closure record, and states whether the failure
reproduces at base.

## 11. Docs

- `plans/closure/bots/025-status.md`: the triage record.
- `plans/closure/chat/012-status.md`: the failure table's entry for the pets spec,
  which is the list the seven milestones' closure records share.
- `plans/subsystems/bots-roadmap.md` and `plans/registry.md`: M025's status when
  it closes.

## 12. Acceptance

1. The pets spec has been run at base `56e0bab` and on the working tree, with the
   same fixture, the same provider and the same timeout, and both outputs are
   recorded.
2. The verdict is one of: pre-existing at base; a regression of this line, with the
   milestone named; flaky; provider-timing. It is not "untriaged".
3. If the verdict is a regression, a new numbered corrective plan exists that
   references this one and names the owning milestone, and the affected closure
   record has been corrected.
4. The owner's dev server on port 4173 and its data directory were not disturbed.
5. No spec, timeout or expectation was changed to produce the verdict.

## 13. Stop conditions

- Stop if the base run does not complete: the verdict is then "not reproduced at base
  within the window" and the plan stays open. Do not infer a verdict from a partial
  run.
- Stop if the two runs cannot be made comparable — different provider, different
  fixture or different timeout. The comparison is the deliverable.
- Stop if the owner's server would have to be stopped to free the port. Use an
  alternate port instead.
- Stop if reproducing the failure at base turns out to require a code change. That
  is a different task and needs its own plan.

## 14. Closure evidence and handoff

Record the worktree path, the server command, the port, the exact test command, both
outputs, the elapsed time, the verdict and its evidence in
`plans/closure/bots/025-status.md`. Update the bots roadmap and the registry, and
the shared failure table in the chat M012 closure record.

Handoff: if the verdict is a regression, the new corrective plan is the handoff and
this plan closes with the verdict recorded. If the verdict is pre-existing, the
seven-milestone line's own closure records need no change and the suite's failure
list is complete.
