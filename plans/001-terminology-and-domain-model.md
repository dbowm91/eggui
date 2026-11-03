# EggUI Terminology and Domain Model

Status: normative terms for planning and implementation.

## Primary entities

- **Instance**: one EggUI process + local data store with one human owner; no tenant service.
- **Provider connection**: saved endpoint, auth reference, transport limits and capability hints. It may point to Eggpool, Ollama/LM Studio via compatible surface, or another direct API.
- **Model reference**: stable connection-scoped model identifier; upstream model names may be duplicated between connections. Display name and feature support are advisory/capability-qualified.
- **Conversation**: durable identity, title, timestamps, organization metadata and currently selected branch tip. It is not an upstream Responses conversation ID.
- **Message**: immutable authored content/version with role, parts (text/image/file references), parent/branch relationship and source metadata. Edits make replacement versions.
- **Branch**: one visible path through the message-version graph. Alternative assistant generations and edits remain navigable.
- **Generation run**: one application-owned attempt to generate an assistant result; persists model, effective settings, lifecycle, event sequence and terminal status.
- **Stream event**: versioned, ordered, idempotently replayable typed change in a run, e.g. text delta, reasoning delta, tool summary, usage update, terminal.
- **Draft**: client-side or explicitly persisted unsent composer contents, tied to conversation context; never a sent message.
- **Attachment**: locally confined stored object with content hash, MIME verified by sniffing, byte length and owner; referenced from immutable message parts.
- **Search citation**: link between retrieved evidence and the assistant content/run that used it; provenance is kept separate from model-authored text.
- **Context window policy**: app-level rules for selecting historical messages/summaries; not equivalent to Eggpool router context accounting.

## Run states

`queued` -> `streaming` -> one of `completed`, `cancelled`, `failed`, `interrupted`. `queued` may fail/cancel before first event. No state transition from terminal back to streaming. A new retry creates a new run/branch; a transport EOF without final protocol evidence is `interrupted`, not `completed`.

The browser disconnect is not by definition a user cancellation. Server-side work has an explicit ownership/lifetime policy, persisted before dispatch. A user stop action is idempotent and should interrupt upstream work and settle the run as cancelled. Server process crash leaves a run recoverable as interrupted on next startup.

## Dependency statuses

`proposed`, `ready`, `active`, `blocked`, `closing`, `closed`, `conditionally closed`, `superseded`. `ready` means all hard dependencies closed and interface dependencies stable; `closed` requires a closure record and verified evidence. No task in this fresh repository is closed.

Dependencies are **hard** (must close first), **interface** (may build against an agreed contract), **soft** (parallel work possible), or **operational** (landable but needs final device/browser evidence).

Work classes: **invariant**, **capability**, **infrastructure**, **polish**. Infrastructure is never announced as a user capability without its consumer path.
