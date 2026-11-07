# ADR-0003 — Frontend design system and accessible primitives

Status: accepted as a planning decision (2026-11-06). This authorizes the dependency and styling direction for Chat M005. It does not authorize a Tailwind/shadcn-svelte migration, a SvelteKit migration, a remote asset dependency, a runtime Node requirement, or a weakening of the Content-Security-Policy.

Related: `plans/000-long-term-specification.md`, `plans/adrs/ADR-0001-local-first-rust-server-and-compiled-web-ui.md`, `plans/implementation/chat/005-modern-workspace-overhaul.md`, `architecture/runtime-and-http.md`, `web/package.json`, `web/index.html`.

## Context

EggUI already has the right frontend foundation: Svelte 5 with runes, Vite, a small TypeScript API boundary, and a compiled SPA embedded by the Rust server. The current UI does not have a usable design system. `web/src/App.svelte` is a 960-line component, `web/src/style.css` is a collection of global one-off rules, and the interface relies heavily on 9–11px type and native controls with inconsistent focus treatment. Chat M005 cannot reach a coherent, accessible result by continuing to add selectors to that stylesheet.

The application also has constraints that rule out several common UI shortcuts:

- The server serves a strict `Content-Security-Policy` with `default-src 'self'; script-src 'self'; style-src 'self'`. Inline scripts, inline style attributes, remote fonts, and a CDN are not acceptable.
- The packaged application has no runtime Node process. Dependencies must build into `web/dist` and be served as same-origin static assets.
- The product is local-first. It must not fetch fonts, icons, scripts, analytics, or styles from a third party at runtime.
- The UI has to support dialogs, menus, a model combobox, a command palette, tooltips, disclosures, and a mobile drawer. Hand-rolling these controls without a tested focus/keyboard model would create accessibility debt faster than it removes styling debt.
- The existing app has no generic UI kit. A large styled component framework would introduce a second visual language and make the local-first bundle harder to audit.

## Alternatives

1. **Native elements and hand-built primitives, no new UI dependency.** Smallest dependency surface and complete styling freedom. Rejected for M005 because an accessible combobox, menu, dialog, tooltip, and command palette are not trivial to implement correctly, and the plan cannot absorb that risk alongside the full workspace redesign.
2. **Keep the current CSS and restyle incrementally.** Lowest immediate migration cost, but it preserves the monolithic component and the global specificity problem. It does not create reusable primitives or a token contract. Rejected.
3. **Tailwind CSS 4 plus shadcn-svelte and Bits UI.** Strong ecosystem and fast component authoring. Deferred. It adds a utility-CSS migration across every existing surface, increases the styling and build surface, and is unnecessary for the small component vocabulary in M005. It can be reconsidered through a new ADR if the tokenized CSS layer becomes a bottleneck.
4. **A complete styled UI kit such as Skeleton, Flowbite Svelte, or daisyUI.** Rejected. These impose a visual language, often add theme infrastructure and icon assumptions, and make it harder to meet the specific warm local-first palette, small bundle, and CSP constraints without fighting the kit.
5. **Headless Bits UI primitives plus a small tokenized CSS system, Lucide icons, and self-hosted variable fonts.** Chosen. It supplies the hard interaction behavior without imposing a look, keeps the CSS layer small enough to audit, and fits the existing Svelte 5 and Vite stack.

## Decision

Keep Svelte 5 and Vite. Introduce a local design system in `web/` with the following pieces.

### Styling

- Use semantic CSS custom properties for color, typography, spacing, radius, elevation, focus, and motion. Keep light, dark, and cyber red/green/blue appearance in one token layer.
- Use component-scoped Svelte styles and data attributes for variants and states. Remove `web/src/style.css` as the global dumping ground; retain only token, reset, and base rules in a small global stylesheet.
- Do not introduce Tailwind, UnoCSS, shadcn-svelte, or a utility-class framework in M005. Styling should remain readable as CSS and portable if the component library changes later.
- Use `rem` with a 16px root. No visible text below 12px. Chat prose is 16px.
- Use CSS classes, data attributes, and CSS custom properties for visual state. Do not use inline `style` attributes in Svelte markup. Direct CSSOM property assignment inside a library is allowed but must be verified under the CSP gate below.

### Accessible primitives

Use **Bits UI 2.x** (MIT) as the headless interaction layer for controls that require managed focus and ARIA behavior, including dialog, alert dialog, combobox, dropdown menu, popover, tooltip, command, collapsible, tabs, checkbox, and switch. Style the rendered elements with the local tokens and scoped CSS. Prefer the child-snippet API or data attributes rather than overriding internal markup.

Bits UI declares `@internationalized/date` as a peer dependency. Install the peer package (Apache-2.0) only as required by the package manager; do not add date components in M005. If a future feature needs date controls, treat that as a separate feature decision.

Do not add `svelte-sonner`, `mode-watcher`, `vaul-svelte`, or a general toast/theme/drawer runtime in M005. Build the small toast queue and theme controller locally so their markup, live-region behavior, storage keys, and CSP behavior remain under this repository's control. Implement the mobile drawer with a Bits UI dialog styled as a sheet unless that primitive fails the CSP gate.

### Icons and fonts

- Use `@lucide/svelte` (ISC) for interface icons. Import individual icons so the bundle includes only used glyphs. Every icon-only control has an accessible name. Icons are supplementary, not the only text or state indicator.
- Use self-hosted **Inter Variable** and **JetBrains Mono Variable** from Fontsource (OFL-1.1). Prefer the Latin subset and system fallbacks. Do not use Google Fonts, a CDN, or a remote `@import`.
- Include the font license notices in the repository and in the packaged third-party notices as appropriate. Fonts are bundled as same-origin assets.

### Development-only test dependencies

- Add `@axe-core/playwright` (MPL-2.0) for automated accessibility scans. It is a dev dependency and is not shipped in the application bundle.
- Add `@testing-library/svelte` (MIT) and a DOM test environment if component tests require them. These are dev dependencies.
- Keep Playwright as the browser-level gate. Use its built-in screenshot assertions for visual regression.

Observed versions at drafting: Svelte 5.57.3, bits-ui 2.20.6, @lucide/svelte 1.70.0, @fontsource-variable/inter 5.3.0, @fontsource-variable/jetbrains-mono 5.3.0, @axe-core/playwright 4.14.0, @testing-library/svelte 5.4.2. Pin compatible ranges in `web/package.json` and record exact resolved versions in `web/package-lock.json`. Svelte 5.57.3 satisfies Bits UI's `svelte >=5.33` peer range.

### CSP and style-injection rule

The existing CSP remains unchanged. The following are not allowed in application code:

- Inline `<style>` blocks or `style="..."` attributes in Svelte markup or exported HTML.
- `element.setAttribute('style', ...)` or assignment to `element.style.cssText`.
- Inline `<script>` blocks or inline event-handler attributes.
- Remote stylesheets, fonts, scripts, or images.

Direct CSSOM property assignment such as `element.style.overflow = 'hidden'` is permitted by current CSP semantics and may appear inside a dependency, but the final stack must pass a browser CSP smoke covering dialogs, menus, comboboxes, tooltips, toasts, drawers, and both themes. Bits UI has had reported scroll-lock/style-attribute CSP issues in other environments. Use its documented `preventScroll` and text-selection options where applicable, add a regression check, and replace the affected primitive with a local dialog/drawer if a violation remains. Do not add `'unsafe-inline'`, a nonce, or a hash to `style-src` for this redesign.

### Performance and bundle rules

- Record the built bundle size before dependency changes and after each work package. Prefer route-level code splitting for Settings and Connections if the initial bundle grows materially.
- Tree-shake Bits UI, Lucide, and Fontsource. Do not import a full icon set or all font subsets.
- Fonts use `font-display: swap` and system fallbacks. No layout-shifting font-only hero.
- The initial workspace must not wait for a remote dependency or a font network request. All assets are same-origin and embedded in the packaged build.
- If the dependency set causes a measurable first-paint regression on the same local hardware, split routes, reduce imports, or reconsider the stack before closure. Do not silently accept a slower app.

## Consequences

Positive: a small, auditable styling layer; accessible interaction primitives; a coherent multi-palette system; no CDN or runtime Node; reusable components for the M005 shell, chat, connections, and settings; an explicit path to remove any primitive that violates CSP or accessibility requirements.

Negative: Bits UI adds a runtime dependency and a small amount of JavaScript; CSS primitives still need local design work; Fontsource adds font assets; the team must maintain a local token layer instead of relying on a framework's defaults; the chosen stack is intentionally narrower than a full design-system package.

The decision is reversible. Removing Bits UI and the visual packages does not affect stored conversations, the Rust server, the HTTP API, or the provider contract. The CSS token layer and component boundaries remain useful even if the primitive library changes.

## Compatibility and migrations

- No database, API, export, event, or storage migration.
- `web/package-lock.json` changes. `npm ci` remains the install command.
- The built SPA remains embedded by the Rust server. Verify that hashed `.woff2` files are served with the correct content type and that the CSP does not block the font assets.
- Existing browser support targets current Chrome, Safari, and Firefox with modern CSS and CSSOM behavior. No legacy browser is added to the support matrix.
- Existing Playwright tests are updated to role, label, and stable test-id selectors as the markup changes. No class-based test is left failing as known debt.
- The CSP is a hard compatibility gate. A stack that cannot operate under `style-src 'self'` is rejected or replaced, not accommodated by weakening the header.

## Affected subsystems

- **Chat UX:** all M005 component, styling, routing, and accessibility work.
- **Foundation:** static asset serving and MIME coverage for font files; CSP verification.
- **Local Ops:** bundle-size and packaged-distribution evidence; font license notices.
- **Provider, Persistence, Attachments, Integration:** no contract changes. The UI continues to use the existing HTTP client and server-owned state.

## Supersession

This ADR may be superseded if the tokenized CSS layer cannot support the component vocabulary, if Bits UI cannot pass the CSP/accessibility gates, or if a later plan adopts a utility-CSS or full component-library approach. A superseding ADR must repeat the CSP, bundle, license, and local-first analysis. Do not silently introduce Tailwind, shadcn-svelte, a remote font host, or an inline-style CSP exception under this decision.
