# Chat M002 Closure — Rich messages, edit/regeneration branches and context

Status: **closed**

## Implementation revision and dependencies

Implementation is in the uncommitted worktree based on repository HEAD `fc5e5a9627e8ee591f0709adc93d44ec7c62b302`; no commit was created. Chat M001, Persistence M001 and Provider M001 were closed before this milestone. The store schema was upgraded from v1 to v2 through `0002_message_branches.sql`.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Edit an ancestor without overwriting old history | `Store::edit_message` creates a new immutable prompt and branch at the original parent. Store test `edits_and_regenerations_preserve_both_branch_paths_after_restart` verifies both paths after reopening the database. |
| Regenerate an assistant response into a separate path | Regeneration creates a branch at the original user prompt and a new run; the test verifies the previous assistant remains on its original branch. |
| Branch selection and run isolation | Branch DTOs and select API expose alternatives. Latest-run lookup is scoped to the selected branch. Browser test switches from a live run's branch to Main (no live partial or stop control appears), then returns and restores the same active run. Provider dispatch reads the branch captured in the run record. |
| Migration compatibility | `version_one_database_is_upgraded_without_losing_messages` opens a v1 fixture, migrates it, and verifies the message remains readable. `PRAGMA integrity_check` passes after branching/restart. |
| Safe rich Markdown | Markdown-it handles lists, tables, fenced code and math with raw HTML disabled. DOMPurify sanitizes output, KaTeX uses `trust: false`, and code highlighting is restricted to registered languages. Browser assertions verify tables/math render, `<img>`/`<script>` are not created, and `javascript:` links are absent. |
| Code copy and keyboard use | Chromium focuses the code-copy button and activates it with Enter; clipboard contents match the fenced source. Assistant message copy remains available. |
| Reasoning and usage separation | The UI restores provider-emitted reasoning from the typed reasoning field and labels it as provider reasoning. Text, reasoning and usage remain distinct typed events/fields; no synthetic reasoning is created. |
| Context bounds and visibility | UI reports serialized selected-branch context size. Server rejects context beyond 900 KiB with a persisted, visible failure rather than truncating history. Server unit test checks below/above budget cases. |
| Drafts and responsive interaction | Per-conversation draft persistence and Enter/Shift+Enter behavior continue to pass browser coverage. Desktop and 390 px browser captures are in `screenshots/rich-desktop.png` and `screenshots/rich-mobile.png`; the mobile test confirms no horizontal overflow. |

## Verification

The final gates passed:

```text
rtk cargo fmt --all                                      passed
rtk cargo test --workspace --all-features -- --test-threads=1  29 passed (7 suites)
rtk cargo clippy --workspace --all-targets --all-features -- -D warnings  passed
rtk npm --prefix web run check                            0 errors, 0 warnings
rtk npm --prefix web run test                             3 passed (Vitest 5.1.0)
rtk npm --prefix web run build                            passed
rtk npm --prefix web run test:e2e                         7 Chromium tests passed
rtk npm --prefix web audit --omit=dev                     0 vulnerabilities
```

## Migration, limitations and known risks

V2 adds branch ancestry and fork-message references without rewriting v1 messages. Drafts remain browser-local `localStorage`; they are not part of server storage or export. Context is byte-bounded rather than tokenizer-bounded because provider model tokenization is not standardized. The full frontend bundle is 783 KiB minified (251 KiB gzip), and Vite reports its >500 KiB chunk warning. The production dependency audit is clean; the development dependency audit retains three low-severity `deepmerge` findings in the Svelte/Vite plugin chain with no published fix.

The browser performance regression fixture covers long streaming output, but this milestone did not establish a benchmark for hundreds of stored messages. Message virtualization, automatic summarization, temperature/settings controls, and non-OpenAI provider protocols remain outside this milestone.

## Recommendation and handoff

**Closed.** Promote Persistence M002: its Chat M002 branch interface is now stable. Attachments M001, Integration M001 and Local Ops M001 remain separately scoped ready plans.
