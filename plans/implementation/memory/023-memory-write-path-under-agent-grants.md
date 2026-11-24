# Memory M023 — Memory write path under agent grants (corrective)

Status: **ready**. [ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md)
accepted 2026-11-23. Repository baseline `07e4f87`, schema 51. No schema.
Source roadmap: [bot-memory roadmap](../../subsystems/bot-memory-roadmap.md).
Corrective of: [M021](021-memory-write-path-unification.md).
Related: [M019](019-self-improving-memory-harness.md), ADR-0027.
Research: [2026-11-24 memory line gap review](../../research/2026-11-24-memory-line-gap-review.md).
Primary class: correctness.

## 1. Objective

Make the effective memory-write mode derive from the same final allowlist the
run actually uses. A persistent agent whose grant list omits the write tool must
resolve to `None`, and the brief, description, dispatch and tool result must all
name the same path.

## 2. Readiness and dependencies

HARD: M021 implemented (the shared predicate, run-level filter and description
specialization exist).

INTERFACE: `memory_write_mode`, `ToolSet::restrict_to`, the agent's
`tools_json` allowlist, the bot wake brief and the run's tool state.

SOFT: none.

OPERATIONAL: the agents, bots::brief and memory server suites.

## 3. Inspected current-state evidence

- `memory_write_mode` returns `Active` for the main agent and every persistent
  agent under an autonomous bot, without consulting the agent's tool list
  (`crates/eggui-server/src/agents.rs:103-136`).
- The run-level filter removes the non-selected write tool
  (`crates/eggui-server/src/main.rs:6078-6098`) and is applied before the run's
  tool state is stored (`:14899-14903`). The description specialization reads
  `tool_state.memory_write_mode` (`:6091-6105`, `:15395`).
- The generated `Harness engineer` lead is created with `tools_json` containing
  only `memory_harness_log`
  (`crates/eggui-store/src/memory_harness_development.rs:312-325`), yet the
  predicate resolves it to `Active`.
- `ToolSet::restrict_to` is the existing "remove only" attenuation
  (`crates/eggui-server/src/tools/mod.rs:192-207`).
- The wake brief names the tool from the mode
  (`crates/eggui-server/src/bots/brief.rs:43-58`, `:144-161`).

## 4. Invariants and non-goals

Invariants:

- One run sees at most one memory-write tool, and the brief, description and
  result name only a tool present in the final set.
- The mode is a pure function of the agent identity, the bot's autonomy flag and
  the final effective allowlist. There is no second predicate.
- An allowlist can only remove; no grant path widens the scope.
- An ephemeral agent still has none; a cross-scope write is still refused.
- No schema and no new write tool.

Non-goals:

- Changing the M021 identity matrix for the ordinary case.
- Granting the Harness engineer a write tool it does not need.
- Auto-approving a write, changing evidence rules or adding a memory kind.

## 5. Expected changes

- Change the order in the dispatch path: resolve the `ToolSet`, apply the
  agent's own allowlist with `restrict_to`, apply the memory write filter, then
  compute `memory_write_mode` against the final set. Store that value in
  `ToolRunState` and pass it to the brief and description specialization.
- Provide one helper, for example
  `effective_memory_write_mode(state, agent, &tool_set)`, that returns the
  identity mode only when the corresponding tool is present in the set, else
  `None`. The handler keeps its own scope and evidence checks.
- If the mode is `None`, the brief says "This run has no memory-write tool" and
  the description specialization is a no-op.
- Add a test that the generated `Harness engineer` run resolves `None` and its
  brief/instructions do not claim a write path.
- Add the full matrix to the existing test: autonomous root, autonomous lead
  with the tool, autonomous lead without it, non-autonomous root, non-autonomous
  persistent, ephemeral.

## 6. Ordered work packages

1. **Helper.** Add the effective-mode helper and unit-test the matrix.
2. **Order.** Apply the agent allowlist before the memory filter and compute the
   mode from the final set.
3. **Brief and descriptions.** Use the effective mode everywhere; test the
   no-tool text.
4. **Harness engineer.** Assert its run has no write tool and no claim.
5. **Docs.** State the final-set rule in `architecture/memory.md` and
   `architecture/agents.md`.

## 7. Crash, cancel, error and concurrency semantics

The mode is computed once at dispatch from an immutable set; a concurrent grant
change affects the next run, not the one in flight. No new write. A failed agent
lookup yields `None`, the safe default. The handler still revalidates scope and
lifetime at call time.

## 8. Migration and compatibility

No schema. Existing runs keep their recorded snapshot and tool set. A run that
previously advertised a write tool it did not have now advertises none; no row
is rewritten. The owner's manual rollback and the autonomy toggle are unchanged.

## 9. Focused tests

- The six-row identity/grant matrix.
- The Harness engineer resolves `None` and its brief names no write tool.
- An autonomous lead with the tool in its allowlist resolves `Active` and the
  tool is present.
- An autonomous lead without the tool resolves `None`; a hallucinated call gets
  the existing `memory_scope_forbidden` error.
- A non-autonomous root still gets `memory_propose`; a non-autonomous persistent
  agent still quarantines.
- The description and brief never mention a tool absent from the set.

## 10. Broad tests and verification commands

```sh
cargo test --offline -p eggui-core -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui agents -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui bots::brief -- --test-threads=1
cargo test --offline -p eggui-server --bin eggui memory -- --test-threads=1
cargo clippy --offline -p eggui-store -p eggui-server --all-targets -- -D warnings
npm --prefix web run check
```

## 11. Documentation

`architecture/memory.md` and `architecture/agents.md` state that the write
mode is resolved after the final allowlist and that a grant list can only remove
a write path.

## 12. Acceptance criteria

1. The mode and the final tool set agree for every identity/grant row.
2. The Harness engineer has no write tool and no write claim.
3. The brief, description and result name only the present tool.
4. No schema, no new tool and no scope widening.
5. The focused and broad gates pass.

## 13. Stop conditions

Stop if the mode must be computed before the final set for a documented reason;
re-scope rather than keep two sources of truth. Stop if the change would grant a
tool to an agent whose allowlist omits it.

## 14. Closure and handoff

Closure record: `plans/closure/memory/023-status.md` with the matrix, the
Harness engineer evidence and the brief/description texts. Handoff: M019's
generated lead is truthful after this plan; M022 does not depend on it.
