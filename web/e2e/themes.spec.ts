import { mkdir } from 'node:fs/promises';
import { resolve } from 'node:path';
import { expect, test, type Page } from '@playwright/test';
import { gotoSettings } from './settings-nav';
import AxeBuilder from '@axe-core/playwright';

const themes = [
  { id: 'dark', label: 'Dark', color: '#000000', bg: '#000000', accent: '#a78bfa' },
  { id: 'light', label: 'Light', color: '#eef4f8', bg: '#eaf1f6', accent: '#087ea4' },
  { id: 'tidal', label: 'Tidal Glass', color: '#071014', bg: '#071014', accent: '#84b9b1' },
  { id: 'plum', label: 'Plum Mist', color: '#100b12', bg: '#100b12', accent: '#b69bc9' },
  { id: 'ember', label: 'Ember Glass', color: '#100d0a', bg: '#100d0a', accent: '#c7a578' },
  { id: 'pine', label: 'Pine Glass', color: '#08100d', bg: '#08100d', accent: '#8eaf9a' },
  { id: 'azure', label: 'Azure Ink', color: '#060a12', bg: '#060a12', accent: '#5b8dee' },
  { id: 'scarlet', label: 'Scarlet Ink', color: '#140705', bg: '#140705', accent: '#ee4b2d' },
  { id: 'magenta', label: 'Magenta Ink', color: '#160719', bg: '#160719', accent: '#d95fd0' },
  { id: 'lime', label: 'Lime Ink', color: '#0b1104', bg: '#0b1104', accent: '#a8e05f' },
  { id: 'paper', label: 'Paper', color: '#f4ecdc', bg: '#f4ecdc', accent: '#7a531f' },
  { id: 'mint', label: 'Mint', color: '#e9f5ef', bg: '#e9f5ef', accent: '#2f6b53' },
  { id: 'blush', label: 'Blush', color: '#f9e9ed', bg: '#f9e9ed', accent: '#8b3a55' },
  { id: 'slate', label: 'Slate', color: '#0d141c', bg: '#0d141c', accent: '#6fa3d2' }
] as const;
// The catalog spans all fourteen palettes, so new evidence is collected
// separately; committed screenshots stay untouched. Override with
// EGGUI_THEME_EVIDENCE_DIR to collect a run elsewhere.
const evidence = process.env.EGGUI_THEME_EVIDENCE_DIR
  ?? resolve(process.cwd(), '../plans/closure/chat/020/screenshots');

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

async function auditAxe(page: Page, theme: string, surface: string) {
  const result = await new AxeBuilder({ page })
    .withTags(['wcag2a', 'wcag2aa', 'wcag21a', 'wcag21aa'])
    .analyze();
  const severe = result.violations.filter(item => item.impact === 'serious' || item.impact === 'critical');
  console.info('axe ' + theme + ' / ' + surface + ': ' + result.violations.length + ' violations; ' + severe.length + ' serious/critical');
  expect(severe.map(item => ({ id: item.id, impact: item.impact, nodes: item.nodes.length })),
    theme + ' ' + surface + ' has serious or critical axe findings').toEqual([]);
}

async function auditPalette(page: Page, id: string, backgroundColor: string) {
  const actual = await page.evaluate(() => {
    const css = getComputedStyle(document.documentElement);
    const read = (name: string) => css.getPropertyValue(name).trim();
    return {
      bg: read('--bg'), surface: read('--surface'), text: read('--text'), muted: read('--muted'), faint: read('--faint'),
      accent: read('--accent'), accentInk: read('--accent-ink'), accentText: read('--accent-text'), accentWeak: read('--accent-weak'),
      focus: read('--focus'), borderStrong: read('--border-strong'),
      danger: read('--danger'), dangerWeak: read('--danger-weak'),
      success: read('--success'), successWeak: read('--success-weak'),
      warning: read('--warning'), warningWeak: read('--warning-weak'),
      glow: read('--glow'), glow2: read('--glow-2'), glass: read('--glass'), glassStrong: read('--glass-strong'),
      glassBorder: read('--glass-border'), codeBg: read('--code-bg'), codeText: read('--code-text'), codeBorder: read('--code-border')
    };
  });
  expect(actual.bg.toLowerCase()).toBe(backgroundColor);
  for (const key of ['text', 'glow', 'glow2', 'glass', 'glassStrong', 'glassBorder', 'codeBg', 'codeText', 'codeBorder'] as const) {
    expect(actual[key], id + ' supplies ' + key).not.toBe('');
  }

  const checks: Array<[string, string, string, number]> = [
    ['normal text on base', actual.text, actual.bg, 4.5],
    ['normal text on surface', actual.text, actual.surface, 4.5],
    ['muted text on base', actual.muted, actual.bg, 4.5],
    ['muted text on surface', actual.muted, actual.surface, 4.5],
    ['faint text on base', actual.faint, actual.bg, 4.5],
    ['accent button label', actual.accentInk, actual.accent, 4.5],
    ['accent text on weak surface', actual.accentText, actual.accentWeak, 4.5],
    ['focus indicator on base', actual.focus, actual.bg, 3],
    ['danger status on semantic surface', actual.danger, actual.dangerWeak, 4.5],
    ['success status on semantic surface', actual.success, actual.successWeak, 4.5],
    ['warning status on semantic surface', actual.warning, actual.warningWeak, 4.5]
  ];
  if (id !== 'dark' && id !== 'light') {
    checks.push(['strong boundary on surface', actual.borderStrong, actual.surface, 3]);
    checks.push(['glass boundary on surface', glassBorderComposite(actual.glassBorder, actual.surface), actual.surface, 3]);
  }
  for (const [name, foreground, background, minimum] of checks) {
    const ratio = contrast(foreground, background);
    expect(ratio, id + ' ' + name + ': ' + foreground + ' on ' + background).toBeGreaterThanOrEqual(minimum);
  }
}

async function selectTheme(page: Page, id: string, label: string, color: string, background: string, accent: string) {
  const option = page.getByRole('button', { name: new RegExp(label) });
  await option.click();
  await expect(option).toHaveAttribute('aria-pressed', 'true');
  await expect.poll(() => page.locator('html').getAttribute('data-theme')).toBe(id);
  await expect.poll(() => page.evaluate(() => localStorage.getItem('eggui.theme'))).toBe(id);
  await expect(page.locator('meta[name="theme-color"]')).toHaveAttribute('content', color);
  const swatch = await option.locator('.theme-swatch').evaluate(element => {
    const css = getComputedStyle(element);
    return { background: css.getPropertyValue('--swatch-bg').trim(), accent: css.getPropertyValue('--swatch-accent').trim() };
  });
  expect(swatch).toEqual({ background, accent });
  await auditPalette(page, id, background);
}

async function ensurePage(page: Page, route: 'settings' | 'chat') {
  if (route === 'settings') await gotoSettings(page, 'general');
  else await page.goto('/#/chat');
  if (route === 'settings') await expect(page.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible();
  else await expect(page.getByRole('region', { name: 'Chat workspace' })).toBeVisible();
}

test('The theme catalog meets contrast, focus and axe gates and retains visual evidence', async ({ page }) => {
  test.setTimeout(600_000);
  await mkdir(evidence, { recursive: true });
  await page.addInitScript(() => {
    if (sessionStorage.getItem('__eggui_m009_theme_seeded') !== '1') {
      localStorage.setItem('eggui.theme', 'cyber-red');
      sessionStorage.setItem('__eggui_m009_theme_seeded', '1');
    }
  });
  await page.addInitScript(() => {
    let observer: MutationObserver;
    const capture = () => {
      const root = document.documentElement;
      const theme = root?.dataset.theme;
      if (!theme) return;
      const color = document.querySelector('meta[name="theme-color"]')?.getAttribute('content') ?? null;
      (window as Window & { __m009FirstTheme?: { theme: string; color: string | null } }).__m009FirstTheme = { theme, color };
      observer.disconnect();
    };
    observer = new MutationObserver(capture);
    observer.observe(document, { attributes: true, subtree: true, attributeFilter: ['data-theme'] });
    capture();
  });
  await ensurePage(page, 'settings');
  await expect(page.locator('.theme-option')).toHaveCount(14);
  expect(await page.locator('.theme-option-copy strong').allTextContents()).toEqual(themes.map(item => item.label));
  await expect(page.locator('html')).toHaveAttribute('data-theme', 'dark');
  await expect.poll(() => page.evaluate(() => localStorage.getItem('eggui.theme'))).toBe('dark');
  await expect(page.locator('meta[name="theme-color"]')).toHaveAttribute('content', '#000000');
  await expect.poll(() => page.evaluate(() => (window as Window & { __m009FirstTheme?: { theme: string; color: string | null } }).__m009FirstTheme))
    .toEqual({ theme: 'dark', color: '#000000' });

  const darkOption = page.getByRole('button', { name: /Dark/ });
  const lightOption = page.getByRole('button', { name: /Light/ });
  await darkOption.focus();
  await page.keyboard.press('Tab');
  await expect(lightOption).toBeFocused();
  const focus = await lightOption.evaluate(element => ({
    style: getComputedStyle(element).outlineStyle,
    width: getComputedStyle(element).outlineWidth,
    color: getComputedStyle(element).outlineColor
  }));
  expect(focus.style).toBe('solid');
  expect(focus.width).toBe('2px');
  expect(focus.color).not.toBe('rgba(0, 0, 0, 0)');

  for (const item of themes) {
    await ensurePage(page, 'settings');
    await selectTheme(page, item.id, item.label, item.color, item.bg, item.accent);
    const tabStripBackground = await page.locator('.settings-tabs').evaluate(element => getComputedStyle(element).backgroundColor);
    expect(tabStripBackground).not.toBe('transparent');
    expect(tabStripBackground).not.toBe('rgba(0, 0, 0, 0)');
    await page.reload();
    await expect(page.getByRole('heading', { name: 'Settings', exact: true })).toBeVisible();
    await expect.poll(() => page.evaluate(() => (window as Window & { __m009FirstTheme?: { theme: string; color: string | null } }).__m009FirstTheme))
      .toEqual({ theme: item.id, color: item.color });
    await expect(page.locator('html')).toHaveAttribute('data-theme', item.id);
    await page.screenshot({ path: resolve(evidence, item.id + '-settings-desktop.png'), fullPage: true });
    await auditAxe(page, item.id, 'settings');

    await ensurePage(page, 'chat');
    await expect(page.locator('html')).toHaveAttribute('data-theme', item.id);
    await page.screenshot({ path: resolve(evidence, item.id + '-chat-desktop.png'), fullPage: true });
    await auditAxe(page, item.id, 'chat');
  }

  for (const item of [themes[3], themes[2], themes[6]]) {
    await page.setViewportSize({ width: 390, height: 844 });
    await ensurePage(page, 'settings');
    await selectTheme(page, item.id, item.label, item.color, item.bg, item.accent);
    await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
    await page.screenshot({ path: resolve(evidence, item.id + '-settings-mobile-390.png'), fullPage: true });
    await ensurePage(page, 'chat');
    await expect.poll(() => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
    await page.screenshot({ path: resolve(evidence, item.id + '-chat-mobile-390.png'), fullPage: true });
  }
  await page.setViewportSize({ width: 1280, height: 800 });
});
