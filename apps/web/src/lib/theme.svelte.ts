export type Theme = 'light' | 'dark';
export type ThemePreference = 'auto' | 'light' | 'dark';

const STORAGE_KEY = 'soundome:theme:v1';

function readStoredPreference(): ThemePreference {
  try {
    const raw = localStorage.getItem(STORAGE_KEY);
    if (raw === 'light' || raw === 'dark' || raw === 'auto') return raw;
  } catch {
    // ignore storage errors (e.g. private browsing restrictions)
  }
  return 'auto';
}

function resolveTheme(pref: ThemePreference, now = new Date()): Theme {
  if (pref === 'light' || pref === 'dark') return pref;
  // Local daylight picks the theme: light 07:00–19:00, dark otherwise.
  const hour = now.getHours();
  return hour >= 7 && hour < 19 ? 'light' : 'dark';
}

const initialPreference = readStoredPreference();

// Seeded by the pre-paint script in index.html; observeTheme keeps it current.
export const theme = $state<{ current: Theme; preference: ThemePreference }>({
  current:
    document.documentElement.dataset.theme === 'light' || document.documentElement.dataset.theme === 'dark'
      ? (document.documentElement.dataset.theme as Theme)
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
    ?.setAttribute('content', theme.current === 'light' ? 'default' : 'black-translucent');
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
  const next: ThemePreference =
    theme.preference === 'auto' ? 'light' : theme.preference === 'light' ? 'dark' : 'auto';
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
