# Bots Roadmap

Status: Bots M030 is **closed** (2026-12-24 acceptance-scope correction via Bots M032 B3; fallback captures refused as `steps_unmapped` by design; store p95 guard passes in the merged serial full gate; [closure record](../closure/bots/030-status.md)) and Bots M032 is **closed** (2026-12-24; autonomous memory correctness; no schema; [closure record](../closure/bots/032-status.md)). [ADR-0019](../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) accepted 2026-11-13. M001–M004 are closed at schemas 26–29 with closure records, and the corrective line M007–M010 is closed at schemas 30–31 with closure records — complete metering, the endless bot chat with composed context, threshold dreaming with wake leases, and the identity/lifecycle corrections. M005 is authorized by [ADR-0020](../adrs/ADR-0020-owner-bot-capability-grants.md) (accepted 2026-11-14); its MCP-invocation slice is implemented at schema 39, while broader ADR capabilities remain open; M006 remains blocked on CodeGG work now that M003 and M004 are closed. M011 (deterministic bot checks) is closed at schema 33 with a closure record and is independent of both. The M005/M006 numbers are retained because ADR-0019 and the closure records reference them; the corrective plans are numbered after them by file convention, as Integration M013 corrected M008. A 2026-11-16 research pass on bot memory adds two post-line quality plans: M012 (continuity durability and wake recall; closed at schema 35) and M013 (dream memory proposals; closed at schema 36). M005's broader capability work remains open; the new numbers do not displace it. A 2026-11-22 review adds M014 (continuity drift guard; ready; no schema). It does not displace M005 or authorize a memory write from a dream. A 2026-11-23 research pass produced the long-running bot memory line M015–M021 under accepted [ADR-0031](../adrs/ADR-0031-long-running-bot-memory-and-bounded-harness-self-improvement.md); see the [bot-memory roadmap](bot-memory-roadmap.md). All seven are implemented at schema 51; their closure records are pending, and a 2026-11-24 gap review added the corrective plans M022–M027, now implemented at schema 52 with their own closure records. A 2026-12-01 audit of bot memory, delegated handoff and tool use
([note](../research/2026-12-01-bot-memory-delegation-and-tool-use-audit.md)) adds
M024 (surface run budgets for bot wakes and agent runs; closed; no schema), which
gives those two surfaces the existing Thorough profile and leaves an ordinary chat
on Standard. It authorizes nothing new in the budget model. It is implemented and committed at `242aaba`
with its [closure record](../closure/bots/024-status.md).
A 2026-12-02 implementation review left one item untriaged rather than defective: the
browser suite's `pets.spec.ts:400` failure has never been attributed, so
[M025](../implementation/bots/025-pets-spec-base-triage.md) (**ready**) states the
triage procedure against base `56e0bab` without claiming an outcome.

Terminology: `bot` is defined by ADR-0019 as a first-class owner object, not a conversation flag; `plans/001-terminology-and-domain-model.md` now records bot, bot wake, bot budget, continuity note and bot chat.

Refs: `plans/000-long-term-specification.md`, `plans/001-terminology-and-domain-model.md`, `plans/002-long-term-roadmap.md`, [ADR-0001](../adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md), [ADR-0008](../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md), [ADR-0015](../adrs/ADR-0015-owner-scheduled-tasks-and-notifications.md), [ADR-0017](../adrs/ADR-0017-local-coding-workspaces-and-codegg-delegation.md), [ADR-0018](../adrs/ADR-0018-own-vm-runtime-helper.md), [ADR-0019](../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md).

## Owner / invariants

Own a named, owner-engaged assistant that remembers the user, holds standing work, wakes itself, and stops when its token budget is spent. A bot is not a conversation with a badge: it owns its conversation, its coding workspace, its hidden memory project and its schedule.

Invariants: a fresh install starts with one unconfigured `Eggbot`; otherwise a bot exists only after an explicit owner action; no bot wake starts without remaining budget; a bot wake is one ordinary run with one terminal outcome; one wake in flight per bot; budget is charged from the run's own terminal usage, never estimated; exhaustion pauses and a later allowance resumes the bot without owner action; retire never deletes data; the bot never gains a capability the owner has not granted; a bot's context stays bounded across months; the sidebar shows active and paused bots, never retired ones.

## State and milestones

**M001 — Bot identity, lifecycle and the sidebar** (capability; closed). Schema 26. `bots` rows with name, icon, conversation, workspace, hidden memory project and lifecycle state; create/rename/pause/resume/retire/re-enlist/delete routes; first-run onboarding that asks to be named and asks for a profile and the tasks the owner wants help with; a `set_bot_name` tool so a rename in chat updates the row and writes a memory note; sidebar rows under "Show archive" after a divider, with icon, name and notification indicator; a Bots subsection in Settings for retired bots. See [the M001 plan](../implementation/bots/001-bot-identity-lifecycle-and-sidebar.md) and its [closure record](../closure/bots/001-status.md).

**M002 — Token budget, pause and the bot menu** (capability; closed). Schema 27. Per-bot daily token allowance with a 500,000,000 default; `bot_usage_days` accounting from run terminal usage; pre-call budget enforcement; `budget_paused` state and the faded sidebar icon; the `...` menu with budget, temporary increase (until the next local day, set inline), pause/start (start disabled while out of budget) and retire; automatic return to active work when allowance returns; Settings controls for the same values. See [the M002 plan](../implementation/bots/002-bot-token-budget-and-pause-controls.md) and its [closure record](../closure/bots/002-status.md).

**M003 — Autonomous wakes and continuation** (capability; closed). Schema 28. A `bot_wakes` queue claimed by the existing scheduler tick; triggers for timer, standing work, a finished task run, a notification, an owner message and a manual wake; a `bot_schedule_wake` tool available only to bot runs; a bounded bot brief that states standing instructions, open loops and the wake reason; one wake in flight per bot with a global cap, coalescing and a watchdog; continuation after a budget or owner pause. See [the M003 plan](../implementation/bots/003-autonomous-wakes-and-continuation.md) and its [closure record](../closure/bots/003-status.md).

**M004 — Bot memory, context and dreaming** (capability; closed). Schema 29. The bot's hidden project is its memory scope for retrieval, extraction and consolidation; `conversation_summaries` is wired into the bot's provider context so months of history stay bounded; compaction at the assistant level with a drift guard; a periodic dreaming wake that consolidates memory, records contradictions instead of overwriting, refreshes a bounded continuity note and prunes stale open loops. See [the M004 plan](../implementation/bots/004-bot-memory-context-and-dreaming.md) and its [closure record](../closure/bots/004-status.md).

**M005 — Autonomy capabilities** (authorized by [ADR-0020](../adrs/ADR-0020-owner-bot-capability-grants.md), accepted 2026-11-14; partially implemented). The MCP-invocation slice is implemented at schema 39: per-bot, metadata-hash-bound grants; exact-argument, single-use owner approvals; hash-only audit; per-bot/global pause enforcement; and a 20-call local-day action limit. See the [M005 plan](../implementation/bots/005-mcp-invocation-grants.md). This is not closure of the full ADR milestone: MCP registration, settings/plugin mutation, skill authoring and external-send capabilities remain unimplemented; do not advertise or enable them.

**M006 — CodeGG delegation and subagent visibility** (future; blocked on a CodeGG change). Keep the bot's workspace VM warm across wakes, delegate tool-heavy turns to CodeGG, surface its subagent/goal state read-only in the bot view, and expose a finished-job event so a wake can be event-driven instead of polled.

**M011 — Bot checks** (closed; independent of M005/M006). A deterministic check primitive: the bot writes a script, EggUI runs it on an interval in an offline check VM with no provider descriptor, and a wake is enqueued only when a `nonzero`, `changed` or `always` condition matches, carrying the exit code and a bounded excerpt. The check makes no model call; only the wake run is charged. See [the M011 plan](../implementation/bots/011-bot-checks.md) and its [closure record](../closure/bots/011-status.md).

### Post-line quality plans (from the 2026-11-16 bot-memory review)

**M012 — Continuity durability and wake recall** (closed; schema 35; post-line quality). The continuity note keeps one previous version, refuses a catastrophic shrink by default, and shows both to the owner; a wake's retrieval query includes its trigger and reason; the brief gains a bounded "Recent outcomes" section built from terminal wakes, and the composition order puts the self-model and the recent history before the tail. See [the M012 plan](../implementation/bots/012-continuity-durability-and-wake-recall.md) and its [closure record](../closure/bots/012-status.md).

**M013 — Dream memory proposals** (closed; schema 36; post-line capability). The dream can propose a supersession, merge or promotion with a verbatim quote; the owner applies or rejects it. The model never writes memory, no proposal is auto-applied, and applying inserts a new row and supersedes the target rather than deleting it. See [the M013 plan](../implementation/bots/013-dream-memory-proposals.md) and its [closure record](../closure/bots/013-status.md).

**M014 — Continuity drift guard** (quality; ready; no schema). Hard: M012 and Memory M008 closed. The size guard already refuses a collapse to under half. It does not refuse a same-sized rewrite that drops names, years and identifiers. Reuse the summary distinctive-token rule. The model tool cannot skip that check; `allow_shrink` remains a size exception only, and only the owner HTTP surface may set it. A refusal keeps the installed note and does not fail the dream. No memory row is written. See [the M014 plan](../implementation/bots/014-continuity-drift-and-dream-constraints.md).

### Context-continuity line (implemented 2026-11-29 at schema 56; correctives M018 and M019 closed 2026-11-30)

**M015 — Effective context, background wake transcripts and dream failure policy** (corrective; closed; schema 55). The composer stops measuring stored text against 900 KiB; bot conversations report the composed measure, hidden wake briefs stop counting, and wake/dream turns move to a background branch so the owner's window holds only owner turns and the bot's answers. Dream failures gain a 5 m/15 m/1 h/6 h/24 h backoff, a pause after five consecutive failures with one notice, and no transcript write when a run cannot start. See [the M015 plan](../implementation/bots/015-effective-context-and-background-dream-isolation.md) and its [closure record](../closure/bots/015-status.md).

**M016 — Closed-prefix compaction and commitment-preserving summaries** (capability; closed; schema 56). A compaction pass installs a summary and archives the covered prefix in one transaction. Archived messages remain exportable, searchable and inspectable but leave ordinary branch loads, the chat timeline and accounting. The digest gains a bounded commitment handoff. See [the M016 plan](../implementation/bots/016-closed-prefix-compaction.md) and its [closure record](../closure/bots/016-status.md).

**M017 — Agent context continuity for leads and subagents** (corrective; closed; no schema). Subagents receive their constructed context only; leads receive constructed context plus a rolling summary and a bounded tail; handoffs carry commitments rather than a transcript. No lead or subagent run may fail with `context_too_large`. See [the M017 plan](../implementation/bots/017-agent-context-continuity.md) and its [closure record](../closure/bots/017-status.md).

**M018 — Visible archive boundary and message admission** (corrective; closed; no schema). The keep-tail counts visible owner/assistant turns and a 64 KiB byte budget instead of hidden wake briefs; a message above the server bound is refused before storage; and an inherited over-cap tail is closed before the run's pending message once and reassembled. It also closes Chat M010's single-turn limit and supplies the 5 MB measured evidence. See [the M018 plan](../implementation/bots/018-visible-archive-boundary-and-admission.md) and [its closure record](../closure/bots/018-status.md).

**M019 — Metered model-assisted summary** (capability; closed; no schema). A bot compaction installs a bounded, drift-guarded model handoff paid for from the bot's daily budget through the existing maintenance ledger source. Every failure falls back to the deterministic digest; ordinary chats, leads, subagents and background branches never call. See [the M019 plan](../implementation/bots/019-metered-model-assisted-summary.md) and [its closure record](../closure/bots/019-status.md).

**M020 — Archive boundary ownership and repair** (corrective; conditionally closed; no schema). The summary watermark is the archive boundary and one writer owns it: the memory extraction worker no longer moves it, and the maintenance pass closes a prefix that is already covered but not archived even when the tail threshold is not crossed. The store enforces the rule at the write site, and the repair moves the boundary to the end of the archived prefix without rewriting the summary. On the live database the repair found five claimed prefixes and closed none of them, because each is inside the M018 keep-tail; on a copy of the owner's preserved pre-schema-56 backup it closed 28 rows of a 50-message branch and left the live read at 22. See [the M020 plan](../implementation/bots/020-archive-boundary-ownership-and-repair.md), [its closure record](../closure/bots/020-status.md), [ADR-0034](../adrs/ADR-0034-summary-watermark-owns-the-archive-boundary.md) (accepted 2026-11-30) and the [research note](../research/2026-11-30-summary-watermark-archive-boundary-defect.md).

**M021 — Summary writer ownership** (corrective; closed; no schema). The compaction owns the `conversation_summaries` row: the extraction worker may seed a branch no compaction has claimed, and never overwrites a compaction summary, so the commitment handoff survives an extraction. A refused write is counted in the extraction's diagnostics, and the agent-memory node mirrors the compaction's rolling summary. See [the M021 plan](../implementation/bots/021-summary-writer-ownership.md), [its closure record](../closure/bots/021-status.md), [ADR-0035](../adrs/ADR-0035-summary-writer-ownership.md) (accepted 2026-11-30) and [Bots M016's closure record](../closure/bots/016-status.md) for the test gap that missed it.

**M022 — Orchestrator steering** (corrective; blocked; no schema). **Blocked on**
[A010](../implementation/autonomy/010-tool-access-and-capability-escalation.md),
under [ADR-0036](../adrs/ADR-0036-delegated-agent-budgets-tools-and-workspaces.md)
accepted on 2026-11-30.
The bot composition layer never used the word delegate, and the `## Team` block was
gated to the wake profile, so the turn that answers the owner had no view of the
lines it owned. The plan renders the team and a delegation contract for the owner
turn and the wake, requires a status answer to be derived from stored state,
requires a second task to add a line instead of displacing one, and makes a refused
delegation visible from `agent_delegation_events`. See
[the M022 plan](../implementation/bots/022-orchestrator-steering.md).

**M023 — Wake supervision and failure legibility** (corrective; closed; schema 60).
**Closed**, with the [M023 closure record](../closure/bots/023-status.md); the
earlier **ready** status predated the closure record and the 2026-12-21 merge.
Under ADR-0036, accepted on 2026-11-30, a failed wake settled and scheduled
nothing, so one bad provider answer ended a line for eleven hours. The plan adds a
retryable classification, a bounded backoff, a single owner notice per episode, a
stall detector for an active bot with live work and no open wake, and a re-arm
for the work an owner message preempts. The reconciled retry policy is four
automatic retries with 60 s, 5 min, 30 min and 2 h backoff
([Bots M031 plan](../implementation/bots/031-wake-retry-policy-reconciliation.md)).
It records `invalid_connection` as a class rather than one cause. See [the M023
plan](../implementation/bots/023-wake-supervision-and-failure-legibility.md).

**M024 — Surface run budgets for bot wakes and agent runs** (capability; closed; no
schema). **Closed**; hard dependencies none. The 2026-12-01 audit found every
non-deep run, bot wakes and agent runs included, receiving `ResearchBudget::standard`
— 16 provider requests, 14 tool calls, 6 searches, 8 fetches, 180 seconds — because
ADR-0009 states its scope as "regular web search in ordinary chat" and left the
autonomous surfaces unspecified. The plan gives a bot wake and a delegated agent run
the **existing** Thorough profile (60 requests, 50 tool calls, 20 searches, 30
fetches, the existing `web_search_thorough_deadline_seconds` deadline clamped to
300–1,200 s), keeps an ordinary chat on Standard, and keeps deep research on its own
exhaustive profile. The owner's `web_search_max_tier` cap still applies to every
surface, so a Standard cap yields Standard everywhere. No new setting, no schema, no
migration; the daily token budget stays the cost authority and the profile only
bounds what one run may attempt before it must answer. See
[the M024 plan](../implementation/bots/024-surface-run-budgets.md) and
[its closure record](../closure/bots/024-status.md).

**M025 — Triage the pets spec failure against the base commit** (verification; ready;
no schema). `web/e2e/pets.spec.ts:400` fails in the aggregate browser suite (172
passed, 8 failed, 1 skipped) and has never been triaged against base `56e0bab`, so it
is an untriaged risk rather than a defect — `resolve_run_surface` keeps an owner chat
on the Chat profile, so it is not an M024 regression either. The plan states the
triage procedure and the two hypotheses under test; it states no outcome, because the
outcome requires running the suite at base. See
[the M025 plan](../implementation/bots/025-pets-spec-base-triage.md).

### Corrective line (closed before M005)

**M007 — Metering completeness** (corrective; closed). Schema 30. Every provider call made on a bot's behalf is charged exactly once, including deep-research and search-worker calls, and a call whose provider reports no usage is recorded and counted as unmetered instead of vanishing; a temporary increase always carries its next-local-midnight expiry. See [the M007 plan](../implementation/bots/007-metering-completeness.md) and its [closure record](../closure/bots/007-status.md).

**M008 — The endless bot chat and composed context** (corrective; closed). The owner's turns in a bot conversation use the composed summary + tail + continuity + memory context instead of the full branch, with a larger interactive profile; the bot's chat is one continuous thread with no reset affordance; a read-only Context panel shows exactly what the bot is given. See [the M008 plan](../implementation/bots/008-endless-bot-chat-and-composed-context.md) and its [closure record](../closure/bots/008-status.md).

**M009 — Dream cadence and wake leases** (corrective; closed). Schema 31. A five-minute bot maintenance pass owns compaction and dreaming; a dream runs after a compaction, after twelve completed wakes, or at the daily floor, at most once an hour; a wake lease is extended by the owning run and fenced by a lease token, so a long turn is not killed at 30 minutes and a stale owner cannot settle it. See [the M009 plan](../implementation/bots/009-dream-cadence-and-wake-leases.md) and its [closure record](../closure/bots/009-status.md).

**M010 — Model binding and identity corrections** (corrective; closed). The bot's model pair is visible and changeable in Settings, a rename supersedes the previous profile note instead of appending, and the generic conversation delete refuses a bot conversation so the bot delete route stays the only path that removes workspace files. See [the M010 plan](../implementation/bots/010-model-binding-and-identity-corrections.md) and its [closure record](../closure/bots/010-status.md).

**M026 — Canonical `fetch` and open reads** (capability; closed; no
schema). Authorized by [ADR-0039](../adrs/ADR-0039-networked-scripts-and-broker-mediated-tool-programs.md)
decision 1 (accepted 2026-12-03). Eggsearch's canonical `fetch` becomes the one
read tool: the search-hit rule, the two-unlisted-per-run counter and
`unlisted_fetch_url_allowed` are deleted, leaving only scheme, credential, count,
byte and time rules. The upstream call is already canonical; the plan renames the
facade, removes the gate and updates the exposure wires and tests. See
[the M026 plan](../implementation/bots/026-canonical-fetch-and-open-reads.md) and its
[closure record](../closure/bots/026-status.md).

**M027 — Networked Python checks** (capability; closed; schema 62).
**Authorized by** ADR-0039 decisions 2–3 (accepted 2026-12-03). A check gains `language`
(`sh`/`python`) and `network` (`none`/`nat`); new checks default to
Python with egress, while existing rows migrate to `sh`/`none` so no stored
script silently gains it. Checks run in their own `python:3.12-slim` image, because
the coding image ships no interpreter, so the change is two columns, a spawn, the
launch mode and one image reference. A watcher becomes ordinary Python that
fetches, compares and wakes only on a change. See
[the M027 plan](../implementation/bots/027-networked-python-checks.md) and its
[closure record](../closure/bots/027-status.md).

**M028 — Program tool calls and the call ledger** (capability; closed; schema 63).
**Authorized by** ADR-0039 decisions 4–6 (accepted
2026-12-03). A check
program calls a read-only palette (`fetch`, `memory_search`) through
deterministic replay: the script re-executes from the top each round, completed
calls replay from an append-only ledger, and the first uncached call ends the round
for the harness to execute. No VM-to-host RPC, no writes in v1, and finite caps on
rounds, calls, time and bytes. CodeGG's closed Tool Programs line is the reference
for the ledger and recovery semantics. See
[the M028 plan](../implementation/bots/028-program-tool-calls-and-ledger.md) and its
[closure record](../closure/bots/028-status.md).

**M030 — Demonstration capture into playbook drafts** (capability; closed, 2026-12-24 after acceptance-scope correction; no schema). An owner-chosen completed run becomes a bounded, redacted playbook draft; deterministic admission remains the only promotion path and capture makes no model call. Bots M032 B3 narrowed acceptance item 1 to verified-work-item captures; fallback tool-call captures carry no per-step evidence and are refused as `steps_unmapped` by design. The browser gate captures a completed run as a draft in the bot memory panel and asserts it never promotes it. See [the M030 plan](../implementation/bots/030-demonstration-capture.md) and [closure record](../closure/bots/030-status.md).

**M032 — Autonomous memory correctness: folder fallback, portable retention, episode provenance, and dream outcomes** (corrective; closed; no schema migration). B1 resolves a NULL-folder persistent agent's bot-folder episode scope; B2 round-trips `retention_class` with legacy missing values importing fail-closed as `archive` and older readers refusing the new-shape bundle through the checksum; B3 corrects M030's acceptance scope and tests; B4 adds stable episode provenance within the existing byte/five-line cap; B5 distinguishes dream skip/success/failure with safe classes. See [the M032 plan](../implementation/bots/032-autonomous-memory-correctness.md) and [closure record](../closure/bots/032-status.md).

## Acceptance / risks

The budget must be exact: the same run must not be charged twice across a restart, and a crash between the run's terminal event and the accounting write must not lose tokens. After M007 the ledger must also cover every subcall, with a visible unmetered count rather than a silent gap. The scheduler must never start a wake without remaining budget, never duplicate a wake, and never let one bot starve another. The bot brief must stay bounded after a year of wakes, and after M008 the owner's chat must stay bounded too. Onboarding must be skippable without leaving a half-created bot. Retire must not break the conversation, workspace or memory references. The capability ADR is the gate for anything that can change the owner's settings or install code.

Known limits to state in the UI: a bot does not run while the EggUI server is stopped; the daily budget is a local-day window; cached tokens are recorded but not charged; a bot's VM follows the coding idle policy and is not kept warm between wakes in M001–M004. The corrective line closed three of these: M007 closed the subcall metering gap, M008 bounded the owner chat, and M009 removed the six-hour dream lateness and the fixed 30-minute wake deadline. M012 added two risks the earlier line did not measure: a self-model that can be destroyed by one bad rewrite, and a wake that cannot see what its own recent wakes did. Its closure records the rotation, the shrink refusal and the outcomes section that show both are now bounded; the closed guard remains a size heuristic, not a semantic diff. [M014](../implementation/bots/014-continuity-drift-and-dream-constraints.md) is ready to add the distinctive-token check. It is not implemented, and the model must not be able to bypass it.

Bots M030's acceptance item 1 is narrowed by [Bots M032](../implementation/bots/032-autonomous-memory-correctness.md) B3 (2026-12-24): verified-work-item captures name their evidence, while fallback tool-call captures carry no portable evidence and are refused by deterministic admission as `steps_unmapped` by design, without weakening admission. The store p95 guard that was red at the original 2026-12-08 conditional closure passes in the merged tree's serial full gate (`retrieval_p95_stays_within_host_noise_bound_at_five_thousand_memories ... ok`, store 457 passed), and the aggregate browser suite remains green with Chat M021. See [M030 closure](../closure/bots/030-status.md) and [M032 closure](../closure/bots/032-status.md).
