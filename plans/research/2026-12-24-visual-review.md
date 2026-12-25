# Visual review — desktop and mobile — 2026-12-24

Status: research note; no product code changed. Baseline `84a4e99`.

Method: ran the built EggUI server on isolated port 4280 with a local mock provider (4191), captured 33 screenshots at 1440×900 and 390×844, and measured viewport overflow, visible text below 12 px, and tiny controls. Screenshots were captured to temporary storage for review; closure evidence for the remediation is recaptured under `plans/closure/chat/031/screenshots/`.

## Measured baseline

- No horizontal overflow at either 1440 or 390 for the reviewed routes (chat empty/conversation, Connections, Settings tabs, Space pages/files/page, Agents, Scheduled, Command palette, three sampled themes).
- No visible text below 12 px in the reviewed states.
- The input labelled "Attach files" is intentionally visually hidden (1×1); this is an accessibility/implementation pattern, not a visual defect.
- Five improvement findings were confirmed visually and by source:
  1. **Theme card description clipped on a phone** — `web/src/app.css:5230+` applies `white-space: nowrap; text-overflow: ellipsis` to `.theme-option-copy small`; at 390 px "Ember Glass" reads "Brass · terrac…".
  2. **Bot settings numeric fields are full-width** — numeric inputs in `BotsSettings.svelte` and `BotWakePanel.svelte:175` consume the full row; the wake/budget controls look like text fields rather than bounded numbers.
  3. **Agents "View root activity" is oversized** — `AgentsPage.svelte:195` renders a wide primary-looking button inside the team card.
  4. **Empty chat onboarding is not centered** — `MessageList.svelte:76-89` / `.chat-onboarding` (`app.css:2290`) sits in the upper-left of the message area rather than centered vertically and horizontally.
  5. **Connections "Models (N)" has weak affordance** — `ConnectionCard.svelte:39-41` uses `btn btn--ghost btn--sm`, visually reading as plain text beside the card's other actions.

## Theme inventory

Current catalog has ten themes: nine dark and one light (`dark, light, tidal, plum, ember, pine, azure, scarlet, magenta, lime`). Four additional palettes are proposed in `plans/implementation/chat/031-visual-review-and-themes.md`: two warm/cool light palettes (`paper`, `mint`), a rose light palette (`blush`), and a cool dark palette (`slate`). Every enumeration and boot surface must stay in sync: `web/src/lib/theme.svelte.ts`, `web/src/app.css`, `web/public/theme-boot.js`, `web/src/lib/plugin-bridge.ts`, `web/src/lib/components/layout/CommandPalette.svelte`, and their tests/browser gates.
