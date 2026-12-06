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

beforeEach(() => {
  localStorage.clear();
  document.head.innerHTML = '<meta name="theme-color" content="">';
  document.documentElement.removeAttribute('data-theme');
  document.documentElement.removeAttribute('data-theme-mode');
});

describe('theme preferences', () => {
  it('offers exactly the ten accessible catalog entries and keeps Dark as default', async () => {
    const { themes, defaultTheme, theme } = await loadTheme();
    expect(themes.map(item => [item.value, item.label])).toEqual([
      ['dark', 'Dark'],
      ['light', 'Light'],
      ['tidal', 'Tidal Glass'],
      ['plum', 'Plum Mist'],
      ['ember', 'Ember Glass'],
      ['pine', 'Pine Glass'],
      ['azure', 'Azure Ink'],
      ['scarlet', 'Scarlet Ink'],
      ['magenta', 'Magenta Ink'],
      ['lime', 'Lime Ink']
    ]);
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
    const colors = {
      dark: '#000000',
      light: '#eef4f8',
      tidal: '#071014',
      plum: '#100b12',
      ember: '#100d0a',
      pine: '#08100d',
      azure: '#060a12',
      scarlet: '#140705',
      magenta: '#160719',
      lime: '#0b1104'
    } as const;
    for (const [name, color] of Object.entries(colors)) {
      theme.setMode(name as keyof typeof colors);
      expect(document.documentElement.dataset.theme).toBe(name);
      expect(document.querySelector('meta[name="theme-color"]')?.getAttribute('content')).toBe(color);
      expect(localStorage.getItem('eggui.theme')).toBe(name);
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
});
