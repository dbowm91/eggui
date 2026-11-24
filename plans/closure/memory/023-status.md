# Memory M023 — closure record

Status: **closed.** Implementation commit: `1dfa6bd` (effective write mode follows the final agent grant list). No browser evidence was recorded for this server-side milestone. No schema change or new write tool.

Plan: [Memory M023](../../implementation/memory/023-memory-write-path-under-agent-grants.md).

## Implementation scope

- The run applies the agent's own allowlist, filters the write tools, and resolves the mode from the final `ToolSet`; that mode is stored in run state and drives the brief and tool description.
- A provisional wake brief makes no write claim. Dispatch replaces its rule only after the final tool set is known; an absent tool yields `None`.
- `architecture/memory.md` and `architecture/agents.md` state the final-allowlist rule.

## Requirement evidence

| Requirement | Evidence |
|---|---|
| 1. Identity/grant rows agree with the final tool set | `effective_memory_write_mode_covers_identity_and_grant_matrix` (`crates/eggui-server/src/agents.rs`); `agent_memory_write_tools_follow_the_final_grants` (`crates/eggui-server/src/main.rs`) |
| 2. Harness engineer has no write tool or write claim | `agent_memory_write_tools_follow_the_final_grants` seeds the persistent child with only `memory_harness_log`, then asserts mode `None`, no write tool/description, and no write claim in context (`crates/eggui-server/src/main.rs`) |
| 3. Brief, description and result agree with present tools | `brief_write_rule_matches_the_effective_mode` (`crates/eggui-server/src/bots/brief.rs`); `agent_memory_write_tools_follow_the_final_grants` also checks an absent-tool call returns `memory_scope_forbidden` (`crates/eggui-server/src/main.rs`) |
| 4. No scope widening or added tool | `resolve_agent_memory_write_tools` and `apply_memory_write_filter` only attenuate the set (`crates/eggui-server/src/main.rs`); the grant-matrix and Harness engineer tests verify the absent-tool case |
| 5. Focused and broad gates pass | Server bin: 928 passed, 0 failed, 5 ignored; store: 295 passed, 0 failed; core: 23 passed; Clippy clean; cargo fmt clean; web check 0 errors/0 warnings, build passes, web tests 1,047 passed across 103 files |

## Acceptance and limits

The Harness-engineer case is seeded as a persistent direct-child agent named `Harness engineer` with the production lead's tool allowlist; it does not invoke the private provisioning helper. No M023-specific browser evidence was recorded.

## Handoff

M023 closes the generated lead's false write claim; its grant list can only remove a path.
