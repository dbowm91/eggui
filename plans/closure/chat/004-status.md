# Chat M004 Closure — Per-conversation instructions

Status: **closed**

Plan: [Chat M004](../../implementation/chat/004-conversation-instructions.md)

## Implementation summary

- Schema (`0006_conversation_instructions.sql`, `0007_run_instructions_snapshot.sql`): `conversations.instructions`, `conversations.model_web_search`, `runs.instructions_snapshot`; `SCHEMA_VERSION` 7.
- API: `PATCH /api/v1/conversations/{id}` returns JSON when updating instructions or `model_web_search`; title-only rename stays `204`.
- UI (`web/src/App.svelte`, `web/src/lib/api.ts`): Instructions disclosure, save, and “Let the model search the web” when Eggsearch is configured.
- `dispatch_run`: instructions system message first, then branch user/assistant, then evidence system message when applicable.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Owner instructions as separate system message, not merged with evidence | Server message ordering in `dispatch_run` |
| Snapshot on run | `RunRecord.instructions_snapshot`; store on `begin_run` / regenerate / retry |
| Export/import | Portable fields with serde defaults; bundle format 1 or 2 depending on journal (tool events bump to 2) |

## Verification

Same commands as [Provider M003 closure](003-status.md). Playwright stream test covers instructions area (`#message-draft` vs Message label) and export assertions accept `format_version` 1 or 2.

## Recommendation

**Closed.**
