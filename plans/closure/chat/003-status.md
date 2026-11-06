# Chat M003 Closure — Chat-first workspace

Status: **closed**

Plan: [Chat M003](../../implementation/chat/003-chat-first-workspace.md)

## Implementation

Working tree on top of `e3a850ef809dff913ca542f5d8d28d90ee643550`. No commit was created. The Connections form keeps the model-discovery URL and the OpenCode session checkbox from Provider M002.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| `/` opens the chat workspace, not the connections hero | Playwright `bundled workspace loads...` expects heading "Start a chat" and zero "Bring your model home" hits. A client route does the same. |
| Connections remain one step away and keep discovery URL plus session checkbox | Same test activates Connections and checks both fields, then adds and removes a connection without showing the env-var name in the page. |
| Empty state with zero connections points at Connections | Screenshot `empty-desktop.png`. The test starts with no fixture connections. |
| Sidebar leads with New chat; search, folders, and import/export stay in a disclosure | "Organize and export" is collapsed on the empty screenshot. The stream test opens it and still exports, validates import, searches, files, pins, and archives. |
| Keyboard creates a chat without visiting Connections when a connection exists | Stream test focuses `.chat-welcome` "New chat" and presses Enter. |
| Draft survives reload; Enter sends; stop, retry, and branch navigation still work | Existing stream test, updated only for the new first screen and exact "Chat" button name. |
| Eggsearch strip is explicit and bounded | With the integration enabled, the stream test searches, fetches, and checks Include before send. Screenshot `stream-desktop.png`. |
| Hidden strip does not block send | `chat sends when the web-search strip is hidden` stubs `enabled: false` and still receives "streamed fixture". The search label count stays 0. |
| HTML in a user message is not injected | Stream test still expects zero `img` elements for the `<img onerror>` prompt. |
| Desktop and 390px have no horizontal overflow | Both viewports in the shell test and again inside the stream test. |
| Composer stays reachable during a long stream | Stream test fills the composer while `long-model` is generating and asserts the fill finishes in under 1 second. The workspace is locked to the viewport so the composer is not clipped. |

Screenshots:

- `plans/closure/chat/003/screenshots/empty-desktop.png`
- `plans/closure/chat/003/screenshots/empty-mobile.png`
- `plans/closure/chat/003/screenshots/connections-desktop.png`
- `plans/closure/chat/003/screenshots/stream-desktop.png`

## Verification

```text
npm --prefix web run check          0 errors, 0 warnings
npm --prefix web run test           3 passed
npm --prefix web run build          passed
npm --prefix web run test:e2e       9 passed
```

Rust clippy and `cargo test --workspace --all-targets --locked -- --test-threads=1` passed in the same tree. Counts are in the Provider M002 closure. Playwright used the local mock provider, not OpenCode Go.

## Documentation

`architecture/chat-flow.md` now describes the chat-first shell, persisted drafts, sanitized Markdown and math, and the explicit Eggsearch strip. `architecture/supported-features.md` no longer says attachments are unimplemented. `README.md` says the app opens on chat.

## Recommendation

**Closed.** A missing live Go smoke does not block this milestone. Provider M002 remains conditionally closed until that smoke is recorded.
