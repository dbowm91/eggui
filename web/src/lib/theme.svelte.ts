export type ThemeName = 'light' | 'dark' | 'tidal' | 'plum' | 'ember' | 'pine';

export type ThemeDefinition = {
  value: ThemeName;
  label: string;
  description: string;
};

export const themes: ThemeDefinition[] = [
  { value: 'dark', label: 'Dark', description: 'Ink and violet' },
  { value: 'light', label: 'Light', description: 'Frosted bright' },
  { value: 'tidal', label: 'Tidal Glass', description: 'Teal glass · slate' },
  { value: 'plum', label: 'Plum Mist', description: 'Plum mist · rose' },
  { value: 'ember', label: 'Ember Glass', description: 'Brass · terracotta' },
  { value: 'pine', label: 'Pine Glass', description: 'Pine · sage/lilac' }
];

export const defaultTheme: ThemeName = 'dark';
const storageKey = 'eggui.theme';
const themeColors: Record<ThemeName, string> = {
  light: '#eef4f8',
  dark: '#000000',
  tidal: '#071014',
  plum: '#100b12',
  ember: '#100d0a',
  pine: '#08100d'
};

function isTheme(value: string | null): value is ThemeName {
  return value === 'light'
    || value === 'dark'
    || value === 'tidal'
    || value === 'plum'
    || value === 'ember'
    || value === 'pine';
}

function prefersDark(): boolean {
  return typeof window !== 'undefined' && window.matchMedia?.('(prefers-color-scheme: dark)').matches === true;
}

function safeRead(): ThemeName {
  try {
    const stored = localStorage.getItem(storageKey);
    if (stored === 'system') return prefersDark() ? 'dark' : 'light';
    if (isTheme(stored)) return stored;
  } catch {
    // Storage can be unavailable in restricted browser contexts.
  }
  return defaultTheme;
}

function applyTheme(name: ThemeName) {
  if (typeof document === 'undefined') return;
  document.documentElement.dataset.theme = name;
  document.documentElement.dataset.themeMode = name;
  const meta = document.querySelector<HTMLMetaElement>('meta[name="theme-color"]');
  if (meta) meta.content = themeColors[name];
}

class ThemeController {
  mode = $state<ThemeName>(safeRead());
  private initialized = false;

  get label() {
    return themes.find(item => item.value === this.mode)?.label ?? 'Dark';
  }

  init() {
    if (this.initialized) return;
    this.initialized = true;
    try {
      localStorage.setItem(storageKey, this.mode);
    } catch {
      // The selected palette still applies for this page.
    }
    applyTheme(this.mode);
  }

  setMode(name: ThemeName) {
    this.mode = name;
    try {
      localStorage.setItem(storageKey, name);
    } catch {
      // The selected palette still applies for this page.
    }
    applyTheme(name);
  }

  cycle() {
    const index = themes.findIndex(item => item.value === this.mode);
    this.setMode(themes[(index + 1) % themes.length].value);
  }

  dispose() {}
}

export const theme = new ThemeController();
