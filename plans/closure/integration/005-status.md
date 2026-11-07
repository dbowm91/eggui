# Integration M005 Closure — Deep research and composer tools

Status: **closed**

Plan: [Integration M005](../../implementation/integration/005-deep-research-and-tool-picker.md)

ADR: [ADR-0005](../../adrs/ADR-0005-expanded-search-budget-and-deep-research.md)

Roadmap: [integration roadmap](../../subsystems/integration-roadmap.md)

## Implementation summary

- Standard model search now permits four searches, six fetches, and eight provider requests. A search requests up to eight cards with two excerpts; the provider-facing tool allowlist remains exactly `web_search` and `web_fetch`.
- `@deepresearch` and the composer tools list run a server-owned deep pass before generation: Eggsearch `research_search` at deep depth, up to 24 cards in eight groups, then `batch_fetch` over at most eight suggested sources with at most two URLs per domain and 6,000 focused characters per source.
- Deep evidence is persisted before generation. A bounded system brief reports source/domain coverage, multi-domain support counts, conflicts, gaps, and a validation protocol; the model must prefer corroborated claims, mark single-source claims provisional, report disagreements, and cite only supplied IDs.
- Deep runs use an extended eight searches, twelve fetches, and twelve provider requests. Stop drops the in-flight deep future; a failed deep pass continues with ordinary model search and a visible warning.
- Tool choice is stored as a typed `tool` part in existing message content JSON. Visible text, auto-titles, and provider user messages are clean; older `@deepresearch` text markers remain accepted for compatibility.
- The composer paperclip was replaced by `+`. A data-driven tool registry powers `+` and the inline `@` filter with keyboard navigation, availability reasons, and mobile-safe layout. Deep research is the default tool; Attach files remains available in the list.

## Requirements and evidence

| Requirement | Evidence |
|---|---|
| Standard budget no longer exhausts at two searches | Playwright `standard search allows four focused searches` sends five search calls: the first four execute, the fifth receives `Search budget exhausted`, and the model still answers. |
| Broader result variety | Model search requests eight cards and two Eggsearch excerpts; explicit Sources search now defaults to eight cards. |
| Deep research uses extended, multi-source retrieval | Client parser and deep pipeline tests cover grouped sources, claims, gaps, conflicts, suggested fetch URLs, and focused batch extracts. Playwright verifies two fixture sources are persisted with fetched snapshots. |
| Deep research validates factuality signals | The server brief includes independent-domain counts, conflicts, gaps, and a validation protocol. Playwright asserts the final provider request contains the brief and source IDs. |
| Deep research takes longer and is visible | Playwright asserts planning, reading, and coverage activity. Live Eggsearch smoke took 4.1 seconds and emitted all three stages. |
| Tool is explicit and default | `deepresearch` is the first/default entry in the registry. It is disabled with a reason when web search is off, Eggsearch is unavailable, or `research_search`/`batch_fetch` is missing. |
| `@` filters as the user types | Playwright types `Compare @dee`, sees the filtered Deep research entry, presses Enter, and observes `@deepresearch` insertion. |
| `+` lists tools and attachments | Playwright opens `Tools and attachments`, verifies Deep research, Attach files, and the `@deepresearch` hint. |
| Marker/title/prompt stays clean | The stored user message contains a separate `{type:"tool",name:"deepresearch"}` part; the title, rendered prompt, and provider user text contain no marker. |
| Attachments remain functional | Existing attachment browser coverage remains green with the hidden file input behind the tools list. |
| Trust/URL/cancellation boundaries hold | Deep URLs come only from Eggsearch research results; source text remains framed untrusted; no generic MCP call is added; the deep future is dropped on Stop. |

## Verification

```text
cargo fmt --all -- --check
  passed

cargo clippy --workspace --all-targets --locked -- -D warnings
  passed

cargo test --workspace --all-targets --locked -- --test-threads=1
  eggui-core 1, eggui-integrations 20, eggui-server 27,
  eggui-store 27 (75 total) — passed

npm --prefix web run check
  0 errors, 0 warnings

npm --prefix web run test
  6 files, 20 tests passed

npm --prefix web run build
  passed; JS 1,102.44 kB (336.49 kB gzip),
  CSS 85.14 kB (16.37 kB gzip); existing Vite advisory remains

EGGUI_E2E_PORT=4183 npm --prefix web run test:e2e
  19 tests passed
```

Live smoke used real Eggsearch 0.4.4 at `http://127.0.0.1:11320/mcp` and the loopback fixture provider. A final deep run of “Compare Axum and Actix Web for a production Rust API” completed in 4.1 seconds with 12 persisted sources, 8 fetched focused extracts, a clean title, and the three deep activity stages. No provider key or secret was printed or stored in evidence.

## Screenshots

- `plans/closure/integration/005/screenshots/tools-menu-desktop.png`
- `plans/closure/integration/005/screenshots/tool-mention-filter-desktop.png`
- `plans/closure/integration/005/screenshots/deep-research-desktop.png`

## Known limits

- Factuality support is evidence qualification, not a guarantee. The model can still ignore corroboration guidance or overstate a single-source claim.
- Deep research is explicit and user-invoked; models cannot choose it themselves, and ordinary chats do not pay its latency.
- The deep brief and fetched extracts consume additional context, though all counts and character caps are finite.
- Redirecting Eggsearch to a remote or generic MCP server remains unsupported.
- A restart during deep research still settles the run as interrupted; the deep pass is not resumed.

## Recommendation

**Closed.** Search has enough budget to refine and verify ordinary questions, deep research provides a distinct longer multi-source path with explicit corroboration signals, and the composer tools surface is keyboard-accessible with attachments preserved.
