# 2026-12-02 — A 390-pixel audit of every route

Origin: the owner's instruction on 2026-12-02, *"work on optimizing this for mobile
viewing."* The owner then chose the scope: the **Settings defects only**.

Every number below was measured against the running server at `127.0.0.1:4173` in a
390x844 context (`hasTouch: true`, `isMobile: true`), using the Playwright build
already in `web/node_modules`. The implementation that follows is
[Chat M019](../implementation/chat/019-settings-mobile-viewing.md).

## Method

Three passes, in order:

1. **Sweep.** Visit every route, record the document's horizontal overflow, every
   element whose right edge passes the viewport, and every interactive control under
   40 pixels.
2. **Isolate.** For each defect, measure the ancestor chain to find which box is
   oversized and which ancestor clips it.
3. **Ablate.** Inject candidate CSS into the served stylesheet through Playwright's
   route interception and re-measure, so the fix is chosen by measurement and not by
   inspection. The page's Content Security Policy forbids inline styles, so the
   injected sheet has to arrive as the real stylesheet.

## What the sweep found

### Sound, with no action

| Route | Result |
|---|---|
| `#/chat` (empty) | Composer 110px, no overflow |
| `#/chat/<conversation>` | 4 messages, bubbles 322px, header 43px, composer 84px, no overflow; message actions resolve to opacity 1 under `(hover: none)` |
| Drawer | 340px wide, full height, 48 row controls, row actions visible without hover |
| Model picker | 348px wide, fits in 390 |
| Command palette and search dialog | 370px wide, 494px tall, no overflow |
| Library, Agents, Groups, Owner queue, Scheduled, Connections | Zero overflow on every route |
| Project home | Zero overflow (a 390px test already exists) |

### The three defects

**1. The selected Settings tab is off-screen.** `.settings-tabs` is `overflow-x: auto`
with `scrollWidth` 766 and `clientWidth` 358, and nothing scrolls it. `scrollLeft`
stayed **0** on every deep link:

| Deep link | Selected tab | Right edge | Visible |
|---|---|---|---|
| general | General | 95 | yes |
| search | Search & research | 253 | yes |
| tools | Tools & extensions | 414 | **no** |
| memory | Memory | 501 | **no** |
| bots | Bots | 560 | **no** |
| coding | Coding | 639 | **no** |
| data | Data & schedule | 782 | **no** |

Five of seven. The strip is scrollable by hand, so this is a presentation defect rather
than a dead end, but a deep link is the ordinary way into a Settings section.

**2. The Coding panel is clipped, not scrollable.** The `sha256:` digest is one
unbreakable token. It sizes its grid track to 553.891 pixels inside a 324-pixel body;
the `.coding-image-row` measures 554 pixels and the card 610 pixels in a 390-pixel
window. The card's own scrollWidth equals its clientWidth (356 = 356), so the card does
not scroll — the overflow escapes and `.app-content` (`overflow-x: hidden`) clips it.
"Verify runtime", the workspace fields and the hint text are cut off mid-glyph.

**3. A check-row's label and its hint run together.** The hint is an inline `<span>`
nested inside the label's span, so the rendered text reads
`Allow coding in chatThe model builds software in a workspace VM.` — no space, no
break. **This reproduces at 1280 pixels too**, so it is a markup defect at every width
rather than a mobile regression. The same markup appears on the Data tab's three
scheduled-task rows and in the Scheduled task editor's web-search row. The house
already has the right pattern: `.dialog-option-help` gives the same nested hint
`display: block; margin-top: 2px`.

## The ablation

Each set was injected and re-measured. "Non-tab overflow" excludes the tab strip,
whose own scrolling is the intent.

| Rule set | Non-tab overflow | `.page-scroll` scrollWidth |
|---|---|---|
| baseline | 15 | 598 |
| `min-width: 0` on rows | 1 | 598 |
| `max-width: min(460px, 100%)` on fields | 73 | 626 |
| `overflow-wrap: break-word` on the digest | 73 | 626 |
| `word-break: break-all` on the digest | **0** | **390** |
| `overflow-wrap: anywhere` on the digest | **0** | **390** |

`overflow-wrap: anywhere` alone is enough and is the better of the two working rules:
`break-word` does not work at all, because it does not affect min-content sizing, and
`break-all` breaks the digest at any character rather than only where it must.

## Why the defects survived

`foundation.spec.ts` already narrows the viewport to 390 pixels and scans the Settings
page for accessibility — but it visits the **General** tab only:

```ts
await page.setViewportSize({ width: 390, height: 844 });
await gotoSettings(page, 'general');
await scanAccessibility(page, 'settings at 390px');
```

The other six tabs were never visited at that width, and the check asserts
accessibility rather than layout, so it would not have caught a clipped card even for
General. The 390-pixel Settings coverage that does exist — `memory.spec.ts`'s "memory
settings survive a mobile viewport" — asserts `scrollWidth > innerWidth` on the Memory
tab, which is the right assertion, but only on the one tab where it passes.

That gap is why the corrective milestone adds a gate over all seven tabs.

## A note on the environment

Two runs in one session must never overlap: they share the binary and the configuration
directory. And every run needs a **fresh** configuration directory, because the shared
`target/e2e-config` accumulates one connection per run, each pointing at that run's
mock-provider port, so a later run's model-discovery request reaches a dead port and
fails with a 502.
