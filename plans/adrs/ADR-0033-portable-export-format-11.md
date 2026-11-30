# ADR-0033 — Portable export format 11: summaries and archived prefixes

Status: **proposed**, 2026-11-30. **Not accepted.** Until the owner accepts it,
this ADR authorizes no implementation. It records the decision the Local Ops M002
plan depends on. It does not authorize deleting or rewriting a message, changing
the SQL schema, or exporting wakes, usage, grants or approvals.

Related: [ADR-0028](ADR-0028-portable-export-format-8.md) (portable export),
[ADR-0032](ADR-0032-autonomous-context-continuity-and-background-dreams.md)
(closed-prefix compaction), [Bots M016](../implementation/bots/016-closed-prefix-compaction.md).
Research: [2026-11-30 known-limit remediation](../research/2026-11-30-known-limit-remediation.md).

## Context

Portable export is format 10. It carries conversations, branches, messages,
runs, events, folders, memories, widgets, bots, agents, tasks and the memory
hierarchy. Messages travel as `MessageRecord`, which has no archive marker, and
`conversation_summaries` is not in the bundle at all.

`architecture/conversation-storage.md` records the current rule explicitly:
conversation summaries are derived local continuity data and are excluded from
portable export. That rule was safe while a summary was only a hint: ordinary
provider assembly ignored it, and an imported conversation was simply whole
again.

Bots M016 changed the consequence. A compacted branch hides its archived prefix
from the chat, provider assembly and accounting; the installed summary is the
only representation of those turns. If a bundle carries the archive marker
without the summary, the imported conversation hides a prefix that nothing
replaces, so the provider loses those turns. If it carries the summary without
the marker, the prefix is live again and the summary is redundant. Either half
alone is wrong; both must travel together.

The model-assisted handoff (Bots M019) makes this stronger. A model summary is
not cheaply reproducible: re-deriving it needs the same model, prompt and
budget. Dropping it on export would lose content the owner paid for.

## Decision

Accept all five of the following, or reject the ADR. They are one decision
because each depends on the others.

1. **Format 11 carries conversation summaries.** Every `conversation_summaries`
   row travels with its conversation id, branch id, watermark message id,
   summary text, version, update time, previous summary and update time, and the
   rejected-update count. The summary is content, not a local hint, once it
   defines what a live branch excludes.

2. **Format 11 carries archived message markers.** Each archived message is
   listed by message id and `archived_at_ms`. The message row itself is
   unchanged; the marker is a separate list, so the shared API `MessageRecord`
   does not gain a transport-only field.

3. **The marker and its summary travel together.** On import, an archived marker
   is applied only when the mapped branch has an imported summary whose watermark
   maps to a message on that branch. Otherwise the marker is ignored and the
   messages stay live. A summary that cannot be validated (missing watermark,
   wrong branch, over the byte cap) is dropped rather than installed; its markers
   are ignored with it.

4. **Older formats still import whole.** Formats 1–10 import exactly as today:
   every message live, no summary. That is lossless but un-compacted. Format 11
   is selected by the writer when any summary or archived marker exists; import
   accepts 1–11.

5. **The excluded local state stays excluded.** Wakes, checks, usage ledger,
   grants, MCP approvals, audit rows, drafts, workspace bytes and pending
   questions do not travel. Format 11 changes conversation continuity only.

## Alternatives considered

- **Carry only the archive marker.** Rejected: it hides turns with no summary
  and can silently starve the provider prompt.
- **Carry only the summary.** Rejected: the imported branch is whole, the
  summary is unused, and the compaction state is lost.
- **Keep summaries local-only and explicitly make archived messages live on
  import.** This is the current behaviour and remains the fallback if the ADR is
  rejected. It is lossless, but a model summary the owner paid for is lost, and a
  large compacted conversation re-expands on the target.
- **Export summaries inside every message.** Rejected: duplicates a branch-level
  record per message and makes the watermark ambiguous.
- **A new bundle format instead of version 11.** Rejected: the additive tier
  model already supports this and old bundles must keep importing.

## Consequences

- No SQL migration. The database schema is unchanged; the portable format moves
  to 11.
- New portable types (a summary record and an archived-message marker) and two
  `ExportData` sections with serde defaults.
- Import id maps gain the branch map, and summaries are inserted after messages
  in the same transaction. A summary or marker that fails validation leaves the
  conversation whole, never half-archived.
- The import preview gains summary and archived-message counts.
- `architecture/conversation-storage.md` changes: summaries are derived local
  data *and* portable content when they define a closed prefix. The export
  architecture page documents format 11 and the both-or-neither rule.
- An older build refuses format 11 with the existing unsupported-format error.
  The current build imports 1–11.
- The checksum is computed over the new bundle; old bundles keep validating
  against their own data.

## Compatibility

- Format 10 and below: import unchanged, all messages live.
- Format 11 with a valid summary and markers: the round trip preserves the live
  branch, the summary version and watermark, and the archived count.
- Format 11 with a marker but no valid summary: the conversation imports whole.
  This is a deliberate fail-open, recorded in the import warning.
- No message is deleted on export or import; replace mode still clears local
  conversations as today.

## Affected subsystems

Local Ops (export/import), Persistence (portable bundle, summaries), Memory
(conversation summaries), Bots and Chat (archived prefixes). No provider,
authentication, or workspace change.