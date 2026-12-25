export type ThemeName = 'light' | 'dark' | 'tidal' | 'plum' | 'ember' | 'pine'
  | 'azure' | 'scarlet' | 'magenta' | 'lime'
  | 'paper' | 'mint' | 'blush' | 'slate';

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
  { value: 'pine', label: 'Pine Glass', description: 'Pine · sage/lilac' },
  { value: 'azure', label: 'Azure Ink', description: 'Azure · periwinkle' },
  { value: 'scarlet', label: 'Scarlet Ink', description: 'Scarlet · copper' },
  { value: 'magenta', label: 'Magenta Ink', description: 'Magenta · sky' },
  { value: 'lime', label: 'Lime Ink', description: 'Lime · gold' },
  { value: 'paper', label: 'Paper', description: 'Warm cream · brass' },
  { value: 'mint', label: 'Mint', description: 'Airy mint · sage' },
  { value: 'blush', label: 'Blush', description: 'Soft rose · berry' },
  { value: 'slate', label: 'Slate', description: 'Cool slate · steel' }
];

export const defaultTheme: ThemeName = 'dark';
const storageKey = 'eggui.theme';
const themeColors: Record<ThemeName, string> = {
  light: '#eef4f8',
  dark: '#000000',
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
};

function isTheme(value: string | null): value is ThemeName {
  return value === 'light'
    || value === 'dark'
    || value === 'tidal'
    || value === 'plum'
    || value === 'ember'
    || value === 'pine'
    || value === 'azure'
    || value === 'scarlet'
    || value === 'magenta'
    || value === 'lime'
    || value === 'paper'
    || value === 'mint'
    || value === 'blush'
    || value === 'slate';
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
