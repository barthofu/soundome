export type Theme =
  | 'light'
  | 'dark'
  | 'nord'
  | 'poimandres'
  | 'aura'
  | 'catppuccin'
  | 'github'
  | 'github-legacy'
  | 'vercel'
  | 'mono'
  | 'discord'
  | 'spotify'
  | 'soundcloud-dark'
  | 'glassy'
  | 'glassy-light';

export type ThemePreference = 'auto' | Theme;

export interface ThemeMeta {
  id: Theme;
  label: string;
  scheme: 'light' | 'dark';
  swatches: readonly [string, string, string];
}

export const THEMES: readonly ThemeMeta[] = [
  { id: 'dark', label: 'Dark', scheme: 'dark', swatches: ['#000000', '#19191b', '#a86af4'] },
  { id: 'light', label: 'Light', scheme: 'light', swatches: ['#ffffff', '#f5f5f5', '#7438dc'] },
  { id: 'nord', label: 'Nord', scheme: 'dark', swatches: ['#2e3440', '#3b4252', '#88c0d0'] },
  { id: 'poimandres', label: 'Poimandres', scheme: 'dark', swatches: ['#1b1e28', '#252b37', '#5de4c7'] },
  { id: 'aura', label: 'Aura', scheme: 'dark', swatches: ['#15141b', '#1c1b22', '#a277ff'] },
  { id: 'catppuccin', label: 'Catppuccin', scheme: 'dark', swatches: ['#1e1e2e', '#313244', '#cba6f7'] },
  { id: 'github', label: 'GitHub', scheme: 'dark', swatches: ['#0d1117', '#161b22', '#2f81f7'] },
  { id: 'github-legacy', label: 'GitHub (Legacy)', scheme: 'light', swatches: ['#ffffff', '#f6f8fa', '#0366d6'] },
  { id: 'vercel', label: 'Vercel', scheme: 'dark', swatches: ['#000000', '#111111', '#0070f3'] },
  { id: 'mono', label: 'Mono', scheme: 'dark', swatches: ['#111111', '#1a1a1a', '#e5e5e5'] },
  { id: 'discord', label: 'Discord', scheme: 'dark', swatches: ['#313338', '#2b2d31', '#5865f2'] },
  { id: 'spotify', label: 'Spotify', scheme: 'dark', swatches: ['#121212', '#282828', '#1db954'] },
  { id: 'soundcloud-dark', label: 'SoundCloud Dark', scheme: 'dark', swatches: ['#111111', '#1f1f1f', '#ff5500'] },
  { id: 'glassy', label: 'Glassy', scheme: 'dark', swatches: ['#000000', '#1c1c1c', '#ffffff'] },
  { id: 'glassy-light', label: 'Glassy Light', scheme: 'light', swatches: ['#ededf0', '#ffffff', '#111111'] },
];

const THEME_IDS = new Set<string>(THEMES.map((t) => t.id));
const THEME_SCHEME = new Map<Theme, 'light' | 'dark'>(THEMES.map((t) => [t.id, t.scheme]));
const THEME_LABELS = new Map<Theme, string>(THEMES.map((t) => [t.id, t.label]));

export function isTheme(value: string | null | undefined): value is Theme {
  return value != null && THEME_IDS.has(value);
}

export function getThemeLabel(pref: ThemePreference): string {
  if (pref === 'auto') return 'Auto';
  return THEME_LABELS.get(pref) ?? pref;
}

export function isLightTheme(t: Theme): boolean {
  return THEME_SCHEME.get(t) === 'light';
}

const STORAGE_KEY = 'soundome:theme:v1';

function readStoredPreference(): ThemePreference {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw === 'auto' || isTheme(raw)) return raw;
  } catch {
    // ignore storage errors (e.g. private browsing restrictions)
  }
  return 'auto';
}

function resolveTheme(pref: ThemePreference, now = new Date()): Theme {
  if (pref !== 'auto') return pref;
  // Local daylight picks the theme: light 07:00–19:00, dark otherwise.
  const hour = now.getHours();
  return hour >= 7 && hour < 19 ? 'light' : 'dark';
}

const initialPreference = readStoredPreference();

// Seeded by the pre-paint script in index.html; observeTheme keeps it current.
export const theme = $state<{ current: Theme; preference: ThemePreference }>({
  current: isTheme(document.documentElement.dataset.theme)
    ? document.documentElement.dataset.theme
    : resolveTheme(initialPreference),
  preference: initialPreference,
});

let syncObserver: (() => void) | null = null;

function applyTheme(now = new Date()): void {
  const root = document.documentElement;
  theme.current = resolveTheme(theme.preference, now);
  root.dataset.theme = theme.current;
  const background = getComputedStyle(root).getPropertyValue('--bg').trim();
  if (background) {
    document.querySelector('meta[name="theme-color"]')?.setAttribute('content', background);
  }
  document
    .querySelector('meta[name="apple-mobile-web-app-status-bar-style"]')
    ?.setAttribute('content', isLightTheme(theme.current) ? 'default' : 'black-translucent');
}

export function setThemePreference(pref: ThemePreference): void {
  theme.preference = pref;
  try {
    if (pref === 'auto') {
      localStorage.removeItem(STORAGE_KEY);
    } else {
      localStorage.setItem(STORAGE_KEY, pref);
    }
  } catch {
    // ignore storage errors
  }
  if (syncObserver) {
    syncObserver();
  } else {
    applyTheme();
  }
}

export function cycleTheme(): void {
  const order: ThemePreference[] = ['auto', ...THEMES.map((t) => t.id)];
  const idx = order.indexOf(theme.preference);
  const next = order[(idx + 1) % order.length];
  setThemePreference(next);
}

export function observeTheme(): () => void {
  let timer: number | undefined;

  function update() {
    window.clearTimeout(timer);
    const now = new Date();
    applyTheme(now);

    if (theme.preference === 'auto') {
      const hour = now.getHours();
      const next = new Date(now);
      if (hour < 7) {
        next.setHours(7, 0, 0, 0);
      } else if (hour < 19) {
        next.setHours(19, 0, 0, 0);
      } else {
        next.setDate(next.getDate() + 1);
        next.setHours(7, 0, 0, 0);
      }
      timer = window.setTimeout(update, next.getTime() - now.getTime() + 1);
    }
  }

  function onVisibility() {
    if (document.visibilityState === 'visible') update();
  }

  function onStorage(e: StorageEvent) {
    if (e.key === STORAGE_KEY) {
      theme.preference = readStoredPreference();
      update();
    }
  }

  syncObserver = update;
  update();
  window.addEventListener('focus', update);
  window.addEventListener('storage', onStorage);
  document.addEventListener('visibilitychange', onVisibility);
  return () => {
    if (syncObserver === update) syncObserver = null;
    window.clearTimeout(timer);
    window.removeEventListener('focus', update);
    window.removeEventListener('storage', onStorage);
    document.removeEventListener('visibilitychange', onVisibility);
  };
}
