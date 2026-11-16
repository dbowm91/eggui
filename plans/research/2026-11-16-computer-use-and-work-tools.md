# Computer use and work tools

Research note, 2026-11-16. Not a plan and not an ADR: it records what exists, what
fits this harness, and which decisions a plan would have to make. No code was
changed for it.

Scope: the tools a long-running local agent needs to do general work for one
owner — browser, desktop control, documents (Word, Excel, PowerPoint, PDF,
Markdown), files and shell, communication, vision and speech — plus the
extension and safety machinery that makes those tools survivable in an
autonomous loop. The audience is both Eggbot (the autonomous bot line) and the
ordinary chat harness.

Method: repository inspection of the current tool surface, then external
research read on 2026-11-16. Vendor benchmarks are labelled as vendor claims;
where sources conflict the conflict is recorded rather than resolved by
preference. Nothing here was benchmarked on this machine.

---

## 1. What the harness has today

The tool surface is a fixed set of Rust-defined `ToolDefinition`s in
`crates/eggui-server/src/main.rs` with dispatch beside them, gated per surface by
`ToolAvailability` (`main.rs:21793`):

| Tool | Surface | Notes |
|---|---|---|
| `web_search`, `web_fetch` | chat, scheduled, bot | Eggsearch; `web_fetch` is one to five URLs from the run's own results |
| `research` | chat, deep | bounded retrieval workers returning evidence bundles |
| `list_attachments`, `search_attachments`, `read_attachment` | ordinary chat | read-only over uploaded files |
| `memory_search` | chat, bot | read-only, policy-gated |
| `schedule_task`, `notify_owner` | chat / task | scheduler primitives |
| `set_bot_name`, `bot_schedule_wake`, `bot_check`, `set_bot_continuity`, `memory_propose` | bot only | the bot's own lifecycle |
| `build_software` | chat or scheduled, ready runtime | delegates to a coding workspace |
| `plugin__<id>__<tool>` | chat | loopback MCP plugins |

What is absent is as important as what is present: there is no filesystem tool,
no shell, no browser, no screenshot or desktop control, no document writer, and
no general MCP client. A grep for `read_file`, `write_file`, `shell`, `browser`,
`computer`, `screenshot`, `http_request`, `execute_code` over the server returns
zero tool definitions.

The existing boundaries that any new tool has to respect:

- **Plugins are loopback-only and tiny.** `plugins.rs` opens no SSE worker, keeps
  no long-lived connection, performs only the four calls the MCP Apps host needs,
  pins traffic to loopback, and caps a run at two plugin calls
  (`MAX_PLUGIN_CALLS_PER_RUN = 2`, `plugins.rs:48`). Its own module comment says
  it "is not a general MCP transport" (`plugins.rs:14`).
- **Code execution already exists, but only in a VM.** `eggui-vm` is a signed
  helper over Apple's Virtualization framework; coding workspaces mount an
  owner-chosen folder; bot checks run a ≤32 KiB script for ≤120 s in an offline
  check VM (`bots/checks.rs:27-29`). Nothing runs shell on the host.
- **Document reading exists; document writing does not.** `calamine`,
  `pdf-extract`, `lopdf`, `zip` and `quick-xml` cover extraction
  (`eggui-server/Cargo.toml:45-50`); `printpdf` renders PDFs for research
  reports (`Cargo.toml:40`). There is no DOCX/XLSX/PPTX writer.
- **The provider layer is chat-completions shaped.** That rules out depending on
  a provider's native computer-use toolset, which is delivered through
  Responses-style APIs and proprietary tool schemas.
- **Budgets and approvals are first-class.** Bot token accounting is exact per
  `(run_id, work_source, call_index)`, and ADR-0020 makes capability changes a
  grant-plus-approval problem rather than a tool problem.

The honest summary: EggUI today is a strong *reader* and a weak *actor*. It can
find, read, summarize, remember and schedule. It cannot change anything outside
its own database except by delegating to a coding VM.

---

## 2. The capability map

### 2.1 Browser

Four distinct things get called "browser tool", and they have different costs:

1. **Attach to a real Chrome over CDP.** The owner's Chrome, or a dedicated
   profile, launched with `--remote-debugging-port` and a non-default
   `--user-data-dir` (Chrome 136+ refuses remote debugging on the default
   profile). Full compatibility, real logins, downloads, extensions.
2. **Drive a browser with an accessibility-first agent loop.** Playwright MCP is
   the reference: it returns the accessibility tree with `ref=e5` style handles
   instead of pixels, needs no vision model, and is deterministic
   ([playwright.dev](https://playwright.dev/docs/getting-started-mcp)). Its own
   README now says coding agents increasingly prefer CLI-and-skill workflows
   over MCP because the schemas and trees are token-expensive
   ([microsoft/playwright-mcp](https://github.com/microsoft/playwright-mcp)).
3. **A heavier debugging surface.** `chrome-devtools-mcp` adds performance
   traces, network and console with source-mapped stacks, plus `--autoConnect`
   to the owner's live browser — which its docs describe as bypassing sandbox
   limitations by inheriting tabs, extensions and session state
   ([developer.chrome.com](https://developer.chrome.com/docs/devtools/agents/use-cases/auto-connect)).
   It also ships usage statistics on by default and sends trace URLs to Google's
   CrUX API unless told not to.
4. **A hosted or alternative engine.** Lightpanda (Zig, AGPL-3.0, 1.0 on
   2026-10-02, ~42k stars) claims ~9× faster and ~16× less memory than Chrome
   with partial web-API coverage; Obscura (Rust, Apache-2.0) and Moli (Rust,
   Apache-2.0/MIT) are the other self-hosted engines; Steel (Apache-2.0,
   self-hostable), Browserbase and Browser Use are the hosted options
   ([reviewramble](https://www.reviewramble.com/headless-browsers-for-ai-agents-run-or-rent/),
   [browser-use comparison](https://browser-use.com/posts/browser-automation-tools)).
   Browser Use's own library is MIT and, in 1.0, has the model write Python
   against raw CDP in a persistent REPL
   ([docs.browser-use.com](https://docs.browser-use.com/open-source/introduction)).

Rust-side options are thinner than they look: `chromiumoxide` 0.9 is async CDP
with an explicitly unstable API; `headless_chrome` 1.0.22 is MIT and
Puppeteer-like but misses frames, file pickers and several protocol areas;
`fantoccini` 0.22 is well-maintained but needs a separate WebDriver process;
`browser-commander` wraps all three behind one API (Unlicense). EggUI has
already shown it will hand-write a hardened protocol client rather than adopt a
heavy dependency (`plugins.rs`), so a minimal CDP client over
`tokio-tungstenite` is a legitimate third option — more work, full control, no
Node.

**What matters for a local-first single-user agent:** logged-in state is the
whole point, and it is also the whole risk. A dedicated profile the owner signs
into once gives most of the value; attaching to their live browser should be an
explicit, revocable choice.

### 2.2 Desktop control (macOS)

Every serious implementation has converged on the same shape:

- **Accessibility first.** `AXUIElement` gives a tree with roles, labels, values
  and exact geometry, plus named actions (`AXPress`, `AXIncrement`). Coordinate
  clicks are the fallback for canvas, games and custom-drawn UI, not the default.
- **Screen capture as evidence, not as input.** ScreenCaptureKit for pixels;
  Apple Vision `VNRecognizeTextRequest` for OCR with screen rectangles. Set-of-mark
  overlays bridge the two.
- **A uniform action vocabulary** with typed refusals. `macos-computer-use-kit`
  (AX-first MCP server + CLI) and Peekaboo (CLI + MCP + Swift library, macOS 15+)
  both expose snapshot → ref → act with read-back verification
  ([peekaboo.sh](https://peekaboo.sh/)).
- **Permissions are the architecture.** TCC gates Accessibility (tree reads *and*
  synthetic input), Screen Recording (capture and window titles) and Automation
  (Apple Events), each per binary, keyed to code signature + bundle id + path.
  A grant made after a process starts does not apply to that process; changing a
  CLI's signature makes macOS treat it as a new client and drops the grant.
  macOS 15 reportedly requires a Developer ID with a Team ID for
  ScreenCaptureKit, and macOS 26 appears to require a real `.app` bundle before
  an item is even listed in the Screen Recording pane
  ([ScreenExtend research](https://github.com/ScreenExtend/ScreenExtend/blob/main/docs/research/macos-permissions-tcc.md)).

OpenClaw is the clearest reference architecture for this constraint: one signed
GUI app owns every TCC-facing capability, a headless node service talks to it
over a local Unix socket for exec approvals, and the agent emits a single
`computer.act` command that the node fulfils with a declared provider (Peekaboo
by default, a CUA driver otherwise) with typed errors such as
`COMPUTER_STALE_FRAME` and `COMPUTER_UNSUPPORTED_ACTION`
([OpenClaw IPC](https://docs.openclaw.ai/platforms/mac/xpc),
[computer use](https://docs.openclaw.ai/nodes/computer-use)). The agent never
chooses how a node fulfils the command, and provider selection never falls back
per action.

Model-side computer use is not a shortcut for this harness. All three vendors
use the same loop — screenshot in, structured action out, your code executes it,
new screenshot back — and the tool surfaces are Responses/Interactions shaped,
not chat-completions shaped. OpenAI's `computer-use-preview` is listed as shut
down and OpenAI now recommends that newer models write Playwright or PyAutoGUI
code instead of emitting clicks; Gemini's Computer Use reached general
availability on 2026-10-30 with an `intent` field and optional prompt-injection
detection; Anthropic ships a 17-member computer toolset. Sources disagree on the
exact Anthropic beta/GA timeline, so treat dates as unstable
([MetaPrompt comparison](https://metaprompt.ai/posts/how-computer-use-agents-work),
[Gemini GA](https://agentstacklist.com/trending/gemini/api-computer-use-ga-browser-android-desktop/)).

Open-source GUI agents are useful as harness references, not as dependencies:
UI-TARS's model repo was archived on 2026-11-09 (the Desktop app continues);
UI-TARS-2 reports 47.5 on OSWorld; Agent S3 claims 72.6% on OSWorld, above the
stated human baseline, but that is the project's own README, not independent
evaluation ([UI-TARS-2](https://arxiv.org/html/2509.02544v2)).

### 2.3 Documents

Reading is a solved problem with a real quality gradient:

| Tool | Licence | Strength | Cost |
|---|---|---|---|
| MarkItDown | MIT | fast Office→Markdown, no models | no OCR, tables and columns suffer on PDFs |
| Docling | MIT | layout model, TableFormer, OCR | 1.2 GB env + ~0.5 GB models; ~4 min for a 60-page report on CPU |
| docling.rs | MIT | same models in one binary; much faster; MarkItDown-compatible API | self-benchmarked against Python Docling ground truth; the published `docling-core` crate is the data model, not the whole converter |
| Marker | Apache-2.0 code, RAIL-M weights | best table reconstruction in one test | ~13 min/page on CPU; commercial licence above $5M |
| PyMuPDF4LLM | AGPL-3.0 or commercial | fastest text-layer path | AGPL obligations on a distributed app |
| Unstructured | Apache-2.0 | broad format coverage, Tesseract OCR | slow, Python 3.11–3.13 only |

Sources: [docling.org comparison](https://docling.org/compare/),
[parsebridge](https://parsebridge.com/blog/best-pdf-to-markdown-converters/),
[docling.rs](https://crates.io/crates/docling-core/2.84.0). The practical
conclusion for EggUI: keep the existing extractors as the always-on path, add a
layout-aware path only for tables, columns and scans, and prefer the Rust engine
so the server stays a single binary with no Python.

Writing is where the gap is, and Rust has quietly caught up for Word and Excel:

- **DOCX create:** `docx-rs` 0.4.22 — paragraphs, tables, images, headers,
  footers, TOC, comments.
- **DOCX edit in place:** `docrs` 1.0 — preservation-first find/replace, tracked
  changes, comments, redlines, and Markdown→Word against a reference template
  that supplies styles, numbering, headers and footers. This is the difference
  between "generates a document" and "edits the owner's document without
  destroying it".
- **XLSX create:** `rust_xlsxwriter` (MIT/Apache, same author as Python
  XlsxWriter) — formats, formulas, charts, images, tables, sparklines,
  conditional formatting; **write-only by design**.
- **XLSX edit:** `umya-spreadsheet` (pure Rust read+write); `calamine` for read.
- **PDF:** `printpdf` already in tree; `typst` as a library is the high-quality
  path (Rust, fast, deterministic) for anything with real typesetting.
- **PPTX:** no mature Rust writer. The sane route is a reference deck the owner
  provides, filled through the OOXML parts with `zip` + `quick-xml` — which is
  exactly the machinery `extraction.rs` already uses in the read direction.
- **Escape hatch:** LibreOffice headless (`soffice --headless --convert-to pdf`)
  remains the only faithful render/recalc path, but slim images ship without the
  Writer and Calc filters and fail with "source file could not be loaded"; a
  sandbox that preinstalls only Impress cannot convert DOCX
  ([vm0 issue](https://github.com/vm0-ai/okou/issues/34498)).

The document-agent consensus is a contract, not a library: author Markdown and
structured data, use a reference DOCX for style, and treat Office formats as
render targets. Docxtemplater's split is instructive — templating is the product,
PDF conversion is explicitly delegated to LibreOffice
([docxtemplater.com](https://docxtemplater.com/)).

### 2.4 Files and shell

The design space is narrow and well-trodden: read/write/edit/glob/grep plus one
exec primitive, with the boundary carrying all the meaning.

On macOS the boundary options are: **Seatbelt** (`sandbox-exec`), **App Sandbox**
(entitlements, build-time, not usable for arbitrary child processes), **a Linux
VM** (Virtualization framework), or **nothing**. `sandbox-exec` has been marked
deprecated since 2016, still works through macOS 26/27, has no replacement for
unsigned CLI processes, and is what Claude Code, Codex, Cursor and Gemini CLI all
use for shell confinement
([wal.sh survey](https://wal.sh/research/2026-agent-sandbox-systems/),
[Apple containerization issue](https://github.com/apple/containerization/issues/737)).
Seatbelt is access control, not a hypervisor: no clock, PID or entropy
virtualisation, and it cannot nest.

The survey also records the uncomfortable fact that "sandbox on" is usually not
containment: agent sandboxes cover the shell, while MCP servers, hooks and
built-in file tools run outside them.

EggUI is unusually well placed here: it already owns a signed VM helper and a
workspace supervisor. The strongest available boundary is the one it already
ships, not Seatbelt.

### 2.5 Communication, vision, speech

- **Email:** `himalaya` is a Rust CLI with IMAP, SMTP, JMAP, Gmail REST and
  Microsoft Graph, and its own `himalaya mcp` server that is read-only by
  default ([pimalaya/himalaya](https://github.com/pimalaya/himalaya)). The MCP
  ecosystem around it is large and uneven: the better servers default to
  read-only or draft-only and require out-of-band approval for send, delete and
  calendar writes.
- **Calendar/Office 365:** Microsoft Graph MCP servers expose 60+ tools across
  mail, calendar, files and Teams; Google equivalents exist but are fragmented.
- **OCR/vision:** Apple Vision is on-device, free and good enough for screen
  text; Tesseract (Apache-2.0) for documents; a VLM only when layout reasoning is
  needed.
- **Speech:** `say` for TTS, whisper.cpp (MIT) or Apple's Speech framework for
  STT. Not a priority for work tasks.

### 2.6 Extension machinery

Two open standards now matter, and both are vendor-neutral:

- **MCP** — spec revision `2026-07-28`, with stdio and Streamable HTTP
  transports. The official Rust SDK is `rmcp` 1.2, tokio-based, with a
  child-process stdio client and a reqwest Streamable HTTP client
  ([rust-sdk](https://github.com/modelcontextprotocol/rust-sdk),
  [docs.rs/rmcp](https://docs.rs/rmcp/1.2.0/rmcp/index.html)). This is the
  shortest path from EggUI's loopback-only plugin host to the real ecosystem.
- **Agent Skills** — a `SKILL.md` folder with YAML `name`/`description`, loaded
  by progressive disclosure (metadata always, body on trigger, bundled files on
  demand). Published as an open standard in December 2025 and donated to the
  Linux Foundation's Agentic AI Foundation on 2026-10-22; 70+ platforms, ~1M
  skills published
  ([anthropic.com](https://www.anthropic.com/news/donating-agent-skills-to-the-agentic-ai-foundation)).
  The security record is poor: analyses cited in 2026 report over 99% of
  published `SKILL.md` files carrying at least one "skill smell" and 36% of
  community skills a security flaw
  ([atlan](https://atlan.com/know/ai-agent/ai-agent-skills/what-are-agent-skills/)).

The ecosystem has also settled the "MCP or CLI" argument in practice: both
Playwright MCP and Peekaboo ship CLIs and tell agents to prefer them because
schemas and snapshots are expensive in context, while keeping MCP for clients
that cannot shell out.

---

## 3. What the research says about design

Six findings repeat across independent sources and should be treated as
constraints, not preferences.

1. **Structured state beats pixels.** Accessibility trees and DOM snapshots are
   cheaper, deterministic and debuggable; screenshots are evidence and fallback.
   Every mature tool converged here independently.
2. **Tool granularity is a context decision.** A tool schema is paid on every
   request; a CLI command is paid when used. That is why Playwright, Peekaboo and
   Browser Use all moved toward code-as-action.
3. **The boundary must be a real boundary.** A sandbox that covers the shell but
   not the MCP servers and file tools is not containment. Process, credential and
   network separation are the only controls that hold.
4. **The lethal trifecta is a per-session property.** Private data + untrusted
   content + external communication in one session is exploitable; Meta's Rule of
   Two says hold at most two without a human gate. ATT&CK v20 (2026-10-13) now
   names this: T1698 Indirect Prompt Injection and T1700 AI-Enabled Exfiltration
   ([securitydataworks](https://securitydataworks.com/writing/ai/lethal-trifecta-three-ways/)).
5. **Tool metadata is an attack surface.** Tool poisoning hides instructions in a
   description the user never reads; cross-server shadowing lets one server
   reference another; a rug pull changes an approved server later. Microsoft's
   guidance is to review metadata changes "with the same rigor as changes to
   system prompts" and to apply "least agency, not just least privilege"
   ([eazler summary](https://blog.eazler.com/en/coding-agent-security)).
6. **Provider-native computer use is a moving target.** Models, betas and
   shutdown dates churn quarterly. A harness that owns its observe/act loop and
   its own tool vocabulary survives that churn; one that binds to a vendor
   toolset does not.

---

## 4. Recommended shape for EggUI

A capability ladder, ordered by value per unit of risk. Each rung is a plan, not
a commit; the ordering is the recommendation.

### Rung 0 — keep the invariants

Every new tool inherits: exact accounting per call, bounded output, no secrets in
logs, owner approval for anything irreversible, and a per-surface `ToolAvailability`
gate. No tool bypasses `bot_memory_policy`, the wake-brief predicate, or the
citation contract.

### Rung 1 — documents (highest value, lowest risk)

A `document` tool family that never touches the network and never leaves the
data directory:

- `read_document` extends the existing extraction with a layout-aware path
  (docling.rs behind a feature or an optional download, not in the default
  binary).
- `write_document` takes Markdown + structured data + an optional reference file
  and emits DOCX (`docx-rs`), XLSX (`rust_xlsxwriter`), PDF (`typst` or
  `printpdf`), or fills a reference PPTX through OOXML parts.
- `edit_document` uses `docrs` for preservation-first edits, because "rewrite the
  file" is not an acceptable answer for a contract or a deck.

This rung needs no new permission, no new process and no new network surface. It
turns the agent from a reader into a producer for the single most common office
task.

### Rung 2 — files and shell inside the existing VM

A `workspace` tool family (`list`, `read`, `write`, `edit`, `glob`, `grep`,
`exec`) that operates only inside a coding workspace VM and its mounted folder.
Reuse M001–M004 rather than inventing a second sandbox. Host-side file access
stays limited to the Library and attachment directories, path-scoped, with an
approval for anything outside them.

This is deliberately *not* a host shell behind `sandbox-exec`. Seatbelt is
deprecated, undocumented, non-nestable, and cannot contain a process the harness
did not sign — while the VM is already signed, already supervised and already
carries the repo's threat model.

### Rung 3 — browser

A `browser` tool family backed by a session manager that:

- launches or attaches to a Chrome-family browser with a **dedicated profile**
  and a non-default `--user-data-dir` (Chrome 136+ requirement), headless for
  reads, headed for logged-in work;
- exposes `navigate`, `snapshot` (AX tree with refs), `find`, `click`, `type`,
  `select`, `wait`, `upload`, `screenshot`, `console`, `network` — the
  Playwright-MCP vocabulary, because it is the one agents are trained on;
- caps snapshot bytes and returns diffs when the page changed little;
- treats all page text, console output and network bodies as untrusted;
- never types credentials; the owner signs in once in the dedicated profile.

Attaching to the owner's live browser (the `--autoConnect` shape) should be a
separate, explicitly consented mode, not the default: it inherits every tab,
extension and session the owner has.

Implementation note: Chromium is not a dependency this repo should take lightly.
The three viable paths are a hand-written CDP client over the existing websocket
stack (fits repo style, most work), `chromiumoxide` (fastest to a prototype,
unstable API), or a Playwright sidecar (best fidelity, introduces Node). This is
a decision a plan must make explicitly, with a spike, not an assumption.

### Rung 4 — desktop control

Only with a signed helper that owns TCC, following the OpenClaw shape: a small
`.app` (or an app-bundled helper) with a stable bundle id and signature, a local
Unix socket, a permission map the agent can read, a uniform `computer.act`
vocabulary with typed refusals, and per-action approvals for anything that
changes state outside the agent's own data.

This rung is gated on the same external prerequisite as Coding 007: a Developer
ID identity and notarisation. It should not be planned as though that identity
already exists. Until then the honest UI statement is "desktop control is not
available", not a degraded pixel-clicking mode.

### Rung 5 — general MCP client

Replace the loopback-only plugin host with a real client built on `rmcp`:
stdio child processes and Streamable HTTP, an owner-managed server list, pinned
versions, per-server tool allowlists, per-run call budgets, metadata hashes that
surface a change for review, and no auto-install. This is how the harness gets
email, calendar, GitHub, issue trackers and SaaS without building each one.

The security work is the plan. A general MCP client without pinning, metadata
review, egress policy and per-bot scoping is a remote code execution feature with
a nice UI.

### Rung 6 — skills and evaluation

Adopt the Agent Skills format for procedures (it is the format every other
harness reads), owner-curated only, validated at install, with no secrets in
skill files and no auto-install from a registry. Then measure: a small in-house
task suite (10–20 tasks across documents, browser and files) run against fixtures
in CI, plus optional manual OSWorld 2.0 / WebVoyager runs for external
comparability. Full OSWorld is a VM-farm benchmark; EggUI's own VMs make a
smaller version feasible, and the repo's closure culture already expects exact
commands and honest recording of what was not run.

---

## 5. Cross-cutting decisions a plan must make

| Decision | Options | Evidence |
|---|---|---|
| Browser engine ownership | hand-written CDP / chromiumoxide / Playwright sidecar | Rust crates are unstable or incomplete; Playwright is the fidelity reference but adds Node |
| Where shell runs | existing VM / Seatbelt / host | Seatbelt deprecated and non-nestable; VM already signed |
| Document read path | existing extractors / docling.rs / both | layout and OCR cost real time and disk |
| PPTX strategy | reference-deck fill / sidecar / skip | no mature Rust writer |
| Desktop control | signed helper / defer | TCC requires an app bundle and a stable signature |
| MCP trust model | allowlist + pin + metadata review / per-call approval / both | tool poisoning and rug pulls |
| Trifecta policy | per-bot capability sets / global approval gate / both | Rule of Two; ADR-0020 already owns approvals |

One policy question sits above all of these: **which surfaces get these tools at
all.** The current harness deliberately withholds tools from deep research,
scheduled runs and bots. A bot with memory (private data), web search (untrusted
content) and email (egress) is trifecta-complete by construction. Either its
capability set is pairwise restricted, or every egress action is owner-approved —
and that must be decided once, in the grant model, not per tool.

---

## 6. What not to do

- **Do not build pixel-first desktop control.** It is the most expensive,
  least reliable and least debuggable option, and every mature tool moved away
  from it.
- **Do not take AGPL dependencies into a distributed binary** (PyMuPDF,
  Lightpanda) without deciding the licence question first.
- **Do not bind the harness to a provider's computer-use toolset.** It is not
  available on the chat-completions shape EggUI uses, and it changes quarterly.
- **Do not auto-install MCP servers or skills.** 36% of community skills carry a
  security flaw; a malicious MCP server can hide instructions in its own
  description.
- **Do not treat "sandbox on" as containment** while MCP servers and file tools
  run outside it.
- **Do not ship a document writer that only knows how to create files.** Editing
  the owner's existing document is the actual task.

---

## 7. Candidate plans

Proposals only. Subsystem-local numbering is owned by each roadmap, so the
numbers below are placeholders. The first four were written as plans in the same
pass: Attachments M005 (ready), Coding M009 (ready under ADR-0021), Integration
M014 (blocked on ADR-0022) and Integration M015 (ready under ADR-0023). The owner
also directed per-tool control and owner-added MCP servers; that produced
ADR-0024 and Tools M001, and an amendment to ADR-0017 recording that its "one
coarse delegation tool" clause was about context economy, not a prohibition on
file or shell tools. Rung 4 (desktop) and Rung 6 (skills and evaluation) remain
unwritten for the reasons given with each.

1. **Documents M0xx — author and edit Office documents locally.** Rung 1. Markdown
   as the contract, reference files for style, DOCX/XLSX/PDF writers, PPTX fill,
   layout-aware read behind an option. No network, no new permissions.
2. **Workspace M0xx — files and shell in the coding VM.** Rung 2. Extends the
   coding line rather than adding a second sandbox; the plan is mostly the path
   rules and the approval boundary.
3. **Browser M0xx — an accessibility-first browser tool.** Rung 3. Includes the
   engine spike as an explicit work package and a dedicated-profile login model.
4. **Desktop M0xx — a signed computer-use helper.** Rung 4. Blocked on the same
   Developer ID prerequisite as Coding 007; should be written only when that
   prerequisite is real.
5. **Integration M0xx — a general MCP client.** Rung 5. The security review
   ships first: pinning, metadata review, egress, per-run budgets, per-bot
   scoping.
6. **Skills M0xx — a curated skill library.** Rung 6. Format adoption, validation,
   and the eval suite that says whether any of this made the agent more capable.

Rungs 1 and 2 are the highest value per unit of risk and do not depend on
external prerequisites. Rung 4 does. Rung 5 is the largest security surface and
should not be bundled with anything else.

---

## 8. Not verified

- No tool in this note was benchmarked or installed on this machine. Docling,
  docling.rs, Marker and Unstructured timings are the sources' own measurements,
  on their own corpora, mostly CPU-only.
- The TCC behaviour described (signature-bound grants, macOS 26 `.app`
  requirement, ScreenCaptureKit Team ID requirement) is from third-party
  research and issue reports, not from a test on this host.
- Vendor computer-use availability and shutdown dates conflict across sources
  and should be re-checked before any plan depends on them.
- OSWorld, WebVoyager and Online-Mind2Web figures quoted here are project
  claims unless stated otherwise; none was reproduced.
- The Rust crate versions named are the ones current on 2026-11-16; API stability
  was not assessed beyond what each project states.

---

## 9. Sources

Primary documentation:

- Playwright MCP — https://playwright.dev/docs/getting-started-mcp and
  https://github.com/microsoft/playwright-mcp
- Chrome DevTools for agents — https://developer.chrome.com/docs/devtools/agents/get-started
  and https://developer.chrome.com/docs/devtools/agents/use-cases/auto-connect
- Peekaboo — https://peekaboo.sh/
- macos-computer-use-kit — https://github.com/Sur-Cai/macos-computer-use-kit
- macOS permissions research — https://github.com/ScreenExtend/ScreenExtend/blob/main/docs/research/macos-permissions-tcc.md
- OpenClaw IPC and computer use — https://docs.openclaw.ai/platforms/mac/xpc and
  https://docs.openclaw.ai/nodes/computer-use
- MCP — https://modelcontextprotocol.io/docs/draft/learn/server-concepts,
  https://github.com/modelcontextprotocol/rust-sdk,
  https://docs.rs/rmcp/1.2.0/rmcp/index.html
- Agent Skills — https://www.anthropic.com/research/equipping-agents-for-the-real-world-with-agent-skills,
  https://www.anthropic.com/news/donating-agent-skills-to-the-agentic-ai-foundation
- Docling — https://docling.org/compare/ ; docling.rs — https://crates.io/crates/docling-core/2.84.0
- MarkItDown — https://github.com/hyeonsang010716/OpenDocKit/blob/main/benchmarks/README.md
- Rust document crates — https://crates.io/crates/docx-rs, https://crates.io/crates/docrs/1.0.0,
  https://docs.rs/rust_xlsxwriter/latest/rust_xlsxwriter/, https://docs.rs/crate/umya-spreadsheet/1.1.1
- Rust browser crates — https://crates.io/crates/headless_chrome, https://crates.io/crates/chromiumoxide_cdp,
  https://hysenlabs.com/projects/jonhoo-fantoccini, https://crates.io/crates/browser-commander
- Himalaya — https://github.com/pimalaya/himalaya
- Sandboxing — https://wal.sh/research/2026-agent-sandbox-systems/,
  https://github.com/apple/containerization/issues/737
- Agent security — https://securitydataworks.com/writing/ai/lethal-trifecta-three-ways/,
  https://blog.eazler.com/en/coding-agent-security
- Browser engines and hosting — https://www.reviewramble.com/headless-browsers-for-ai-agents-run-or-rent/,
  https://browser-use.com/posts/browser-automation-tools
- GUI agents — https://arxiv.org/html/2509.02544v2,
  https://metaprompt.ai/posts/how-computer-use-agents-work
- Document toolchain in a sandbox — https://github.com/vm0-ai/okou/issues/34498
