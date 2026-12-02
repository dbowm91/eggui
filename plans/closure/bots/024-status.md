# Bots M024 — closure record

Status: **closed**, with the plan's live wake check not run and stated below.

Implemented in the uncommitted working tree on 2026-12-02; commit pending. No schema, no
new setting and no new event.

Plan: [Bots M024](../../implementation/bots/024-surface-run-budgets.md).
Decision: ADR-0009 is unamended; ADR-0019, ADR-0025 and ADR-0036 apply as cited.

## Implementation scope

- `RunSurface` (`crates/eggui-server/src/main.rs:15762`) and `resolve_run_surface`
  (`:15771-15783`) distinguish a bot wake, an agent wake and chat from the wake records
  already used for tool availability. An ambiguous pair falls back to chat with a warning.
- `run_budget` (`:15786-15810`) selects `ResearchBudget::deep_exhaustive` for deep
  research, `ResearchBudget::thorough` for a bot or agent surface when `max_tier` is
  Thorough, and `ResearchBudget::standard` otherwise. It keeps the M011 run-level worker
  share alongside the profile caps.
- `dispatch_run` resolves the surface at `:16263-16279`, calls `run_budget` with the
  Standard baseline and the Thorough deadline at `:16281-16288`, and builds the
  `BudgetClock` from the selected profile's deadline at `:16290`. The coding
  `clock.extend` path is unchanged (`:15672`).
- `budget_exhaustion_label` (`:15813-15847`) names every exhausted dimension —
  `provider requests`, `tool calls`, `searches`, `fetches` — and falls back to
  `deadline` or `run budget`. No new event type is emitted.
- Docs: `architecture/bots.md:1068-1070` (wake envelope and the Thorough deadline),
  `architecture/agents.md:207-209` (lead/subagent envelope and the tier cap), and
  `architecture/search-integration.md:65-66` (ADR-0009's numbers govern chat; bot and
  agent runs use Thorough unless the cap says otherwise).

## Requirements to evidence

| # | Requirement | Result | Evidence |
|---|---|---|---|
| 1 | A bot wake and an agent run resolve the Thorough profile by default. | PASS | `run_budget_matrix_respects_surface_max_tier_and_deadline` (`main.rs:24706`) asserts 60 provider requests, 50 tool calls, 20 searches, 30 fetches and the Thorough deadline for both the Bot and Agent rows. |
| 2 | An ordinary chat resolves the Standard profile exactly as before. | PASS | `ordinary_chat_budget_is_byte_identical_to_legacy_standard_profile` (`:24815`) compares the debug bytes of the resolved chat budget against the legacy Standard budget. |
| 3 | Deep research resolves its exhaustive profile exactly as before. | PASS | The deep row of the matrix test (`:24706`) asserts the exhaustive 60/50/40/60 shape and the independent deep deadline. The deep branch is unchanged. |
| 4 | `web_search_max_tier = standard` gives Standard on bot and agent runs. | PASS | The Bot and Agent rows with `SearchTier::Standard` in the matrix test assert 16/14/6/8 and the Standard deadline. |
| 5 | A run exhausting the profile still produces a final answer or the existing `budget_exhausted` outcome, and the label names the dimension that bound it. | PASS | `budget_exhaustion_label_names_each_limit_dimension` (`:24880`) asserts one label per dimension plus the deadline label. The finalization path is not modified by this work, so the existing outcome is retained. |
| 6 | The daily budget still stops a run before the profile is exhausted. | PASS | `a_bot_run_stops_before_the_next_model_call_when_the_budget_is_spent` (`:38701`) drives a bot run with a 50-token allowance and asserts the provider is not called again; the store-side bot budget tests are unchanged and green. |
| 7 | The full gate set passes. | PASS | `cargo fmt` exit 0; Clippy exit 0; server 1,023 passed, 0 failed, 6 ignored; store 334 passed, 0 failed. |

## Gates

Run by the parent on the final tree.

| Command | Result |
|---|---|
| `cargo fmt --all -- --check` | Exit 0. |
| `cargo clippy --workspace --all-targets -- -D warnings` | Exit 0. |
| `cargo test -p eggui-server -- --test-threads=1` | 1,023 passed, 0 failed, 6 ignored. |
| `cargo test -p eggui-store -- --test-threads=1` | 334 passed, 0 failed. |

At the point this milestone landed the server suite reported 1,015 passed; the final
count includes the later A012 and M028 work.

## Selection matrix

| Surface | `max_tier` | Profile | Provider requests | Tool calls | Searches | Fetches |
|---|---|---|---|---|---|---|
| Chat | any | Standard | 16 | 14 | 6 | 8 |
| Bot wake | Thorough | Thorough | 60 | 50 | 20 | 30 |
| Agent wake | Thorough | Thorough | 60 | 50 | 20 | 30 |
| Bot wake | Standard | Standard | 16 | 14 | 6 | 8 |
| Agent wake | Standard | Standard | 16 | 14 | 6 | 8 |
| Deep research | any | Exhaustive | 60 | 50 | 40 | 60 |

The table is asserted by `run_budget_matrix_respects_surface_max_tier_and_deadline`
(`main.rs:24706`).

## Deviations recorded

- The resolver is a free function beside the budget selection rather than a new type. It
  reads the surface from `bot_wake`/`agent_wake`, which the dispatch already holds, so no
  new field is carried on the run.
- No new setting, migration, route or event was added. The profile is derived from the
  surface and the existing `web_search_max_tier`.
- ADR-0009 was not amended. Its scope remains ordinary chat, and its Thorough numbers are
  now also used by bot and agent runs when the tier cap allows.

## Known limits

- **No live wake that crosses 14 tool calls was run.** The plan's §10 live check — one bot
  wake completing more than 14 tool calls, its run record showing Thorough, and the same
  task in chat stopping at Standard — is not in the evidence. The change is proven by unit
  and integration tests, not by an observed wake against a live provider.
- No before/after run records exist for a wake or a chat, because the live check was not
  run.
- The work is uncommitted; no commit hash exists.

## Recommendation

`closed`, with the §10 live check recorded as unrun rather than waived. The selection
matrix, the chat regression guard, the tool-call boundaries, the deadline split, the
exhaustion label and the daily-budget pre-emption all have executable evidence.

## Handoff

A per-bot or per-agent envelope remains unplanned. This milestone deliberately uses the
surface as the only input; an owner-requested per-bot setting would be a new setting and a
new plan.
