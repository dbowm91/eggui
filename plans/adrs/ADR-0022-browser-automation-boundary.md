# ADR-0022 — Browser automation boundary

Status: **accepted**, 2026-11-17 (owner directive: accept the boundary and start
Integration M014). Authorizes
[Integration M014](../implementation/integration/014-accessibility-first-browser-tool.md).
Amends the integration roadmap's "later, not implementation-authorized" list,
which previously forbade any tool beyond the ADR-0009 search allowlist.

Related: [ADR-0002](ADR-0002-narrow-eggsearch-tool-loop.md) (the narrow tool
loop), [ADR-0004](ADR-0004-web-search-default-on.md) (search defaults),
[ADR-0009](ADR-0009-adaptive-web-search-budgets-and-search-subagent.md) (the
current allowlist), [ADR-0010](ADR-0010-in-chat-charts-widgets-and-plugins.md)
(the sandboxed second origin), [ADR-0020](ADR-0020-owner-bot-capability-grants.md)
(the Rule of Two and grants).

## Context

EggUI can retrieve the web but cannot use it. `web_search`, `web_fetch` and
`research` read pages that Eggsearch already resolved; there is no way to sign in
to a site, fill a form, click through a flow, download a file behind a button, or
read a page that only exists after JavaScript runs. For a local-first personal
agent, that is the largest single gap between "can answer" and "can do the work".

The research pass of 2026-11-16 surveyed the field. Three findings are stable
across independent implementations:

1. **Accessibility-first beats pixels.** Playwright MCP, Chrome DevTools for
   agents, Peekaboo and macos-computer-use-kit all expose a structured tree with
   stable element references and use screenshots as evidence or fallback.
2. **Context cost decides the interface.** A tool schema is paid on every
   request; a CLI command is paid when used. Playwright's own README now says
   coding agents prefer CLI-and-skill over MCP for that reason.
3. **Logged-in state is the point and the risk.** Attaching to the owner's live
   browser inherits every tab, extension and session. A dedicated profile gives
   most of the value with a fraction of the blast radius.

The alternatives are unattractive. A Playwright sidecar adds a Node runtime to a
Rust server that has deliberately avoided one (the plugin host hand-writes its
MCP client for that reason). Bundling Chromium adds a browser update pipeline and
a large licence surface. Pixel-only control is the most expensive and least
debuggable option. A hosted browser contradicts local-first.

Rust CDP crates exist but are not a foundation: `chromiumoxide` 0.9 states that
its API is unstable and incomplete, `headless_chrome` misses frames, file pickers
and several protocol areas, and `fantoccini` needs a separate WebDriver process.
This repository has already chosen to hand-write a hardened protocol client when
the dependency does not meet its bar (`plugins.rs`).

## Decision

1. **The harness drives a Chrome-family browser over CDP, accessibility-first.**
   The primary observation is the accessibility tree with stable references;
   screenshots are evidence and fallback, never the default input.
2. **No bundled browser and no Node sidecar in the default build.** The tool
   attaches to an owner-installed Chrome, Chromium, Edge or Brave. A bundled
   engine or a Playwright bridge is a later ADR.
3. **A dedicated profile is the default.** The profile lives under the data
   directory (`browser/profile`), is owned by EggUI, and is never the owner's
   default Chrome profile. The owner signs in to a site manually, once, in that
   profile.
4. **Live-browser attach is opt-in and revocable.** Attaching to the owner's
   running browser (the `--autoConnect` shape) is a Settings choice, default off,
   stated in plain language as inheriting all tabs and sessions. It is never the
   default and never silent.
5. **URL policy is enforced before navigation.** `http` and `https` only;
   `file://`, `chrome://`, `devtools://`, `view-source:` and `javascript:` are
   refused. Loopback, private, link-local and unique-local addresses are refused
   by default; an owner-managed allowlist may permit specific hosts. Every
   navigation is checked, including redirects and subresource-initiated
   top-level navigations.
6. **No credential entry.** The tool refuses to type into a password field and
   never stores credentials. The owner signs in; the session cookie stays in the
   dedicated profile.
7. **No model-authored JavaScript.** Page evaluation is limited to
   server-authored helpers (scroll, focus, measure). A `Runtime.evaluate` with a
   model-supplied script is not part of this line.
8. **Page content is untrusted data.** Snapshots, console output, network bodies
   and downloaded files are wrapped as data and never as instructions. This
   matches ADR-0014's rule for attachment text.
9. **The surface is closed and budgeted.** A fixed tool vocabulary, at most 40
   actions per run, 64 KiB per snapshot, 4 screenshots, 10 minutes of wall clock,
   and one live session per profile.
10. **Bots do not get the browser in this line.** A browser can post forms and
    send messages, so it is a [C]-leg capability under ADR-0020. Bot access needs
    a named grant added by Bots M005; until then the tools are ordinary-chat only.
11. **The implementation is a minimal CDP client over a websocket.** The plan
    begins with a spike that must prove navigate, accessibility snapshot, click
    and type against Chrome stable before the rest proceeds; if it fails, the
    milestone stops for re-planning rather than silently swapping engines.

## Consequences

- The harness can complete flows that have no API: forms, portals, dashboards,
  downloads behind a button, JavaScript-only pages.
- The browser becomes a second untrusted-content channel with the same handling
  rules as attachments and search results.
- The owner must install a browser and, for logged-in work, sign in once. That is
  a real setup step, not a hidden requirement.
- The CDP client is code this repository owns. It is bounded to a subset, but it
  is a long-lived maintenance surface and must be tested against a pinned Chrome
  version.
- A dedicated profile is a second cookie store on disk. It is inside the data
  directory, excluded from export, and deletable from Settings.

## Affected subsystems

Integration (the tool surface and budgets), Chat (tool advertisement, activity,
download cards), Settings (browser enablement, headed mode, live attach, private
hosts, profile reset), Library (downloaded files), and Bots (deferred until the
ADR-0020 grant exists).

## Alternatives considered

1. **Playwright MCP as a sidecar.** Highest fidelity, fastest to a prototype, and
   rejected for the default build: Node runtime, large schemas, a second process
   to supervise, and a licence/dependency surface this repo has avoided.
2. **Bundle Chromium.** Rejected: update pipeline, size, and a second browser
   security surface.
3. **Pixel-first computer use.** Rejected: expensive, unreliable, and every
   mature implementation moved away from it.
4. **Hosted browser infrastructure.** Rejected: contradicts local-first and puts
   the owner's sessions in a third party.
5. **Minimal CDP subset against an owner-installed browser (chosen).** The
   smallest design that is honest about the boundary.

## Compatibility

No schema. No existing route changes. The tools are additive and default-off in
Settings. `web_search`, `web_fetch` and `research` are unchanged; the browser does
not replace them and is not used by deep research. An older web build ignores the
new activity labels and download parts.

## Residual risks

- A prompt-injected page can attempt to steer the agent. The controls are: no
  credential entry, a dedicated profile, URL policy, per-run budgets, and a
  visible action log. None of them is a detector.
- A logged-in dedicated profile is a durable credential. It is one directory;
  Settings must be able to delete it, and export must never include it.
- Chrome's remote-debugging interface is powerful. The client connects to a
  loopback port it started itself, with a random port and a per-run user-data
  directory; it never exposes the port beyond loopback.
- The private-address block is a policy, not a network sandbox. A page can still
  reach the public internet, which is the point.
