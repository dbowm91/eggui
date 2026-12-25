# Bots M030 — Demonstration capture into playbook drafts

Status: **closed** (2026-12-24; acceptance scope corrected by [Bots M032](032-autonomous-memory-correctness.md) B3; originally conditionally closed 2026-12-08). Implemented with no schema and no export change; acceptance item 1 is met on the verified-work-item path, while fallback tool-call steps carry no per-step evidence and deterministic admission refuses the draft as `steps_unmapped` by design without weakening admission. The browser gate `web/e2e/bots-m030.spec.ts` captures a completed run as a draft from the bot memory panel and shows that the capture never promotes it. Closure record: [closure record](../../closure/bots/030-status.md).

Baseline `7c58094` plus the uncommitted Integration M019 tree; preserve it.

Source roadmap: [bots roadmap](../../subsystems/bots-roadmap.md) and
[bot memory roadmap](../../subsystems/bot-memory-roadmap.md).
Decisions: [ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md).
Related: [Memory M020](../../../architecture/memory.md) (procedural memory),
[Memory M027](../memory/027-playbook-replay-admission-v2.md) (admission v2), [Bots M022](022-orchestrator-steering.md).

Primary class: procedural memory capture.

## 1. Objective

Let the owner turn a completed, successful run into a playbook **draft** by
choosing it from the run or the agent memory panel. The server extracts bounded
steps and evidence, redacts secrets, writes a text-only draft, and submits it to
the existing deterministic admission check. Nothing is executed; nothing is
promoted automatically.

## 2. Readiness and dependencies

- **Hard:** none. Memory M020/M027 are closed and playbooks are at schema 51.
- **Interface:** `playbooks`, the admission route
  (`/api/v1/playbooks/{id}/admit`), the run events and tool-call records, the
  agent memory panel, and `read_task_result` for delegated outcomes.
- **Operational:** a browser gate on the run action and a redaction test with
  synthetic secrets.

## 3. Inspected current-state evidence

- Playbooks are versioned, text-only and owned by one persistent agent; only the
  owner's active playbooks enter the bounded `## Procedures` context (2
  playbooks / 2 KiB) (`architecture/memory.md:783-808`).
- Drafts are not retrieved. Admission is deterministic and provider-free: every
  declared step needs a resolvable task-result or owner-instruction reference
  with a matching expected value; missing or failing evidence leaves the draft
  in place with a named reason (`memory.md:791-804`).
- There is no capture path. A run's tool calls and results exist in run events
  and work-item results, but nothing turns them into a draft.
- The agent memory panel lists playbooks but has no "capture this run" action.
- A run can contain secrets in tool arguments (a URL query, a header-like
  string); capture must redact rather than copy.

## 4. Invariants and non-goals

- Capture is owner-initiated for one chosen run; there is no continuous
  observation, screen recording or background capture.
- A capture produces a **draft only**. Admission stays deterministic; capture
  never calls a model and never promotes.
- No secret, credential, token, cookie, attachment byte or full web page enters
  the draft. Arguments are summarised, not copied.
- On the per-step-evidence path every step names its evidence; a run whose
  steps map to tool calls without a verified work-item or owner-instruction
  reference is reported as `steps_unmapped` and produces a draft that admission
  will refuse, with the reason, not a fabricated step.
- The draft is bounded: at most 40 steps and 16 KiB, with named omissions.
- **Non-goals:** executing a playbook, recording the owner's desktop, watching a
  browser session, auto-capturing every successful run, or a new memory scope.

## 5. Expected changes

**Capture service:** given a run id and its agent, read the run's events and
tool-call records; select at most 40 ordered steps; for each, keep the tool
name, a redacted one-line argument summary, the result status and a length, not
the body; pair the step with an evidence reference (the run's work item result,
a verified task result, or the owner instruction message that started it).
Render a deterministic playbook draft in the existing format, with a
`captured_from_run` note and the step-to-evidence map admission expects.

**Route:** `POST /api/v1/runs/{run_id}/playbook-draft` (owner, subtree-scoped),
returning the draft id, the admission result and every named omission. A second
call for the same run is idempotent and returns the same draft.

**UI:** a "Save as playbook draft" action on a completed run's menu and in the
agent memory panel; a preview of step count, omitted bytes and redactions; the
admission outcome shown inline with the existing reasons.

**Redaction:** a bounded deny-list for credential-shaped strings (the existing
memory quote checks), URL userinfo and query values that look like keys, and any
argument the tool marks sensitive. The test seeds a fake key and asserts it is
absent from the draft, the API response and the stored row.

## 6. Work packages

1. **Capture selection.** Run-event and tool-call extraction, ordering, the
   40-step and 16 KiB bounds, and the evidence pairing.
2. **Redaction.** Credential-shaped detection, URL summarisation, sensitive-tool
   arguments and the synthetic-secret test.
3. **Draft writer and admission.** Deterministic rendering, idempotent draft
   creation, the existing admission call and the omission report.
4. **Route and contract.** Owner/subtree authorization, stable errors
   (`run_not_capturable`, `capture_too_large`), the generated client.
5. **UI.** Run action, preview, admission result and the memory-panel entry.
6. **Tests and docs.** A synthetic successful run, a failing run, an oversized
   run, a secret-bearing run, an idempotent second call, the browser gate and
   the memory architecture update.

## 7. Crash, cancel and concurrency semantics

Capture reads immutable completed runs; a run still streaming is refused with
`run_not_capturable`. Draft creation is one transaction; a crash leaves either
no draft or a complete draft. Two concurrent captures of the same run converge
on one draft through a unique key. A failed admission leaves the draft and
records the reason; nothing is retried automatically. Capture makes no provider
call and spends no model tokens.

## 8. Migration and compatibility

No new schema if the existing playbook row can carry the capture note and step
map; otherwise one additive column/table, named in the implementation. The
portable export already carries playbooks and their evidence; capture adds no
new export field. An older binary ignores a captured draft it cannot read only
if the format is unchanged; the plan requires format compatibility or a stated
version bump.

## 9. Tests and verification

```sh
cd /Users/davidbowman/projects/eggui
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test -p eggui-server --bin eggui -- --test-threads=4 playbook_capture
cargo test -p eggui-store -- --test-threads=4 playbook
export PATH=/opt/homebrew/opt/node@22/bin:\$PATH
npm --prefix web run check
npm --prefix web run test
npm --prefix web run build
npm --prefix web run test:e2e
```

## 10. Acceptance

1. A completed successful run produces a draft with at most 40 steps and 16 KiB.
   On the verified-work-item path every step names its evidence; steps with no
   portable evidence reference are counted and reported in `steps_unmapped`,
   and deterministic admission refuses the draft rather than inventing one
   (Bots M032 B3).
2. A secret-bearing run produces a draft with the secret absent from the row,
   the response and the rendered text.
3. A draft is never promoted by capture; admission is the only path and its
   refusal reasons are shown.
4. Capturing an in-flight or failed run is refused with a stable code.
5. A second capture of the same run returns the same draft.
6. The UI action is available only to the owner/subtree and shows the preview
   and outcome.
7. No model call and no token spend occur.
8. All gates pass, including the redaction and browser tests.

## 11. Stop conditions

Stop and re-scope if: capture cannot guarantee redaction; the draft needs a
model call to be useful (that becomes a separate decision); a capture can
promote or execute; the bound cannot be enforced; or the existing playbook
format cannot represent the step map without a version bump.

## 12. Closure evidence and handoff

The closure record must include the synthetic-run capture, the redaction sweep,
the admission outcomes, the idempotency result and the browser evidence. It must
state that continuous capture, desktop recording and playbook execution are not
delivered.
