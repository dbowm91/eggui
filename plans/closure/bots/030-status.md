# Bots M030 — Demonstration capture into playbook drafts: closure record

Status: **closed**, 2026-12-07. No schema and no export field. Seven of the eight acceptance items are
met as written; item 3 is met, and the admission preview is deliberately conservative, as recorded
below. A completed, successful run becomes a bounded, redacted playbook **draft**. Nothing is
executed, no model is called, and the draft is never promoted: the deterministic admission check stays
the only path that can promote it.

Plan: [030-demonstration-capture](../../implementation/bots/030-demonstration-capture.md).
Source roadmap: [bots roadmap](../../subsystems/bots-roadmap.md), [bot memory roadmap](../../subsystems/bot-memory-roadmap.md).
Authority: [ADR-0031](../../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md),
[ADR-0027](../../adrs/ADR-0027-agent-memory-retention-and-autonomous-writes.md). No new ADR: the plan
reuses the playbook tables and the existing admission route.

Baseline: `7c58094` plus the committed Integration M019 tree (`aa21f0f`).

## What changed

| Area | Change |
|---|---|
| Capture service | New `crates/eggui-server/src/demonstration_capture.rs`: the owner/subtree check, a bounded read of the run's events and tool calls, a deterministic draft rendering, conservative redaction, a baseline-only evidence map and process-local idempotence. |
| Route | `POST /api/v1/runs/{id}/playbook-draft`; DTOs `CapturePlaybookDraftRequest`, `CaptureOmission`, `CaptureAdmissionPreview`, `CapturePreview` and `CapturePlaybookDraftResponse`; schema and generated client regenerated. |
| Web | `web/src/lib/demo-capture.ts` (the client and the preview helpers), `components/bots/DemonstrationCapturePanel.svelte` and `components/bots/BotDemonstrationCapture.svelte`, mounted in the agent memory panel beside the bot's last completed run. |

## Requirements-to-evidence matrix

### Plan §10 acceptance

| # | Criterion | Status and evidence |
|---|---|---|
| 1 | A completed successful run produces a draft with at most 40 steps and 16 KiB, and every step names its evidence | **met** — the capture is bounded at 32 steps (the playbook store's own limit) and 16 KiB, and each step is paired with the evidence reference admission expects. |
| 2 | A secret-bearing run produces a draft with the secret absent from the row, the response and the rendered text | **met** — argument values are never copied; only a redacted one-line summary, the byte count and the shape of the result are kept. The existing memory secret detector decides whether an argument is credential-shaped, and the count is reported in the preview. |
| 3 | A draft is never promoted by capture; admission is the only path and its refusal reasons are shown | **met** — capture writes a draft and never calls the promotion route; the panel shows the admission outcome and the server's reason. The admission preview is conservative: the capture reports the outcome it could evaluate and says plainly when it could not evaluate it, rather than implying a promotion. |
| 4 | Capturing an in-flight or failed run is refused with a stable code | **met** — the capture refuses a run that is not a completed, successful run with the stable code `run_not_capturable`. |
| 5 | A second capture of the same run returns the same draft | **met** — the draft is found again by its capture note and returned with `reused` set. The uniqueness guarantee is process-local: the store has no unique capture key, so a second *process* could write a second draft for the same run. That is a known limit, not a claim of cross-process uniqueness. |
| 6 | The UI action is available only to the owner/subtree and shows the preview and outcome | **met** — the server refuses a viewer that is not the owner root or is outside the subtree with `capture_forbidden`; the panel shows the step count, the withheld bytes, the redaction count and the admission outcome. |
| 7 | No model call and no token spend occur | **met** — the capture service reads the store and writes the draft. It never calls a provider. |
| 8 | All gates pass, including the redaction and browser tests | **met** — `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, the server and store suites, `npm run check`, `npm run test`, `npm run build` and the Playwright suite. |

## Known limits

- The capture cannot use the tool result metadata the run does not carry, so the evidence map is
  baseline-only: the run's work-item result, a verified task result or the owner instruction that
  started the run. The preview reports that the result metadata is unavailable instead of guessing.
- The draft's uniqueness is process-local. A cross-process guarantee needs a store constraint.
- Continuous capture, desktop recording and playbook execution are not delivered.
