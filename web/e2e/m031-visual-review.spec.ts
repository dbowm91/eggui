import { mkdir, writeFile } from 'node:fs/promises';
import { resolve } from 'node:path';
import AxeBuilder from '@axe-core/playwright';
import { expect, test, type APIRequestContext, type Locator, type Page } from '@playwright/test';
import { gotoSettings } from './settings-nav';
import { mockProviderUrl } from './test-config';

const port = process.env.EGGUI_E2E_PORT ?? '4173';
const origin = 'http://127.0.0.1:' + port;
const headers = { Origin: origin, 'Content-Type': 'application/json' };
const evidence = process.env.EGGUI_M031_EVIDENCE_DIR ?? resolve(process.cwd(), '../plans/closure/chat/031');
const screenshots = resolve(evidence, 'screenshots');
const measurements: Record<string, unknown> = {};

type ThemeCase = {
  id: string;
  label: string;
  description: string;
  color: string;
  bg: string;
  accent: string;
  added: boolean;
};

const themeCases: ThemeCase[] = [
  { id: 'dark', label: 'Dark', description: 'Ink and violet', color: '#000000', bg: '#000000', accent: '#a78bfa', added: false },
  { id: 'light', label: 'Light', description: 'Frosted bright', color: '#eef4f8', bg: '#eaf1f6', accent: '#087ea4', added: false },
  { id: 'tidal', label: 'Tidal Glass', description: 'Teal glass · slate', color: '#071014', bg: '#071014', accent: '#84b9b1', added: false },
  { id: 'plum', label: 'Plum Mist', description: 'Plum mist · rose', color: '#100b12', bg: '#100b12', accent: '#b69bc9', added: false },
  { id: 'ember', label: 'Ember Glass', description: 'Brass · terracotta', color: '#100d0a', bg: '#100d0a', accent: '#c7a578', added: false },
  { id: 'pine', label: 'Pine Glass', description: 'Pine · sage/lilac', color: '#08100d', bg: '#08100d', accent: '#8eaf9a', added: false },
  { id: 'azure', label: 'Azure Ink', description: 'Azure · periwinkle', color: '#060a12', bg: '#060a12', accent: '#5b8dee', added: false },
  { id: 'scarlet', label: 'Scarlet Ink', description: 'Scarlet · copper', color: '#140705', bg: '#140705', accent: '#ee4b2d', added: false },
  { id: 'magenta', label: 'Magenta Ink', description: 'Magenta · sky', color: '#160719', bg: '#160719', accent: '#d95fd0', added: false },
  { id: 'lime', label: 'Lime Ink', description: 'Lime · gold', color: '#0b1104', bg: '#0b1104', accent: '#a8e05f', added: false },
  { id: 'paper', label: 'Paper', description: 'Warm cream · brass', color: '#f4ecdc', bg: '#f4ecdc', accent: '#7a531f', added: true },
  { id: 'mint', label: 'Mint', description: 'Airy mint · sage', color: '#e9f5ef', bg: '#e9f5ef', accent: '#2f6b53', added: true },
  { id: 'blush', label: 'Blush', description: 'Soft rose · berry', color: '#f9e9ed', bg: '#f9e9ed', accent: '#8b3a55', added: true },
  { id: 'slate', label: 'Slate', description: 'Cool slate · steel', color: '#0d141c', bg: '#0d141c', accent: '#6fa3d2', added: true }
];

const addedThemes = themeCases.filter(item => item.added);
const addedThemeIds = new Set(addedThemes.map(item => item.id));
const paletteTokens = [
  '--bg', '--bg-soft', '--surface', '--surface-raised', '--surface-strong', '--border', '--border-strong',
  '--text', '--muted', '--faint', '--accent', '--accent-ink', '--accent-text', '--accent-weak', '--accent-2',
  '--danger', '--danger-weak', '--success', '--success-weak', '--warning', '--warning-weak', '--focus',
  '--overlay', '--selection', '--glass', '--glass-strong', '--glass-border', '--glow', '--glow-2',
  '--shadow-popover', '--shadow-card', '--code-bg', '--code-text', '--code-border', '--theme-color'
];

test.beforeAll(async () => {
  await mkdir(screenshots, { recursive: true });
});

test.afterAll(async () => {
  await mkdir(evidence, { recursive: true });
  await writeFile(resolve(evidence, 'browser-measurements.json'), JSON.stringify(measurements, null, 2) + '\n');
});

test.describe.configure({ timeout: 120_000 });

const browserErrors: string[] = [];

test.beforeEach(({ page }) => {
  browserErrors.length = 0;
  page.on('pageerror', (error) => {
    browserErrors.push('pageerror: ' + error.message);
  });
  page.on('console', (message) => {
    if (message.type() === 'error') browserErrors.push('console: ' + message.text());
  });
});

test.afterEach(() => {
  expect(browserErrors, 'the browser must not log errors').toEqual([]);
});

async function waitForApp(page: Page) {
  await expect(page.locator('.app-shell')).toBeVisible();
  await expect(page.locator('.app-shell')).toHaveAttribute('aria-busy', 'false');
}

async function gotoChat(page: Page) {
  await page.goto('/#/chat');
  await waitForApp(page);
  await expect(page.locator('.chat-workspace')).toBeVisible();
}

async function settleLayout(page: Page) {
  await page.evaluate(() => new Promise<void>((resolve) => {
    requestAnimationFrame(() => requestAnimationFrame(() => resolve()));
  }));
}

async function assertNoOverflow(page: Page, label: string) {
  const widths = await page.evaluate(() => ({
    scrollWidth: document.documentElement.scrollWidth,
    bodyScrollWidth: document.body.scrollWidth,
    innerWidth: window.innerWidth
  }));
  expect(widths.scrollWidth, label + ' document width').toBeLessThanOrEqual(widths.innerWidth + 1);
  expect(widths.bodyScrollWidth, label + ' body width').toBeLessThanOrEqual(widths.innerWidth + 1);
}

async function assertNoTinyText(page: Page, label: string) {
  const tiny = await page.evaluate(() => {
    const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    const small: Array<{ text: string; size: number }> = [];
    let node: Node | null;
    while ((node = walker.nextNode())) {
      const text = (node.textContent ?? '').trim();
      if (!text) continue;
      const parent = node.parentElement;
      if (!parent) continue;
      const style = getComputedStyle(parent);
      if (style.display === 'none' || style.visibility === 'hidden') continue;
      const range = document.createRange();
      range.selectNodeContents(node);
      const rects = Array.from(range.getClientRects()).filter(rect => rect.width > 0 && rect.height > 0);
      if (!rects.length) continue;
      const size = Number.parseFloat(style.fontSize);
      if (Number.isFinite(size) && size < 12) small.push({ text: text.slice(0, 40), size });
    }
    return small;
  });
  expect(tiny, label + ' has visible text below 12px').toEqual([]);
}

type Rgb = [number, number, number];
function parseHex(value: string): Rgb {
  const match = value.trim().match(/^#([\da-f]{6})$/i);
  if (!match) throw new Error('Expected a six-digit color token, got ' + value);
  return [0, 2, 4].map(offset => Number.parseInt(match[1].slice(offset, offset + 2), 16)) as Rgb;
}
function luminance(value: string) {
  const channels = parseHex(value).map(channel => {
    const normalized = channel / 255;
    return normalized <= 0.04045 ? normalized / 12.92 : ((normalized + 0.055) / 1.055) ** 2.4;
  });
  return channels[0] * 0.2126 + channels[1] * 0.7152 + channels[2] * 0.0722;
}
function contrast(foreground: string, background: string) {
  const first = luminance(foreground);
  const second = luminance(background);
  return (Math.max(first, second) + 0.05) / (Math.min(first, second) + 0.05);
}
function glassBorderComposite(border: string, surface: string) {
  const match = border.match(/^rgb\((\d+)\s+(\d+)\s+(\d+)\s*\/\s*(\d+)%\)$/i);
  if (!match) throw new Error('Expected an alpha glass border, got ' + border);
  const foreground = [Number(match[1]), Number(match[2]), Number(match[3])];
  const base = parseHex(surface);
  const alpha = Number(match[4]) / 100;
  return '#' + foreground.map((channel, index) => Math.round(channel * alpha + base[index] * (1 - alpha)).toString(16).padStart(2, '0')).join('');
}

async function auditPalette(page: Page, item: ThemeCase) {
  const actual = await page.evaluate((tokens) => {
    const css = getComputedStyle(document.documentElement);
    const values: Record<string, string> = {};
    for (const token of tokens) values[token] = css.getPropertyValue(token).trim();
    return values;
  }, paletteTokens);
  const value = (token: string) => actual[token];
  if (addedThemeIds.has(item.id)) {
    for (const token of paletteTokens) {
      expect(value(token), item.id + ' supplies ' + token).not.toBe('');
    }
    expect(value('--bg').toLowerCase()).toBe(item.bg);
    expect(value('--theme-color').toLowerCase()).toBe(item.color);
  }
  const checks: Array<[string, string, string, number]> = [
    ['normal text on base', value('--text'), value('--bg'), 4.5],
    ['normal text on surface', value('--text'), value('--surface'), 4.5],
    ['muted text on base', value('--muted'), value('--bg'), 4.5],
    ['muted text on surface', value('--muted'), value('--surface'), 4.5],
    ['faint text on base', value('--faint'), value('--bg'), 4.5],
    ['faint text on surface', value('--faint'), value('--surface'), 4.5],
    ['accent button label', value('--accent-ink'), value('--accent'), 4.5],
    ['accent text on weak surface', value('--accent-text'), value('--accent-weak'), 4.5],
    ['focus indicator on base', value('--focus'), value('--bg'), 3],
    ['danger status on semantic surface', value('--danger'), value('--danger-weak'), 4.5],
    ['success status on semantic surface', value('--success'), value('--success-weak'), 4.5],
    ['warning status on semantic surface', value('--warning'), value('--warning-weak'), 4.5]
  ];
  if (item.id !== 'dark' && item.id !== 'light') {
    checks.push(['strong boundary on surface', value('--border-strong'), value('--surface'), 3]);
    checks.push(['glass boundary on surface', glassBorderComposite(value('--glass-border'), value('--surface')), value('--surface'), 3]);
  }
  const ratios: Record<string, number> = {};
  for (const [name, foreground, background, minimum] of checks) {
    const ratio = contrast(foreground, background);
    ratios[name] = Number(ratio.toFixed(2));
    expect(ratio, item.id + ' ' + name + ': ' + foreground + ' on ' + background).toBeGreaterThanOrEqual(minimum);
  }
  measurements['contrast-' + item.id] = ratios;
}

async function auditAxe(page: Page, label: string) {
  // Theme palette changes animate; finish those transitions so contrast is
  // measured on the settled palette rather than a mid-fade blend.
  await page.evaluate(() => {
    for (const animation of document.getAnimations()) {
      try {
        animation.finish();
      } catch {
        // Infinite animations stay running; they are decorative only.
      }
    }
  });
  const result = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
    .analyze();
  const severe = result.violations.filter(item => item.impact === 'serious' || item.impact === 'critical');
  expect(severe.map(item => ({
    id: item.id,
    impact: item.impact,
    nodes: item.nodes.length,
    targets: item.nodes.map(node => ({ target: node.target, summary: node.failureSummary, html: node.html }))
  })),
  label + ' has serious or critical axe findings').toEqual([]);
}

function escapeRegex(value: string): string {
  return value.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
}

function themeOption(page: Page, item: ThemeCase): Locator {
  return page.getByRole('button', { name: new RegExp('^' + escapeRegex(item.label) + '(?:\\s|$)') });
}

async function selectTheme(page: Page, item: ThemeCase) {
  const option = themeOption(page, item);
  await expect(option).toHaveCount(1);
  await option.click();
  await expect(option).toHaveAttribute('aria-pressed', 'true');
  await expect.poll(() => page.locator('html').getAttribute('data-theme')).toBe(item.id);
  await expect.poll(() => page.evaluate(() => localStorage.getItem('eggui.theme'))).toBe(item.id);
  await expect(page.locator('meta[name="theme-color"]')).toHaveAttribute('content', item.color);
  const swatch = await option.locator('.theme-swatch').evaluate((element) => {
    const css = getComputedStyle(element);
    return { background: css.getPropertyValue('--swatch-bg').trim(), accent: css.getPropertyValue('--swatch-accent').trim() };
  });
  expect(swatch).toEqual({ background: item.bg, accent: item.accent });
}

async function resetBots(request: APIRequestContext) {
  const bots = await (await request.get('/api/v1/bots')).json() as Array<{ id: string }>;
  for (const bot of bots) {
    await request.delete('/api/v1/bots/' + bot.id, { headers: { Origin: origin } });
  }
}

async function resetConversations(request: APIRequestContext) {
  const conversations = await (await request.get('/api/v1/conversations?include_archived=true&limit=200&offset=0')).json() as Array<{ id: string }>;
  for (const conversation of conversations) {
    await request.delete('/api/v1/conversations/' + conversation.id, { headers: { Origin: origin } });
  }
}

async function deleteAllConnections(request: APIRequestContext) {
  const connections = await (await request.get('/api/v1/connections')).json() as Array<{ id: string }>;
  for (const connection of connections) {
    await request.delete('/api/v1/connections/' + encodeURIComponent(connection.id), { headers: { Origin: origin } });
  }
}

test('all fourteen themes apply, persist, and keep copy readable and contrast-safe on desktop and phone', async ({ page }) => {
  test.setTimeout(600_000);
  await page.setViewportSize({ width: 1440, height: 900 });
  await gotoSettings(page, 'general');
  await waitForApp(page);
  await expect(page.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible();
  await expect(page.locator('.theme-option')).toHaveCount(themeCases.length);
  expect(await page.locator('.theme-option-copy strong').allTextContents()).toEqual(themeCases.map(item => item.label));
  expect(await page.locator('.theme-option-copy small').allTextContents()).toEqual(themeCases.map(item => item.description));
  await assertNoOverflow(page, 'theme grid desktop');

  for (const item of themeCases) {
    await selectTheme(page, item);
    await auditPalette(page, item);
    if (item.added) {
      await assertNoOverflow(page, item.id + ' settings desktop');
      await assertNoTinyText(page, item.id + ' settings desktop');
      await auditAxe(page, item.id + ' settings desktop');
      await page.screenshot({ path: resolve(screenshots, item.id + '-settings-desktop.png'), fullPage: true });
    }
    await page.reload();
    await waitForApp(page);
    await expect(page.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible();
    await expect(page.locator('html')).toHaveAttribute('data-theme', item.id);
    await expect(page.locator('meta[name="theme-color"]')).toHaveAttribute('content', item.color);
    expect(await page.evaluate(() => localStorage.getItem('eggui.theme'))).toBe(item.id);
    if (item.added) {
      await gotoChat(page);
      await expect(page.locator('html')).toHaveAttribute('data-theme', item.id);
      await expect(page.locator('meta[name="theme-color"]')).toHaveAttribute('content', item.color);
      await assertNoOverflow(page, item.id + ' chat desktop');
      await assertNoTinyText(page, item.id + ' chat desktop');
      await auditAxe(page, item.id + ' chat desktop');
      await page.screenshot({ path: resolve(screenshots, item.id + '-chat-desktop.png'), fullPage: true });
      await gotoSettings(page, 'general');
      await waitForApp(page);
      await expect(page.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible();
      await expect(page.locator('.theme-option')).toHaveCount(themeCases.length);
    }
  }

  await page.setViewportSize({ width: 390, height: 844 });
  await gotoSettings(page, 'general');
  await waitForApp(page);
  await expect(page.locator('.theme-option')).toHaveCount(themeCases.length);
  await settleLayout(page);
  const copyGeometry = await page.evaluate(() => Array.from(document.querySelectorAll<HTMLElement>('.theme-option')).map((option) => {
    const small = option.querySelector<HTMLElement>('.theme-option-copy small')!;
    const style = getComputedStyle(small);
    const smallBox = small.getBoundingClientRect();
    const optionBox = option.getBoundingClientRect();
    return {
      label: option.querySelector('strong')?.textContent?.trim() ?? '',
      text: small.textContent?.trim() ?? '',
      whiteSpace: style.whiteSpace,
      textOverflow: style.textOverflow,
      scrollWidth: small.scrollWidth,
      clientWidth: small.clientWidth,
      scrollHeight: small.scrollHeight,
      clientHeight: small.clientHeight,
      left: smallBox.left,
      right: smallBox.right,
      optionLeft: optionBox.left,
      optionRight: optionBox.right,
      optionHeight: optionBox.height
    };
  }));
  expect(copyGeometry.map(item => item.label)).toEqual(themeCases.map(item => item.label));
  expect(copyGeometry.map(item => item.text)).toEqual(themeCases.map(item => item.description));
  for (const copy of copyGeometry) {
    expect(copy.whiteSpace, copy.label + ' description must wrap').not.toBe('nowrap');
    expect(copy.textOverflow, copy.label + ' description must not ellipsize').not.toBe('ellipsis');
    expect(copy.scrollWidth, copy.label + ' description width').toBeLessThanOrEqual(copy.clientWidth + 1);
    expect(copy.scrollHeight, copy.label + ' description height').toBeLessThanOrEqual(copy.clientHeight + 1);
    expect(copy.left, copy.label + ' copy left').toBeGreaterThanOrEqual(0);
    expect(copy.right, copy.label + ' copy right').toBeLessThanOrEqual(390);
    expect(copy.optionLeft, copy.label + ' option left').toBeGreaterThanOrEqual(0);
    expect(copy.optionRight, copy.label + ' option right').toBeLessThanOrEqual(390);
    expect(copy.optionHeight, copy.label + ' option height').toBeGreaterThanOrEqual(54);
  }
  measurements.themeCopy390 = copyGeometry;
  await assertNoOverflow(page, 'theme grid phone');
  await page.screenshot({ path: resolve(screenshots, 'ui01-theme-copy-390.png'), animations: 'disabled' });
  await page.locator('.page-scroll').evaluate((element) => { element.scrollTop = element.scrollHeight; });
  await settleLayout(page);
  await page.screenshot({ path: resolve(screenshots, 'ui01-theme-copy-lower-390.png'), animations: 'disabled' });

  for (const item of addedThemes) {
    await gotoSettings(page, 'general');
    await waitForApp(page);
    await expect(page.locator('.theme-option')).toHaveCount(themeCases.length);
    await selectTheme(page, item);
    await settleLayout(page);
    await assertNoOverflow(page, item.id + ' settings phone');
    await assertNoTinyText(page, item.id + ' settings phone');
    await page.screenshot({ path: resolve(screenshots, item.id + '-settings-mobile-390.png'), fullPage: true });
    await gotoChat(page);
    await expect(page.locator('html')).toHaveAttribute('data-theme', item.id);
    await settleLayout(page);
    await assertNoOverflow(page, item.id + ' chat phone');
    await assertNoTinyText(page, item.id + ' chat phone');
    await page.screenshot({ path: resolve(screenshots, item.id + '-chat-mobile-390.png'), fullPage: true });
  }
});

type NumericGeometry = {
  row: { left: number; right: number; width: number };
  fields: Array<{
    label: string;
    width: number;
    height: number;
    left: number;
    right: number;
    labelLeft: number;
  }>;
  documentOverflow: boolean;
};

async function numericGeometry(page: Page, botId: string): Promise<NumericGeometry | null> {
  return await page.evaluate((id) => {
    const row = document.querySelector<HTMLElement>('.bot-settings-row[data-bot-id="' + id + '"]');
    if (!row) return null;
    const rowBox = row.getBoundingClientRect();
    const fields = Array.from(row.querySelectorAll<HTMLElement>('.bot-budget-form .field, .bot-wake-cap .field')).map((field) => {
      const input = field.querySelector<HTMLInputElement>('input[type="number"]')!;
      const label = field.querySelector<HTMLElement>('span')!;
      const inputBox = input.getBoundingClientRect();
      const labelBox = label.getBoundingClientRect();
      return {
        label: label.textContent?.trim() ?? '',
        width: inputBox.width,
        height: inputBox.height,
        left: inputBox.left,
        right: inputBox.right,
        labelLeft: labelBox.left
      };
    });
    return {
      row: { left: rowBox.left, right: rowBox.right, width: rowBox.width },
      fields,
      documentOverflow: document.documentElement.scrollWidth > window.innerWidth + 1
    };
  }, botId);
}

function assertBoundedNumbers(geometry: NumericGeometry | null, viewportWidth: number, label: string) {
  expect(geometry, label + ' row geometry').not.toBeNull();
  expect(geometry!.fields.map(field => field.label)).toEqual([
    'Daily token budget',
    'Temporary increase (tokens)',
    'Daily wake ceiling'
  ]);
  for (const field of geometry!.fields) {
    const wake = field.label === 'Daily wake ceiling';
    expect(field.width, label + ' ' + field.label + ' width').toBeLessThanOrEqual(wake ? 145 : 200);
    expect(field.width, label + ' ' + field.label + ' minimum width').toBeGreaterThanOrEqual(wake ? 100 : 150);
    expect(field.width, label + ' ' + field.label + ' share of row').toBeLessThanOrEqual(geometry!.row.width * 0.75);
    expect(Math.abs(field.left - field.labelLeft), label + ' ' + field.label + ' left aligned').toBeLessThanOrEqual(3);
    expect(field.height, label + ' ' + field.label + ' height').toBeGreaterThanOrEqual(30);
    expect(field.left, label + ' ' + field.label + ' inside row').toBeGreaterThanOrEqual(geometry!.row.left - 1);
    expect(field.right, label + ' ' + field.label + ' inside row').toBeLessThanOrEqual(geometry!.row.right + 1);
    expect(field.left, label + ' ' + field.label + ' inside viewport').toBeGreaterThanOrEqual(0);
    expect(field.right, label + ' ' + field.label + ' inside viewport').toBeLessThanOrEqual(viewportWidth + 1);
  }
  expect(geometry!.documentOverflow, label + ' overflow').toBe(false);
}

test('bot numeric fields stay compact and left aligned at desktop and phone', async ({ page, request }) => {
  await resetBots(request);
  const botName = 'M031 numeric bot ' + Date.now();
  const created = await request.post('/api/v1/bots', { headers, data: { name: botName } });
  expect(created.status()).toBe(201);
  const bot = await created.json() as { id: string; name: string };

  await page.setViewportSize({ width: 1440, height: 900 });
  await gotoSettings(page, 'bots');
  await waitForApp(page);
  await expect(page.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible();
  const row = page.locator('.bot-settings-row[data-bot-id="' + bot.id + '"]');
  await expect(row).toBeVisible({ timeout: 20_000 });
  const budget = page.getByLabel('Daily token budget for ' + bot.name, { exact: true });
  const temp = page.getByLabel('Temporary increase for ' + bot.name, { exact: true });
  const wake = page.getByLabel('Daily wake ceiling for ' + bot.name, { exact: true });
  for (const input of [budget, temp, wake]) {
    await expect(input).toBeVisible();
    await expect(input).toHaveAttribute('type', 'number');
  }
  const desktop = await numericGeometry(page, bot.id);
  assertBoundedNumbers(desktop, 1440, 'desktop');
  measurements.botNumbers1440 = desktop;
  await row.evaluate((element) => element.scrollIntoView({ block: 'start' }));
  await settleLayout(page);
  await page.screenshot({ path: resolve(screenshots, 'ui02-bot-inputs-1440.png'), animations: 'disabled' });

  await page.setViewportSize({ width: 390, height: 844 });
  await page.reload();
  await waitForApp(page);
  await expect(row).toBeVisible({ timeout: 20_000 });
  await settleLayout(page);
  const phone = await numericGeometry(page, bot.id);
  assertBoundedNumbers(phone, 390, 'phone');
  measurements.botNumbers390 = phone;
  await row.evaluate((element) => element.scrollIntoView({ block: 'start' }));
  await settleLayout(page);
  await page.screenshot({ path: resolve(screenshots, 'ui02-bot-inputs-390.png'), animations: 'disabled' });
});

type AgentsActionGeometry = {
  className: string;
  width: number;
  height: number;
  left: number;
  right: number;
  top: number;
  bottom: number;
  cardLeft: number;
  cardRight: number;
  cardTop: number;
  cardBottom: number;
  cardWidth: number;
  borderTopWidth: string;
  borderTopColor: string;
  backgroundColor: string;
  documentOverflow: boolean;
};

function assertCompactAgentsAction(measure: AgentsActionGeometry, viewportWidth: number, label: string) {
  expect(measure.className, label + ' class').toContain('btn--secondary');
  expect(measure.className, label + ' class').toContain('btn--sm');
  expect(measure.className, label + ' class').not.toContain('btn--primary');
  expect(measure.width, label + ' compact width').toBeLessThanOrEqual(Math.min(280, measure.cardWidth * 0.6));
  expect(measure.width, label + ' readable width').toBeGreaterThanOrEqual(90);
  expect(measure.height, label + ' compact height').toBeLessThanOrEqual(40);
  expect(measure.height, label + ' control height').toBeGreaterThanOrEqual(28);
  expect(measure.borderTopWidth, label + ' border').not.toBe('0px');
  expect(measure.borderTopColor, label + ' border color').not.toBe('rgba(0, 0, 0, 0)');
  expect(measure.backgroundColor, label + ' background').not.toBe('rgba(0, 0, 0, 0)');
  const rightGap = measure.cardRight - measure.right;
  expect(rightGap, label + ' aligned with card right').toBeGreaterThanOrEqual(8);
  expect(rightGap, label + ' aligned with card right').toBeLessThanOrEqual(24);
  expect(measure.left, label + ' not full width').toBeGreaterThan(measure.cardLeft + 40);
  expect(measure.top, label + ' inside card').toBeGreaterThanOrEqual(measure.cardTop);
  expect(measure.bottom, label + ' inside card').toBeLessThanOrEqual(measure.cardBottom);
  expect(measure.left, label + ' inside viewport').toBeGreaterThanOrEqual(0);
  expect(measure.right, label + ' inside viewport').toBeLessThanOrEqual(viewportWidth + 1);
  expect(measure.documentOverflow, label + ' overflow').toBe(false);
}

test('the root activity action is a compact secondary control on the team card', async ({ page, request }) => {
  await resetBots(request);
  const created = await request.post('/api/v1/bots', { headers, data: { name: 'M031 agents team ' + Date.now() } });
  expect(created.status()).toBe(201);

  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/#/agents');
  await waitForApp(page);
  await expect(page.getByRole('heading', { name: 'Agents', exact: true, level: 1 })).toBeVisible();
  const card = page.locator('.team-card').first();
  await expect(card).toBeVisible({ timeout: 20_000 });
  const action = card.getByRole('button', { name: 'View root activity', exact: true });
  await expect(action).toBeVisible();
  const measureAction = async (): Promise<AgentsActionGeometry> => await action.evaluate((element) => {
    const button = element as HTMLElement;
    const cardElement = button.closest('.team-card') as HTMLElement;
    const buttonBox = button.getBoundingClientRect();
    const cardBox = cardElement.getBoundingClientRect();
    const style = getComputedStyle(button);
    return {
      className: button.className,
      width: buttonBox.width,
      height: buttonBox.height,
      left: buttonBox.left,
      right: buttonBox.right,
      top: buttonBox.top,
      bottom: buttonBox.bottom,
      cardLeft: cardBox.left,
      cardRight: cardBox.right,
      cardTop: cardBox.top,
      cardBottom: cardBox.bottom,
      cardWidth: cardBox.width,
      borderTopWidth: style.borderTopWidth,
      borderTopColor: style.borderTopColor,
      backgroundColor: style.backgroundColor,
      documentOverflow: document.documentElement.scrollWidth > window.innerWidth + 1
    };
  });
  const desktop = await measureAction();
  assertCompactAgentsAction(desktop, 1440, 'desktop');
  measurements.agentsAction1440 = desktop;
  await card.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(screenshots, 'ui03-agents-action-1440.png'), animations: 'disabled' });
  await action.click();
  await expect(page.locator('#agents-tab-activity')).toHaveAttribute('aria-selected', 'true');
  await expect(page.locator('#agents-panel-activity')).toBeVisible();

  await page.setViewportSize({ width: 390, height: 844 });
  await page.reload();
  await waitForApp(page);
  await expect(page.getByRole('heading', { name: 'Agents', exact: true, level: 1 })).toBeVisible();
  await expect(card).toBeVisible({ timeout: 20_000 });
  await settleLayout(page);
  const phone = await measureAction();
  assertCompactAgentsAction(phone, 390, 'phone');
  measurements.agentsAction390 = phone;
  await card.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(screenshots, 'ui03-agents-action-390.png'), animations: 'disabled' });
  await action.click();
  await expect(page.locator('#agents-tab-activity')).toHaveAttribute('aria-selected', 'true');
});

test('empty chat onboarding is centered in the message area at desktop and phone', async ({ page, request }) => {
  await resetBots(request);
  await resetConversations(request);
  await page.setViewportSize({ width: 1440, height: 900 });
  await gotoChat(page);
  const onboarding = page.locator('.chat-onboarding');
  await expect(onboarding).toBeVisible({ timeout: 20_000 });

  const measureOnboarding = async () => await page.evaluate(() => {
    const list = document.querySelector<HTMLElement>('.message-list')!;
    const card = document.querySelector<HTMLElement>('.chat-onboarding')!;
    const footer = document.querySelector<HTMLElement>('.chat-footer')!;
    const listStyle = getComputedStyle(list);
    const listBox = list.getBoundingClientRect();
    const cardBox = card.getBoundingClientRect();
    const footerBox = footer.getBoundingClientRect();
    const contentLeft = listBox.left + Number.parseFloat(listStyle.paddingLeft);
    const contentRight = listBox.right - Number.parseFloat(listStyle.paddingRight);
    const contentTop = listBox.top + Number.parseFloat(listStyle.paddingTop);
    const contentBottom = listBox.bottom - Number.parseFloat(listStyle.paddingBottom);
    return {
      list: { top: listBox.top, bottom: listBox.bottom, scrollHeight: list.scrollHeight, clientHeight: list.clientHeight },
      content: {
        left: contentLeft,
        right: contentRight,
        top: contentTop,
        bottom: contentBottom,
        centerX: (contentLeft + contentRight) / 2,
        centerY: (contentTop + contentBottom) / 2
      },
      card: {
        left: cardBox.left,
        right: cardBox.right,
        top: cardBox.top,
        bottom: cardBox.bottom,
        width: cardBox.width,
        height: cardBox.height,
        centerX: (cardBox.left + cardBox.right) / 2,
        centerY: (cardBox.top + cardBox.bottom) / 2
      },
      footer: { top: footerBox.top, bottom: footerBox.bottom, visible: footerBox.height > 0 },
      innerHeight: window.innerHeight,
      documentOverflow: document.documentElement.scrollWidth > window.innerWidth + 1
    };
  });

  function assertCentered(measure: Awaited<ReturnType<typeof measureOnboarding>>, label: string) {
    expect(Math.abs(measure.card.centerX - measure.content.centerX), label + ' horizontally centered').toBeLessThanOrEqual(3);
    expect(Math.abs(measure.card.centerY - measure.content.centerY), label + ' vertically centered').toBeLessThanOrEqual(3);
    expect(measure.card.top, label + ' card top').toBeGreaterThanOrEqual(measure.content.top - 1);
    expect(measure.card.bottom, label + ' card bottom').toBeLessThanOrEqual(measure.content.bottom + 1);
    expect(measure.card.left, label + ' card left').toBeGreaterThanOrEqual(measure.content.left - 1);
    expect(measure.card.right, label + ' card right').toBeLessThanOrEqual(measure.content.right + 1);
    expect(measure.footer.visible, label + ' composer visible').toBe(true);
    expect(measure.content.bottom, label + ' message area above composer').toBeLessThanOrEqual(measure.footer.top + 1);
    expect(measure.documentOverflow, label + ' overflow').toBe(false);
  }

  await settleLayout(page);
  const desktop = await measureOnboarding();
  assertCentered(desktop, 'desktop');
  measurements.onboarding1440 = desktop;
  await page.screenshot({ path: resolve(screenshots, 'ui04-onboarding-1440.png'), animations: 'disabled' });

  await page.setViewportSize({ width: 390, height: 844 });
  await settleLayout(page);
  const phone = await measureOnboarding();
  assertCentered(phone, 'phone');
  measurements.onboarding390 = phone;
  await page.screenshot({ path: resolve(screenshots, 'ui04-onboarding-390.png'), animations: 'disabled' });

  await page.setViewportSize({ width: 390, height: 600 });
  await settleLayout(page);
  const short = await measureOnboarding();
  expect(short.card.top, 'small height card top').toBeGreaterThanOrEqual(short.content.top - 1);
  expect(short.content.bottom, 'small height area above composer').toBeLessThanOrEqual(short.footer.top + 1);
  expect(short.footer.visible, 'small height composer visible').toBe(true);
  expect(short.documentOverflow, 'small height overflow').toBe(false);
  if (short.card.height <= short.content.bottom - short.content.top) {
    expect(short.card.bottom, 'small height card bottom').toBeLessThanOrEqual(short.content.bottom + 1);
  } else {
    expect(short.list.scrollHeight, 'small height scrollable').toBeGreaterThanOrEqual(short.list.clientHeight);
  }
  measurements.onboardingShort390 = short;
});

type ModelsGeometry = {
  className: string;
  width: number;
  height: number;
  left: number;
  right: number;
  cardLeft: number;
  cardRight: number;
  borderTopWidth: string;
  borderTopColor: string;
  backgroundColor: string;
  documentOverflow: boolean;
};

async function modelsGeometry(models: Locator): Promise<ModelsGeometry> {
  return await models.evaluate((element) => {
    const button = element as HTMLElement;
    const card = button.closest('.connection-card') as HTMLElement;
    const box = button.getBoundingClientRect();
    const cardBox = card.getBoundingClientRect();
    const style = getComputedStyle(button);
    return {
      className: button.className,
      width: box.width,
      height: box.height,
      left: box.left,
      right: box.right,
      cardLeft: cardBox.left,
      cardRight: cardBox.right,
      borderTopWidth: style.borderTopWidth,
      borderTopColor: style.borderTopColor,
      backgroundColor: style.backgroundColor,
      documentOverflow: document.documentElement.scrollWidth > window.innerWidth + 1
    };
  });
}

function assertModelsAffordance(measure: ModelsGeometry, viewportWidth: number, label: string) {
  expect(measure.className, label + ' class').toContain('btn--secondary');
  expect(measure.className, label + ' class').not.toContain('btn--ghost');
  expect(measure.borderTopWidth, label + ' border').not.toBe('0px');
  expect(measure.borderTopColor, label + ' border color').not.toBe('rgba(0, 0, 0, 0)');
  expect(measure.backgroundColor, label + ' background').not.toBe('rgba(0, 0, 0, 0)');
  expect(measure.height, label + ' height').toBeGreaterThanOrEqual(30);
  expect(measure.height, label + ' height').toBeLessThanOrEqual(40);
  expect(measure.left, label + ' inside card').toBeGreaterThanOrEqual(measure.cardLeft);
  expect(measure.right, label + ' inside card').toBeLessThanOrEqual(measure.cardRight);
  expect(measure.right, label + ' inside viewport').toBeLessThanOrEqual(viewportWidth + 1);
  expect(measure.left, label + ' inside viewport').toBeGreaterThanOrEqual(0);
  expect(measure.documentOverflow, label + ' overflow').toBe(false);
}

test('the Connections Models control reads as a compact secondary button at desktop and phone', async ({ page, request }) => {
  await deleteAllConnections(request);
  const created = await request.post('/api/v1/connections', {
    headers,
    data: { name: 'M031 models connection ' + Date.now(), base_url: mockProviderUrl }
  });
  expect(created.status()).toBe(201);
  const connection = await created.json() as { id: string; name: string };

  await page.setViewportSize({ width: 1440, height: 900 });
  await page.goto('/#/connections');
  await waitForApp(page);
  await expect(page.getByRole('heading', { name: 'Connections', exact: true })).toBeVisible();
  const card = page.locator('.connection-card', { hasText: connection.name });
  await expect(card).toBeVisible();
  await card.getByRole('button', { name: 'Test & discover', exact: true }).click();
  const models = card.getByRole('button', { name: /^Models \(72\)$/ });
  await expect(models).toBeVisible({ timeout: 20_000 });
  await expect(models).toHaveAttribute('aria-expanded', 'false');
  const desktop = await modelsGeometry(models);
  assertModelsAffordance(desktop, 1440, 'desktop');
  measurements.connectionsModels1440 = desktop;
  await page.screenshot({ path: resolve(screenshots, 'ui05-connections-1440.png'), animations: 'disabled' });

  const normalBackground = desktop.backgroundColor;
  await models.hover();
  await expect.poll(async () => await models.evaluate(element => getComputedStyle(element).backgroundColor),
    { message: 'Models control hover changes its background' }).not.toBe(normalBackground);
  await page.mouse.move(0, 0);
  await card.getByRole('button', { name: 'Remove', exact: true }).focus();
  await page.keyboard.press('Tab');
  await expect(models).toBeFocused();
  const focus = await models.evaluate((element) => {
    const style = getComputedStyle(element);
    return { outlineStyle: style.outlineStyle, outlineWidth: style.outlineWidth, outlineColor: style.outlineColor };
  });
  expect(focus.outlineStyle, 'focus outline style').toBe('solid');
  expect(focus.outlineWidth, 'focus outline width').toBe('2px');
  expect(focus.outlineColor, 'focus outline color').not.toBe('rgba(0, 0, 0, 0)');
  await models.click();
  await expect(models).toHaveAttribute('aria-expanded', 'true');
  const browser = card.locator('.model-browser');
  await expect(browser).toBeVisible();
  await expect(browser.getByRole('heading', { name: 'Available models' })).toBeVisible();

  await page.setViewportSize({ width: 390, height: 844 });
  await page.reload();
  await waitForApp(page);
  await expect(page.getByRole('heading', { name: 'Connections', exact: true })).toBeVisible();
  await expect(card).toBeVisible();
  await card.getByRole('button', { name: 'Test & discover', exact: true }).click();
  const phoneModels = card.getByRole('button', { name: /^Models \(72\)$/ });
  await expect(phoneModels).toBeVisible({ timeout: 20_000 });
  await settleLayout(page);
  const phone = await modelsGeometry(phoneModels);
  assertModelsAffordance(phone, 390, 'phone');
  measurements.connectionsModels390 = phone;
  await card.scrollIntoViewIfNeeded();
  await page.screenshot({ path: resolve(screenshots, 'ui05-connections-390.png'), animations: 'disabled' });
});
