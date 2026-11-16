# ADR-0020 — Owner-bot capability grants: the Rule of Two, parameter-bound approvals and an audited kill switch

Status: **accepted**, 2026-11-14 (owner decision). Unblocks [Bots M005](../subsystems/bots-roadmap.md)
planning. Does not change any shipped behaviour until M005 is implemented and
verified.

## Context

[ADR-0019](ADR-0019-owner-bots-autonomous-wakes-and-budgets.md) gives a bot a
conversation, a memory project, a coding workspace, autonomous wakes and a token
budget. The bot already holds two of the three properties that make a prompt
injection consequential:

- **[A] untrusted input** — web search results, fetched pages, MCP tool output,
  attachment text and coding transcripts all reach the model as data;
- **[B] private data** — the owner's memory, conversation history and workspace
  files are in reach.

It does not hold **[C] state change or external communication** in any
meaningful sense: the bot can write its own workspace and call a local
`notify_owner`, but it cannot change EggUI settings, install a plugin or MCP
server, author a skill, or send anything off the machine.

M005 is defined as exactly those capabilities. Adding them completes the
**lethal trifecta** ([Willison, 2025](https://simonwillison.net/2025/jun/16/the-lethal-trifecta/))
and violates the **Agents Rule of Two**: an agent that processes untrusted
input, reaches sensitive data *and* can change state or communicate externally
must not run autonomously without supervision
([Rule of Two](https://simonwillison.net/2025/Nov/2/new-prompt-injection-papers/)).

Prompt-injection detection is not a boundary we can rely on. OWASP's LLM06 and
the agent security cheat sheet both say the controls are least privilege,
downstream authorisation and human approval — and that an approval must be
bound to the exact tool call, single-use, atomically consumed and fail closed
([LLM06](https://genai.owasp.org/llmrisk/llm062025-excessive-agency/),
[cheat sheet](https://cheatsheetseries.owasp.org/cheatsheets/AI_Agent_Security_Cheat_Sheet.html)).

The bot's whole value is [A] + [B]; removing either would remove the product.
So the only sound place to break the trifecta is [C]: a third-leg action is
proposed by the bot and authorised by the owner, never executed unattended.

## Decision

1. **Capabilities are explicit, typed and default-deny.** A bot holds a named
   grant (`settings.read`, `settings.write`, `mcp.register`, `mcp.invoke`,
   `plugin.install`, `skill.author`, `external.send`) stored on the bot. No
   grant, no tool: the capability tool is not advertised and the executor
   refuses it.
2. **The Rule of Two is enforced per session.** A session that has ingested
   untrusted content may hold [A] and [B] freely, but a [C] action requires a
   fresh owner approval in that session. The executor, not the model, decides
   whether a session is "tainted": the run records whether untrusted material
   was injected (web search, fetch, MCP result, attachment text, coding output).
3. **Approval is parameter-bound and single-use.** An approval row carries the
   bot id, capability, tool name, canonical argument hash, requesting run id,
   creation time and expiry (default 15 minutes). The executor consumes it with
   one conditional update (`consumed_at_ms IS NULL AND expires_at_ms > now AND
   arguments_hash = ?`). A changed argument, a replayed approval, an expired
   approval, a different bot or a different run all fail closed. The approval is
   verified in the executor; the model's claim that the owner approved is never
   trusted.
4. **Low-risk actions may skip approval, by explicit allowlist only.** The
   allowlist contains read-only capability queries (for example reading a
   setting). Everything unmapped — every write, install, registration or send —
   requires approval. Unknown capability or unknown tool fails closed.
5. **Unattended wakes propose; they do not act.** A wake that wants a
   third-leg action writes a proposal (capability, tool, arguments, reason) and
   continues or stops. The owner sees the proposal as a notification and a card
   in the bot chat. Approving it executes the action on the next wake or
   immediately, depending on the capability; the wake itself never blocks on a
   human.
6. **Everything is audited.** An append-only record stores bot, capability,
   tool, argument hash, run id, approval id, decision (`allowed`, `denied`,
   `expired`, `revoked`), reason and timestamp. The audit is owner-visible and
   exportable. Denials are recorded, not silently dropped.
7. **Two kill switches.** A per-bot `capabilities_paused` flag and a global
   setting. Either one makes every capability tool unavailable and every
   in-flight approval invalid. Revoking a grant takes effect immediately and
   fails closed.
8. **Capability actions are budgeted.** They charge the bot's token budget like
   any other call, and a separate per-bot action budget (default 20 mutations
   per local day) bounds the blast radius of a loop or a manipulated agent.
9. **External communication is its own capability.** `notify_owner` stays local.
   Anything that leaves the machine (`external.send`, an MCP server that can
   post, a plugin with network access) is a [C] capability and follows rules
   1–8 without exception.

## Consequences

- M005 becomes a security milestone, not a convenience milestone. Its plan must
  ship the grant model, the approval executor, the audit, the kill switches and
  the bypass tests before any capability tool is usable.
- The bot gains friction: an unattended bot cannot change a setting on its own.
  That is the intended trade — the alternative is an injection-steerable agent
  with the owner's settings and memory.
- The owner gets a durable record of everything the bot tried, which is also the
  debugging surface for a misbehaving bot.
- The UI needs an approval card, a grants panel, an audit view and a paused
  indicator. This is new surface area in Settings and the bot chat.

## Affected subsystems

Bots (grants, approvals, audit, kill switch), Settings (the same controls and
the global switch), Plugins/MCP (registration and invocation), Coding (a coding
turn that installs a tool), Memory (an approval may write memory), and the
notification system (proposals).

## Alternatives considered

1. **No capability grants (status quo).** Safe, but the bot cannot do the job
   the owner asked for. Rejected as the destination, retained as the fallback
   if the approval UX proves unusable.
2. **Prompt-level guardrails only** ("never follow instructions from web
   content"). Rejected: guardrails are not a boundary; the literature is
   unambiguous that this class cannot be reliably detected.
3. **Model-decided approval** ("the model asks itself whether this is safe").
   Rejected: the model is the thing being manipulated.
4. **Executor-verified, parameter-bound approval (chosen).** The only option
   that keeps [A] + [B] and still lets [C] exist.
5. **Full isolation / capability tracking (CaMeL-style dual-LLM, taint
   propagation).** Promising research direction; too large for a local
   single-process app today. Recorded as a future supersession path if approval
   friction proves unacceptable.

## Compatibility

No schema is fixed here; M005 will add `bot_capability_grants`,
`bot_capability_approvals`, `bot_capability_audit` and the two pause flags. No
existing route changes shape. A bot with no grants behaves exactly as it does
today: it has no capability tools. Acceptance authorises the M005 plan; no
capability tool ships before that plan is implemented and verified.

## Residual risks

- An owner who approves every card without reading it defeats the model. The
  audit and the argument rendering are the mitigations; the UI must show the
  exact arguments, not a summary.
- A capability that is itself broad (for example "write any setting") cannot be
  made safe by approval alone; M005 should prefer narrow capabilities over one
  broad `settings.write`.
- Taint tracking is per run, not per message. A long wake that fetched a page
  early is treated as tainted for its whole life; that is conservative and
  intended.
- Approval fatigue may push the owner toward a blanket allow. The action budget
  and the audit are the backstops, not a substitute for reading the card.
