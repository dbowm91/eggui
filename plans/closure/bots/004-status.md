# Bots M004 — Bot memory, context and dreaming: closure record

Status: **closed**. The bot's hidden project folder is its memory scope, its wake
runs read a composed and bounded context instead of a growing transcript, a
background compaction keeps the rolling summary current under the existing drift
guard, and a periodic dream reconciles memory and refreshes a bounded continuity
note.

Plan: [004-bot-memory-context-and-dreaming](../../implementation/bots/004-bot-memory-context-and-dreaming.md).
Source roadmap: [bots-roadmap](../../subsystems/bots-roadmap.md).
ADRs: [ADR-0008](../../adrs/ADR-0008-owner-controlled-scoped-memory-and-incognito.md),
[ADR-0012](../../adrs/ADR-0012-project-identity-and-project-instructions.md),
[ADR-0019](../../adrs/ADR-0019-owner-bots-autonomous-wakes-and-budgets.md).

## What changed

| Area | Change |
|---|---|
| Storage | Schema 29: `bots.continuity` (8 KiB CHECK), `continuity_version`, `dream_hour` (0–23, default 3), `last_dream_at_ms`, `dream_token_cap` (default 5,000,000). No new memory scope and no `memories` rebuild. |
| Context | `build_bot_context` composes the installed summary, a bounded recent tail, the continuity note and the memory block, in that order, with per-section caps (summary 8 KiB, tail 40 messages / 40 KiB, continuity 8 KiB, memory 12 KiB) and a 68 KiB overall cap inside a 96 KiB brief. Cuts carry an explicit `[truncated]` marker. |
| Memory scope | Retrieval and extraction use the bot's folder with `inherit_global`, honouring the global memory pause, incognito and `memory_mode = 'off'`. No other project's and no other bot's memory can appear. |
| Compaction | Runs on the maintenance tick when more than 200 messages or 96 KiB sit after the installed summary's `through_message_id`; per-bot in-process lock; the existing drift-guarded summary upsert; never deletes or rewrites a message; restart-safe because the installed summary is the only state. |
| Dreaming | A dream is a wake with the `dream` trigger, scheduled once per local day after `dream_hour` through the M003 queue. It consolidates the bot folder's memory through the existing consolidation path, records a contradiction as a supersession with evidence rather than an overwrite, refreshes the continuity note, and is charged with a per-dream cap of `min(remaining_today, dream_token_cap)`. `last_dream_at_ms` is set in the same transaction as the completed dream; a failed dream leaves it and the previous continuity untouched. |
| Tool | `set_bot_continuity` (`text` ≤ 8192 bytes), bot runs only, increments `continuity_version`; it never touches another bot. |
| Routes | `GET /api/v1/bots/{id}/continuity` (note, version, last dream, dream hour, summary state), `POST /api/v1/bots/{id}/dream` (202, coalescing), `PATCH /api/v1/bots/{id}` accepts `dream_hour` (`invalid_dream_hour` outside 0–23). `BotRecord` carries `continuity_version`, `dream_hour`, `last_dream_at_ms`, `summary_version`, `summary_updated_at_ms`, `summary_through_message_id`. |
| Web | A Memory panel per bot in Settings: the read-only continuity note with its version and last-dreamed time, Dream now with the same disabled rules as a wake, the dream hour, and a muted summary diagnostics line that is explicitly not a message. |

## Evidence

### Final line gates

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | clean |
| `cargo clippy --workspace --all-targets -- -D warnings` | clean |
| `cargo test --workspace --all-targets -- --test-threads=1` | 802 passed: core 14, integrations 25, server 601, store 162 |
| `npm --prefix web run check` | 0 errors, 0 warnings |
| `npm --prefix web run test` | 785 passed |
| `npm --prefix web run build` | built |
| `npm --prefix web run test:e2e -- bots.spec.ts` | 4 passed (M001–M004 flows, 9 screenshots) |

Counts are at this milestone's closure; later milestones raise them. The final
line totals are in the [M004 closure record](004-status.md): 802 Rust tests,
785 web tests and 4 browser gates.

### Tests added

27 Rust tests: per-section and overall context caps, summary-then-tail ordering,
continuity inclusion and bounds, a 300-message long-run simulation with a stable
summary version, memory isolation, the compaction threshold firing once, a
rejected drift update keeping the old summary, messages surviving compaction, the
restart case, concurrent compaction running once, dream scheduling after
`dream_hour` and once per day, contradiction supersession with the old row kept,
duplicate consolidation, the continuity version increment, the dream token cap,
idempotent re-run, a failed dream leaving state unchanged, `last_dream_at_ms` on
completion, the tool's gate and size refusal, and the route payloads. 22 web tests
for continuity loading, the dream action, the dream-hour round-trip, the refusal
path, the disabled rules and the panel render.

### Browser gates

The dream test opens the Memory panel (no continuity, no summary), requests a
dream, and waits for the scheduler to run it: the continuity note, `v1`, the
last-dreamed time and the summary diagnostics line all appear, and the API
confirms the stored note and version.
Screenshots: `screenshots/09-bot-continuity-note.png`.

Screenshot 08 also shows the Memory panel collapsed beneath the wake panel in
Settings, so both M003 and M004 surfaces are visible in one capture.

## Corrections

- **2026-11-14 — owner-chat context and dream lateness closed by Bots M008 and
  M009.** [Bots M008](../../implementation/bots/008-endless-bot-chat-and-composed-context.md)
  composes the owner's turns in a bot conversation and adds the Context panel;
  [Bots M009](../../implementation/bots/009-dream-cadence-and-wake-leases.md) moves
  dreaming to threshold triggers on a five-minute bot pass. See their closure
  records ([M008](008-status.md), [M009](009-status.md)). This record stays as the
  M004 evidence.

## Acceptance status

- A bot remembers facts across hundreds of wakes without its context growing: **yes** for wake runs (bounded composition, long-run simulation).
- Its memory is isolated from other projects and follows the owner's global memory: **yes**.
- A compaction keeps the summary current without losing a message: **yes**.
- A dream reconciles duplicates, records contradictions as supersessions and refreshes a bounded continuity note: **yes** (consolidation is deterministic; contradiction recording is model-driven through the dream brief and the existing supersession path).
- The owner can see the continuity note and trigger a dream: **yes**.
- All of it is charged to the bot's budget: **yes**.

## Known limits and deviations

- **Closed by Bots M008.** The composed context originally applied to autonomous
  wake runs only. An owner chat in a bot conversation now uses the chat profile of
  the same builder; only scheduled task runs keep their own instruction contract.
  See [the M008 closure record](008-status.md).
- **Closed by Bots M009.** Dream scheduling originally rode the 6-hour maintenance
  tick, so a dream could run up to roughly six hours after `dream_hour`. It now
  runs on the five-minute bot pass with threshold triggers and a one-hour minimum
  interval, still skipping while another wake is open. See [the M009 closure
  record](009-status.md).
- Dream scheduling skips when any wake is open and retries on the next pass, so a
  dream never coalesces away its own brief. A dream requested explicitly through
  `POST /dream` upgrades an open wake's trigger to `dream`.
- Contradiction detection is semantic and therefore model-driven: the
  deterministic post-dream pass consolidates duplicates, while the dream brief
  instructs the model to record a contradiction as a supersession with evidence.
- A failed or cancelled dream leaves `last_dream_at_ms` and the continuity note
  unchanged by design.
