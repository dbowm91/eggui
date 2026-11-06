export type ThemeMode = 'system' | 'light' | 'dark';

const storageKey = 'eggui.theme';

function safeRead(): ThemeMode {
  try {
    const stored = localStorage.getItem(storageKey);
    if (stored === 'light' || stored === 'dark' || stored === 'system') return stored;
  } catch {
    // Storage can be unavailable in restricted browser contexts.
  }
  return 'system';
}

function prefersDark(): boolean {
  return typeof window !== 'undefined' && window.matchMedia?.('(prefers-color-scheme: dark)').matches === true;
}

function applyTheme(mode: ThemeMode): 'light' | 'dark' {
  const resolved = mode === 'system' ? (prefersDark() ? 'dark' : 'light') : mode;
  if (typeof document !== 'undefined') {
    document.documentElement.dataset.theme = resolved;
    document.documentElement.dataset.themeMode = mode;
    const meta = document.querySelector<HTMLMetaElement>('meta[name="theme-color"]');
    if (meta) meta.content = resolved === 'dark' ? '#12110F' : '#FAF8F3';
  }
  return resolved;
}

class ThemeController {
  mode = $state<ThemeMode>(safeRead());
  resolved = $state<'light' | 'dark'>(prefersDark() ? 'dark' : 'light');
  private media: MediaQueryList | undefined;
  private listener = () => {
    if (this.mode === 'system') this.apply();
  };

  init() {
    this.media = window.matchMedia?.('(prefers-color-scheme: dark)');
    this.media?.addEventListener('change', this.listener);
    this.apply();
  }

  setMode(mode: ThemeMode) {
    this.mode = mode;
    try {
      localStorage.setItem(storageKey, mode);
    } catch {
      // The chosen theme still applies for this page.
    }
    this.apply();
  }

  dispose() {
    this.media?.removeEventListener('change', this.listener);
  }

  private apply() {
    this.resolved = applyTheme(this.mode);
  }
}

export const theme = new ThemeController();
