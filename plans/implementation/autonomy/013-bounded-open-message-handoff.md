# A013 — A bounded open-message handoff and a refusal that leaves no run

Status: **ready** (2026-12-03), planning only; nothing here is implemented. No schema,
no API, no event, no export change. Repository baseline `56e0bab` plus the uncommitted
Autonomy A012 working tree (schema 61). Preserve all of it.

Companion plan: [A012](012-delegated-handoff-legibility.md).
Companion research: [2026-12-01 audit](../../research/2026-12-01-bot-memory-delegation-and-tool-use-audit.md) (F1, F2).
Origin: the 2026-12-02 implementation review of the seven-milestone audit line (owner
session), finding 17, plus the two A012 addenda delivered with it.

Primary class: correctness of a delegation handoff, plus closure-record truth.

Source roadmap: [autonomy-roadmap](../../subsystems/autonomy-roadmap.md).
Applicable ADRs: [ADR-0036](../../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md)
(delegated budgets, which the refusal path touches),
[ADR-0025](../../adrs/ADR-0025-agent-hierarchy-slot-budgets-and-delegated-work.md).
Process: [planning process](../../003-planning-process.md) §5.

## 1. Objective

A012 gave the agent context named sections with their own bounds and made an
over-cap **required** section a refusal rather than a silent cut. Three things
followed from that and need correcting:

1. **The open-messages section is unbounded, and a large one refuses the parent's own
   run.** The section pushes every open internal message into a 6 KiB required cap
   with no bound of its own. A parent's question messages can reach that cap, and the
   parent's run is then refused before any provider call. The previous implementation
   kept at most 20 messages and cut the assembled context at 16 KiB, so this run of
   work introduced the failure it was correcting.
2. **An over-cap refusal still creates a run row.** A012's plan says a refusal "is
   refused with the section named and no run row is created" (§6 WP2) and names the
   same expectation in §9. The closure record admits the clause was not delivered,
   because the wake scheduler creates the run row before the context is assembled.
   The tree therefore contradicts both the plan and the architecture page.
3. **The §9 test for the twenty-long-message case does not exist**, and the closure
   record's requirement 1 PASS rests on a test that never builds a message section.
   The record also says the §9 authorization matrix has no dedicated test, which is
   not true of the tree it describes.

## 2. Readiness and dependencies

- **Hard:** none. A012 is implemented and closed.
- **Interface:** the section machinery A012 built — `assemble_agent_context`
  (`crates/eggui-server/src/agents.rs:2333`), `shorten_optional_agent_section`
  (`:2310-2331`) and the required/optional table in A012's §5.1.
- **Operational:** the tree is committed. `plans/003-planning-process.md` §5 wants
  implementation commits in a closure record, so this milestone's implementer commits
  the tree and cites that commit in the record.

## 3. Inspected current-state evidence

- The open-messages section (`crates/eggui-server/src/agents.rs:2523-2551`) lists
  every open non-answer message, reverses it to newest first, renders each as
  "- kind id: body", and pushes it as a **required** section with a 6 KiB cap
  (`:2545-2551`). There is no count bound and no per-message bound.
- Before A012 the same list was capped at 20 messages
  (`git show HEAD:crates/eggui-server/src/agents.rs:2472` — `.take(20)`) and the
  assembled context was cut at 16 KiB with a `[truncated]` marker
  (`HEAD:crates/eggui-server/src/agents.rs:2486-2492`).
- `assemble_agent_context` (`:2333-2365`) returns an error when a required
  section exceeds its cap, so the messages section can fail the whole assembly.
- The caller handles that error by emitting a run event
  (`crates/eggui-server/src/main.rs:16954`, the error arm at `:16963-16977`):
  `Failed { code: "agent_context_too_large", message }` — on a run row that already
  exists.
- The trigger is reachable: `ask_parent` stores a JSON body of the question, the
  options and the **context** (`crates/eggui-server/src/agents.rs:3505`), and the
  store accepts a body of up to 16,000 characters
  (`crates/eggui-store/src/agents.rs:1656-1658`). The handler bounds `question` to
  4,000 characters (`crates/eggui-server/src/agents.rs:3493-3498`) but bounds
  `context` not at all.
- The wedge is bounded, not permanent: `ask_parent` gives up after 30 minutes
  (`crates/eggui-server/src/agents.rs:3575-3601` — "The parent did not answer within
  30 minutes."), which closes the message and fails the item.
- A012's plan requires the opposite of what ships:
  `plans/implementation/autonomy/012-delegated-handoff-legibility.md:172` ("no run row
  is created") and `:211` ("starts no run").
- `architecture/agents.md:214-235` states the same: "an over-cap required section is
  refused as `agent_context_too_large`, never silently cut. The refusal happens
  before a provider call."
- The §9 focused test "a maximal goal, acceptance, blackboard, memory, playbook and 20
  long messages produce ≤ 32 KiB, keep `Instructions:`, the budget line and the newest
  messages, and name every omission"
  (`plans/implementation/autonomy/012-delegated-handoff-legibility.md:205-208`) has
  no implementation. A search of `crates/` for that shape returns nothing; the
  context tests build synthetic sections
  (`agent_context_required_overflow_is_named_and_refused`, `:6354`, and
  `agent_context_optional_caps_name_omissions_and_flow_unused_budget`, `:6378`).
- The closure record's requirement 1 cites
  `agent_context_optional_caps_name_omissions_and_flow_unused_budget` as its
  evidence (`plans/closure/autonomy/012-status.md:48`). That test never builds a
  message section, so it cannot show that a maximal context keeps the newest
  messages.
- The record's known limit states that "The §9 authorization matrix has no dedicated
  test" and that "a sibling refusal is not proven by an executable case in this tree"
  (`plans/closure/autonomy/012-status.md:95-98`). The tree has
  `read_task_result_enforces_assignee_ancestor_and_refusal_matrix`
  (`crates/eggui-server/src/agents.rs:6522`), which asserts self, ancestor, sibling
  ("outside your agent subtree"), unrelated, no-identity ("requires an agent
  identity"), running ("no readable completed result yet") and missing-result ("no
  stored result"). Only the root-as-reader case is unproven: the root is bound at
  `:6532` and not used.

### Why the original tests missed each defect

- **The unbounded section.** The context tests assemble synthetic sections; none
  builds a real message list, so the real list's size was never measured against its
  cap.
- **The run row.** The refusal test asserts that the *context* is refused and named.
  It does not assert that no run row exists, so the row's presence went unnoticed.
- **The authorization note.** The note was written before the matrix test landed and
  was never re-checked against the tree.

## 4. Invariants and non-goals

**Invariants.** A012's rule stands: a required section is refused by name rather than
silently cut. It now also stands that the open-messages section is **bounded by
construction**, so ordinary message volume never refuses a run, and that each
shortened message names what was omitted. A refusal creates **no run row**, and the
owner sees the refusal where the agent's work is visible. A child's question stays
open until it is answered or times out. The parent's other required sections are
unaffected by the volume of its messages. The 30-minute question timeout is
unchanged. `read_task_result`, the report wake line and the authorization matrix
are unchanged.

**Non-goals.** Reversing A012's refuse-rather-than-cut rule or its section caps.
Changing the 24 KiB / 8 KiB aggregates or the 32 KiB total. Changing the wake-reason
contract, the report close, `task_verify` or the task store. Changing the message
kinds or the message body's meaning. Adding a permanent retry or a queue for refused
parents.

## 5. Expected changes

### The open-messages section

- `crates/eggui-server/src/agents.rs`: the section takes a bounded number of the
  newest messages and bounds each message, so the rendered section fits its 6 KiB cap
  by construction. A message that does not fit is shortened with the same named
  marker style A012 uses for optional sections
  (`shorten_optional_agent_section`, `:2310-2331`), and the marker names the
  message and what was omitted. The section stays **required**: what changes is that
  it is bounded, not that it is optional.
- The rendered section keeps its current shape — newest first, one line per message,
  the same header — so a model that reads it today reads the same thing tomorrow.

### The `ask_parent` payload

- `crates/eggui-server/src/agents.rs`: the handler bounds the `context` field it
  stores, with the same 4,000-character bound the `question` field already has
  (`:3493-3498`), and says so in the tool's schema description. A child that sends
  more context is told that the context was truncated rather than silently losing
  it.

### The refusal

- The context assembly, or a pre-flight of it, happens **before the run row is
  created**. An over-cap refusal therefore leaves no run row, and the
  `Failed { code: "agent_context_too_large" }` event
  (`crates/eggui-server/src/main.rs:16963-16977`) is replaced by a refusal record
  the owner can see on the agent's work, with the section named.
- The refusal is not silent: the item or wake carries the named section and the
  reason, so an owner looking at a stalled agent sees why.

### Tests and records

- The §9 twenty-long-message test is written, at the level of the real builder.
- `plans/closure/autonomy/012-status.md`: requirement 1's PASS is corrected — the
  cited test does not build a message section — and the authorization-matrix known
  limit is replaced by the truth: six of the seven cases are asserted by
  `read_task_result_enforces_assignee_ancestor_and_refusal_matrix`, and only
  root-as-reader is unproven.

## 6. Ordered work packages

**WP1 — The open-messages section is bounded.**
Deliverable: a section built from twenty long messages fits its 6 KiB cap, keeps the
newest messages, and names every omission.

**WP2 — `ask_parent` bounds its context.**
Deliverable: the stored body cannot exceed the handler's declared bound, and a
truncated context is reported to the child rather than dropped.

**WP3 — A refusal creates no run row.**
Deliverable: after an over-cap refusal there is no run row for the attempt, the
refusal names the section, and the owner sees the refusal on the agent's work.

**WP4 — The §9 test exists.**
Deliverable: a maximal context with twenty long messages is ≤ 32 KiB, keeps
`Instructions:`, the budget line and the newest messages, and names every
omission — asserted through the real builder, not through synthetic sections.

**WP5 — The A012 record is corrected.**
Deliverable: requirement 1's evidence points at a test that shows what it claims,
and the authorization-matrix note names the test that exists and the one case that
does not.

WP1 and WP2 change the message budget; WP3 changes the refusal path. They are
independent of each other. WP4 depends on WP1. WP5 depends on nothing but the tree.

## 7. Crash, cancel, error and concurrency semantics

- The refusal is terminal for that run attempt: no provider call, no run row, no
  event, no partial state. The agent's wake settles as refused with the named
  section.
- A child waiting on `ask_parent` is unaffected by the parent's refusal. The
  question stays open until it is answered or the 30-minute timeout closes it
  (`crates/eggui-server/src/agents.rs:3575-3601`), and the timeout path closes the
  message and fails the item exactly as it does now.
- Cancellation during assembly behaves as it does today: the run stops, and the
  refusal path is not a cancellation path.
- Two agents' message volumes are independent. One parent's large question set does
  not change another parent's context.

## 8. Migration and compatibility

None. No schema, no migration, no export change, no event schema change. The
`agent_context_too_large` code stays, but it is now a refusal record rather than a
failed run event, so anything that reads run events for that code is affected and
must be checked.

## 9. Focused tests

- Twenty long open messages produce a section within its 6 KiB cap that keeps the
  newest messages and names every omission, and the assembled context is ≤ 32 KiB
  and keeps `Instructions:` and the budget line.
- A message that does not fit is shortened with a named marker; the marker names the
  message and the omitted bytes.
- An over-cap context is refused by name and leaves **no run row**; the assertion is
  on the runs table, not only on the error message.
- A question whose context exceeds the handler's bound is stored within the bound and
  the child is told the context was truncated.
- The refusal does not disturb a waiting child: the question stays open until the
  timeout, and the timeout still closes it and fails the item.
- The existing A012 tests stay green:
  `agent_context_required_overflow_is_named_and_refused`
  (`crates/eggui-server/src/agents.rs:6354`),
  `agent_context_optional_caps_name_omissions_and_flow_unused_budget` (`:6378`),
  `task_result_projection_is_bounded_and_counts_omissions` (`:6427`),
  `report_wake_names_result_shape_and_reader_only_for_non_minimal_reports`
  (`:6444`),
  `read_task_result_enforces_assignee_ancestor_and_refusal_matrix` (`:6522`).

**Why the earlier suite missed these.** The new tests must build a **real** message
list through the builder, and the refusal test must assert on the **runs table**, not
on a returned error.

## 10. Broad tests and verification commands

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server -- --test-threads=1
cargo test -p eggui-store -- --test-threads=1
```

The autonomy browser spec is not required by this plan: the change is server-side and
has no new rendered surface. A012's own record notes that its browser spec was not
run; this plan does not claim it either.

## 11. Docs

- `architecture/agents.md:214-235`: the section table gains the message bound and
  says that the refusal creates no run row.
- `plans/closure/autonomy/012-status.md`: the two corrections in WP5.
- `plans/closure/autonomy/013-status.md`: this plan's own closure record.
- `plans/subsystems/autonomy-roadmap.md` and `plans/registry.md`: A013's status
  when it closes.

## 12. Acceptance

1. Twenty long open messages produce a context within the 32 KiB total that keeps
   the child's instructions, the budget line and the newest messages, and names every
   omission.
2. The message section is bounded by construction, so ordinary message volume never
   refuses a run.
3. An over-cap refusal creates no run row, names the section, and is visible on the
   agent's work.
4. `ask_parent` bounds its stored context and says so when it truncates.
5. The 30-minute question timeout, the report close, the wake-reason contract and
   `task_verify` are unchanged.
6. `read_task_result`'s authorization behaviour is unchanged, and the record names
   the test that proves six of the seven matrix cases and the one case that remains
   unproven.
7. The A012 closure record's requirement 1 cites a test that shows what it claims.
8. The full Rust gate passes.

## 13. Stop conditions

- Stop if bounding the message section would require making it optional. A012's
  refuse-rather-than-cut rule stands.
- Stop if moving the refusal ahead of the run row would change the wake scheduler's
  settlement semantics. The plan changes where the context is assembled, not how a
  wake settles.
- Stop if the `ask_parent` context bound would make a legitimate question unusable.
  The bound is a decision to record, not a silent truncation.
- Stop if the record corrections would require changing a verdict on an A012 item
  this plan does not touch.

## 14. Closure evidence and handoff

Record the implementation commits, a requirements-to-evidence matrix for §12, the
exact commands and their results, the corrected A012 record text and the refusal
evidence in `plans/closure/autonomy/013-status.md`. Update the autonomy roadmap
and the registry.

Handoff: the refusal path is now visible on the agent's work rather than in a run
event. The owner console and the task-group export show agent items; if either
renders the `agent_context_too_large` code from a run event, it must be updated to
read the refusal record instead. This plan does not change that surface itself; it
names the dependency.
