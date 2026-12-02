# Tools M004 — Disclosure on every fetch path, and truth in the Tools closure records

Status: **ready** (2026-12-03), planning only; nothing here is implemented. No schema,
no API, no event, no export change. Repository baseline `56e0bab` plus the uncommitted
Tools M002/M003 working tree (schema 61). Preserve all of it.

Companion plans: [Tools M002](002-tool-result-integrity.md),
[Tools M003](003-concurrent-tool-execution.md).
Companion research: [2026-12-01 audit](../../research/2026-12-01-bot-memory-delegation-and-tool-use-audit.md) (F3).
Origin: the 2026-12-02 implementation review of the seven-milestone audit line (owner
session), findings 1, 11 and 12.

Primary class: correctness and trust, plus closure-record truth.

Source roadmap: [tools-roadmap](../../subsystems/tools-roadmap.md).
Applicable ADRs: [ADR-0009](../../adrs/ADR-0009-adaptive-web-search-budgets-and-search-subagent.md)
(the run budget whose semantics are unchanged),
[ADR-0024](../../adrs/ADR-0024-owner-tool-catalog.md) (the catalog this extends).
Process: [planning process](../../003-planning-process.md) §5 — corrective work is a new
numbered plan referencing the original and why the original tests missed the defect.

## 1. Objective

Two things, one plan, because both are the same defect class seen from two sides: a
tool result that does not say what it left out.

1. **Behaviour.** The single-URL `web_fetch` path still cuts the source text without a
   marker. A model reading that payload cannot tell that the page body was truncated,
   so it may cite or reason about text it never received. Tools M002 exists to remove
   exactly this; it removed it everywhere it looked.
2. **Records.** Two closure records state things that are not true of the tree they
   describe, so a later plan would be opened to write documentation that already
   exists, and one record's deviation claim is contradicted by the code it cites.

## 2. Readiness and dependencies

- **Hard:** none. Tools M002 and M003 are implemented and closed-with-notes; this plan
  corrects both.
- **Interface:** the `bounded_tool_payload` / `truncate_payload` helpers M002
  introduced (`crates/eggui-server/src/main.rs:8215`, `:8260`).
- **Operational:** the tree is uncommitted. `plans/003-planning-process.md` §5 wants
  implementation commits in a closure record, so the implementer commits the tree
  before the record is written, or the record says "commit pending" as its seven
  siblings do.

## 3. Inspected current-state evidence

- `compact_tool_payload` (`crates/eggui-server/src/main.rs:10301-10309`) ends with
  `body.chars().take(12_000)` and adds no marker. It is the only model-facing
  payload builder with a bare cut.
- `persist_fetched_source` returns that body (`:11400`), and the single-URL fetch
  branch (`:15033-15067`) appends it to the payload as-is:
  `payload.push_str(&format!("\n--- {url} ---\n{body}"))`.
- The multi-URL branch marks its own cut instead (`:15096-15135`):
  `truncate_payload(&body, per_url_chars)`, which appends an ellipsis.
- The outer bound `bounded_tool_payload(payload, MAX_TOOL_PAYLOAD_CHARS, WEB_FETCH_TOOL_PAYLOAD_HINT)`
  (`:15158`, limit `12_000` at `:94`) then bounds the **joined** payload and reports
  only that bound's own numbers. The page-text omission is never named, and the
  `<<<END SOURCE TEXT>>>` fence of the inner payload is itself cut away.
- The research fan-out cuts each bundle with `truncate_payload` (`:10031-10034`), a
  bare ellipsis with no counts, before the joined message receives the outer marker. Two
  disclosure vocabularies therefore reach the model, which is what
  `plans/closure/tools/002-status.md`'s deviation 2 claimed did not happen.
- `architecture/tools.md:76-87` contains the section `## Execution classes`, with the
  `Exclusive`/`ConcurrentRead` split, the barrier rule, the four-call bound and the
  reservation rule. `plans/closure/tools/003-status.md`'s deviation 6 states that this
  section does not exist and that a case-insensitive search across `architecture/`
  "returns no match".
- `MODEL_FACING_TOOL_PAYLOAD_BRANCHES` (`:8240-8257`) lists `web_search`,
  `knowledge_brief`, `web_fetch` and `memory_search`;
  `assert_tool_payload_branch_truncation("web_fetch")` (`:30448`) asserts that the
  `web_fetch` **branch** discloses a cut.

### Why the original tests missed the defect

M002's payload tests drive `bounded_tool_payload` directly through the branch
registry. The registry describes *branches that call the bounded helper*. The
single-URL fetch path does not call it on the source body — it calls
`compact_tool_payload`, which has its own limit and no marker. The branch test
therefore proved the outer bound was sound and never exercised the inner cut, and
the closure record's item 1 PASS was scoped to `execute_tool_calls_sequential` and the
research builders, which is why it never saw this path.

## 4. Invariants and non-goals

**Invariants.** A payload that omits part of a source says so, in one vocabulary, and
the statement is about the source the model is reading. The outer bound never reports
a joined payload as complete while an inner cut is unmentioned. A disclosure never
changes the stored source, the fetch budget, the research deadline or the run's
success or failure. A fetch failure stays a tool result, not a run failure.

**Non-goals.** Changing the 12,000-character limit or the 8 KiB memory bound. Making
`web_fetch` concurrent — M003's deviation 2 recorded that it must stay
`Exclusive`. Changing what the research fan-out fetches or how its per-bundle budget
is divided. Touching any other tool's payload, the catalog, the dispatch table or the
budget classes.

## 5. Expected changes

### Code

- `crates/eggui-server/src/main.rs`:
  - `compact_tool_payload` stops cutting silently. It reports how many characters of
    the source text it kept and how many it dropped, in the same marker vocabulary
    `bounded_tool_payload` uses, and it says how to get the rest.
  - The single-URL branch (`:15033-15067`) writes the body through the same
    disclosure, so the outer bound sees a body that is already honest about its own
    cut.
  - The research fan-out's per-bundle cut (`:10031-10034`) uses the same vocabulary
    as every other cut, or is left alone and recorded as a second, deliberate
    vocabulary. The plan's default is one vocabulary; the implementer may keep the
    bare ellipsis only if the record correction in WP3 states that as the shipped
    behaviour.
  - `MAX_TOOL_PAYLOAD_CHARS` (`:94`) is unchanged.

### Records

- `plans/closure/tools/002-status.md`: deviation 2 is corrected. As written it
  claims exactly one marker appears; two cut styles reached the model. The corrected
  entry states what was true at closure and what this plan changes.
- `plans/closure/tools/003-status.md`: deviation 6 is corrected. The section exists
  at `architecture/tools.md:76-87`; the entry is replaced with a pointer to it.
- Both records keep their original verdict wording for anything this plan does not
  change, and gain a line naming this plan as the corrective.

### Docs

- `architecture/tools.md` gains one sentence, if the disclosure vocabulary is not
  already stated, naming the rule that a cut source text names its own omission.

## 6. Ordered work packages

**WP1 — The single-URL fetch body discloses its cut.**
Change `compact_tool_payload` and its single caller. Deliverable: a single-URL fetch
of a page longer than the bound returns a payload that states the kept and dropped
character counts and how to obtain the rest, and the stored
`content_snapshot` is unchanged.

**WP2 — One disclosure vocabulary.**
Replace the bare ellipsis on the research fan-out's per-bundle cut with the shared
marker, or record the decision not to. Deliverable: a model reading any cut payload
sees one form of omission statement.

**WP3 — The Tools closure records state what is true.**
Correct `002-status.md` deviation 2 and `003-status.md` deviation 6, and add the
pointer to this plan in both. Deliverable: no sentence in either record is
contradicted by the tree.

Each package is independently verifiable and lands in order; WP2 and WP3 do not
depend on WP1's code.

## 7. Crash, cancel, error and concurrency semantics

- A cut is presentational. The persisted source row and its `content_snapshot` are
  written before the model-facing body is built and are unaffected by the cut.
- A fetch that fails, times out or is cancelled is unchanged: it is still a tool
  result carrying an error, and the run continues.
- The disclosure adds characters to the payload, so the outer bound still applies.
  The inner marker must fit inside the outer limit the same way
  `bounded_tool_payload`'s own marker does
  (`bounded_tool_payload_counts_the_marker_inside_the_limit`, `:30407`).
- `web_fetch` stays `Exclusive`; no concurrency change and no batch interaction.

## 8. Migration and compatibility

None. No schema, no migration, no export change, no API change, no event change. The
model-facing text of a truncated fetch result changes; nothing else does.

## 9. Focused tests

- A single-URL fetch whose source text exceeds the bound returns a payload that
  contains the omission statement, with the kept and dropped counts, and does not
  contain the source text's missing remainder.
- A single-URL fetch whose source text fits returns a payload identical to today's.
- The outer bound never reports the joined payload as complete while the inner cut
  was unmentioned.
- The multi-URL branch still marks its cut and still divides its budget the same way.
- The research fan-out's cut uses the shipped vocabulary (or the recorded one).
- The existing M002 suite stays green: `multi_url_payloads_are_truncated_with_a_marker`
  (`:30358`), `bounded_tool_payload_exact_fit_is_unchanged` (`:30367`),
  `bounded_tool_payload_one_over_is_marked` (`:30376`),
  `bounded_tool_payload_preserves_multibyte_scalars` (`:30387`),
  `bounded_tool_payload_prefers_a_sufficient_line_boundary` (`:30398`),
  `bounded_tool_payload_counts_the_marker_inside_the_limit` (`:30407`),
  `memory_search_tool_payload_truncation_is_disclosed` (`:30452`).

**Why the earlier suite missed this.** The new test must drive the *single-URL branch*,
not the helper. A test that calls `bounded_tool_payload` directly cannot fail on this
defect, which is exactly what happened.

## 10. Broad tests and verification commands

```bash
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server -- --test-threads=1
cargo test -p eggui-store -- --test-threads=1
```

No browser gate: the change is server-side text. The M003 browser evidence stays
valid.

## 11. Docs

- `architecture/tools.md`: one sentence on the disclosure rule, if it is not already
  stated in the `## Execution classes` section.
- `plans/closure/tools/002-status.md`, `plans/closure/tools/003-status.md`: the
  corrections in WP3.
- `plans/subsystems/tools-roadmap.md` and `plans/registry.md`: M004's status when
  it closes.

## 12. Acceptance

1. A single-URL `web_fetch` of an over-long page returns a payload that names the
   omission, the kept count and the dropped count, and how to get the rest.
2. No model-facing payload in the tree cuts a source without saying so; the single-URL
   path and the research fan-out both comply.
3. The stored `content_snapshot` and the persisted source row are byte-identical
   before and after the change.
4. The fetch budget, the research deadline, the `Exclusive` class of `web_fetch` and
   the run outcome are unchanged.
5. `plans/closure/tools/002-status.md` deviation 2 and
   `plans/closure/tools/003-status.md` deviation 6 are corrected, and no statement in
   either record is contradicted by the tree.
6. The full Rust gate passes.

## 13. Stop conditions

- Stop if the disclosure cannot be produced inside the existing outer limit without
  raising `MAX_TOOL_PAYLOAD_CHARS`.
- Stop if changing the inner cut would alter the persisted source, the search budget
  or the research deadline.
- Stop if making `web_fetch` concurrent is required to fix the disclosure. It is
  not; the two are independent.
- Stop if the record corrections cannot be made without rewriting a closure
  record's verdict on an item this plan does not touch.

## 14. Closure evidence and handoff

Record the implementation commits, a requirements-to-evidence matrix for §12, the
exact commands and their results, and the corrected record text in
`plans/closure/tools/004-status.md`. Update the Tools roadmap and the registry. The
tree must be committed for the record to be reproducible; if it is not, the record
says so in the same words its seven siblings use.

Handoff: none. This plan does not change the catalog, the dispatch table, the budget
classes or any other tool's payload. A later plan may unify the research fan-out's
per-bundle budget arithmetic with the fetch branch's; this plan does not.
