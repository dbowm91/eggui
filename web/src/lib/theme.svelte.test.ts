import { readFileSync } from 'node:fs';
import { beforeEach, describe, expect, it, vi } from 'vitest';

async function loadTheme(stored: string | null = null, prefersDark = false) {
  localStorage.clear();
  if (stored !== null) localStorage.setItem('eggui.theme', stored);
  Object.defineProperty(window, 'matchMedia', {
    configurable: true,
    value: vi.fn(() => ({ matches: prefersDark }))
  });
  vi.resetModules();
  return await import('./theme.svelte');
}

const expectedThemes: Array<[string, string]> = [
  ['dark', 'Dark'],
  ['light', 'Light'],
  ['tidal', 'Tidal Glass'],
  ['plum', 'Plum Mist'],
  ['ember', 'Ember Glass'],
  ['pine', 'Pine Glass'],
  ['azure', 'Azure Ink'],
  ['scarlet', 'Scarlet Ink'],
  ['magenta', 'Magenta Ink'],
  ['lime', 'Lime Ink'],
  ['paper', 'Paper'],
  ['mint', 'Mint'],
  ['blush', 'Blush'],
  ['slate', 'Slate']
];

const themeColors = {
  dark: '#000000',
  light: '#eef4f8',
  tidal: '#071014',
  plum: '#100b12',
  ember: '#100d0a',
  pine: '#08100d',
  azure: '#060a12',
  scarlet: '#140705',
  magenta: '#160719',
  lime: '#0b1104',
  paper: '#f4ecdc',
  mint: '#e9f5ef',
  blush: '#f9e9ed',
  slate: '#0d141c'
} as const;

const addedThemes = ['paper', 'mint', 'blush', 'slate'] as const;
const appCss = readFileSync(`${process.cwd()}/src/app.css`, 'utf8');
const bootScript = readFileSync(`${process.cwd()}/public/theme-boot.js`, 'utf8');

function themeBlock(name: string): string {
  const match = appCss.match(new RegExp(`\\[data-theme='${name}'\\]\\s*\\{([^}]*)\\}`));
  expect(match, name + ' must define a CSS token block').not.toBeNull();
  return match?.[1] ?? '';
}

function cssToken(block: string, token: string): string {
  const match = block.match(new RegExp(`${token}\\s*:\\s*([^;]+);`));
  return match?.[1]?.trim() ?? '';
}

function swatchRule(name: string): { bg: string; accent: string } {
  const match = appCss.match(new RegExp(`\\.theme-swatch--${name}\\s*\\{([^}]*)\\}`));
  expect(match, name + ' must define a swatch preview').not.toBeNull();
  const body = match?.[1] ?? '';
  return {
    bg: body.match(/--swatch-bg:\s*([^;]+);/)?.[1]?.trim() ?? '',
    accent: body.match(/--swatch-accent:\s*([^;]+);/)?.[1]?.trim() ?? ''
  };
}

beforeEach(() => {
  localStorage.clear();
  document.head.innerHTML = '<meta name="theme-color" content="">';
  document.documentElement.removeAttribute('data-theme');
  document.documentElement.removeAttribute('data-theme-mode');
});

describe('theme preferences', () => {
  it('offers exactly the fourteen accessible catalog entries and keeps Dark as default', async () => {
    const { themes, defaultTheme, theme } = await loadTheme();
    expect(themes.map(item => [item.value, item.label])).toEqual(expectedThemes);
    expect(themes.every(item => item.description.trim().length > 0)).toBe(true);
    expect(defaultTheme).toBe('dark');
    expect(theme.mode).toBe('dark');
    theme.init();
    expect(localStorage.getItem('eggui.theme')).toBe('dark');
    expect(document.documentElement.dataset.theme).toBe('dark');
    expect(document.querySelector('meta[name="theme-color"]')?.getAttribute('content')).toBe('#000000');
  });

  it('maps each theme to its matching browser chrome color and persists selection', async () => {
    const { theme } = await loadTheme();
    for (const [name, color] of Object.entries(themeColors)) {
      theme.setMode(name as keyof typeof themeColors);
      expect(document.documentElement.dataset.theme).toBe(name);
      expect(document.querySelector('meta[name="theme-color"]')?.getAttribute('content')).toBe(color);
      expect(localStorage.getItem('eggui.theme')).toBe(name);
    }
  });

  it('restores each added palette from storage without falling back', async () => {
    for (const name of addedThemes) {
      const { theme } = await loadTheme(name);
      expect(theme.mode).toBe(name);
      theme.init();
      expect(localStorage.getItem('eggui.theme')).toBe(name);
      expect(document.documentElement.dataset.theme).toBe(name);
      expect(document.querySelector('meta[name="theme-color"]')?.getAttribute('content')).toBe(themeColors[name]);
    }
  });

  it('resolves the legacy system preference before selecting Dark or Light', async () => {
    const dark = await loadTheme('system', true);
    expect(dark.theme.mode).toBe('dark');
    dark.theme.init();
    expect(localStorage.getItem('eggui.theme')).toBe('dark');

    const light = await loadTheme('system', false);
    expect(light.theme.mode).toBe('light');
    light.theme.init();
    expect(localStorage.getItem('eggui.theme')).toBe('light');
  });

  it('falls back from removed Cyber and unknown values to Dark and rewrites storage', async () => {
    for (const stale of ['cyber-red', 'cyber-green', 'cyber-blue', 'removed-theme']) {
      const { theme } = await loadTheme(stale);
      expect(theme.mode).toBe('dark');
      theme.init();
      expect(localStorage.getItem('eggui.theme')).toBe('dark');
      expect(document.documentElement.dataset.theme).toBe('dark');
    }
  });

  it('defines complete CSS token blocks and swatch previews for every catalog theme', () => {
    const sharedTokens = [
      '--bg', '--bg-soft', '--surface', '--surface-raised', '--surface-strong', '--border', '--border-strong',
      '--text', '--muted', '--faint', '--accent', '--accent-ink', '--accent-text', '--accent-weak', '--accent-2',
      '--focus', '--overlay', '--selection', '--glass', '--glass-strong', '--glass-border', '--glow', '--glow-2',
      '--shadow-popover', '--shadow-card', '--code-bg', '--code-text', '--code-border', '--theme-color'
    ];
    const semanticTokens = ['--danger', '--danger-weak', '--success', '--success-weak', '--warning', '--warning-weak'];
    for (const [name, color] of Object.entries(themeColors)) {
      const block = themeBlock(name);
      for (const token of sharedTokens) {
        expect(cssToken(block, token), `${name} defines ${token}`).not.toBe('');
      }
      const swatch = swatchRule(name);
      expect(swatch.bg, `${name} swatch background`).not.toBe('');
      expect(swatch.accent, `${name} swatch accent`).not.toBe('');
      if ((addedThemes as readonly string[]).includes(name)) {
        for (const token of semanticTokens) {
          expect(cssToken(block, token), `${name} defines ${token}`).not.toBe('');
        }
        expect(block).toContain(name === 'slate' ? 'color-scheme: dark' : 'color-scheme: light');
        expect(cssToken(block, '--theme-color').toLowerCase()).toBe(color);
        expect(swatch).toEqual({
          bg: cssToken(block, '--bg').toLowerCase(),
          accent: cssToken(block, '--accent').toLowerCase()
        });
      }
    }
  });

  it('boots every catalog theme before paint with its matching theme color', () => {
    Object.defineProperty(window, 'matchMedia', {
      configurable: true,
      value: vi.fn(() => ({ matches: false }))
    });
    for (const [name, color] of Object.entries(themeColors)) {
      localStorage.setItem('eggui.theme', name);
      document.head.innerHTML = '<meta name="theme-color" content="">';
      document.documentElement.removeAttribute('data-theme');
      document.documentElement.removeAttribute('data-theme-mode');
      new Function(bootScript)();
      expect(document.documentElement.dataset.theme, name + ' boot theme').toBe(name);
      expect(document.documentElement.dataset.themeMode, name + ' boot mode').toBe(name);
      expect(document.querySelector('meta[name="theme-color"]')?.getAttribute('content'), name + ' boot meta').toBe(color);
    }
  });
});
