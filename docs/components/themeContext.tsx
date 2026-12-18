'use client';

import {createContext, use, useCallback, useEffect, useState} from 'react';

import {isExplicitChoice, modeFromCookie, THEME_COOKIE, type ThemeMode} from './themeMode';

const ThemeModeContext = createContext<{mode: ThemeMode; toggle: () => void}>({
  mode: 'light',
  toggle: () => {},
});

export function useThemeMode() {
  return use(ThemeModeContext);
}

function saveCookie(value: string) {
  document.cookie = `${THEME_COOKIE}=${value}; path=/; max-age=31536000; samesite=lax`;
}

export function ThemeModeProvider({
  children,
  initialCookie,
}: {
  children: React.ReactNode;
  initialCookie: string | undefined;
}) {
  const [mode, setMode] = useState<ThemeMode>(() => modeFromCookie(initialCookie));
  const [explicit, setExplicit] = useState(() => isExplicitChoice(initialCookie));

  // Until the reader picks a theme, follow the OS, including when it changes.
  useEffect(() => {
    if (explicit) {
      return undefined;
    }
    const query = window.matchMedia('(prefers-color-scheme: dark)');
    const sync = () => {
      const systemMode: ThemeMode = query.matches ? 'dark' : 'light';
      setMode(systemMode);
      saveCookie(`system-${systemMode}`);
    };
    sync();
    query.addEventListener('change', sync);
    return () => query.removeEventListener('change', sync);
  }, [explicit]);

  const toggle = useCallback(() => {
    const next: ThemeMode = mode === 'dark' ? 'light' : 'dark';
    setMode(next);
    setExplicit(true);
    saveCookie(next);
  }, [mode]);

  // The layout renders the cookie's mode; keep <html> in step as it changes.
  useEffect(() => {
    const root = document.documentElement;
    root.dataset.colorScheme = mode;
    root.classList.toggle('dark', mode === 'dark');
    root.style.colorScheme = mode;
  }, [mode]);

  return <ThemeModeContext value={{mode, toggle}}>{children}</ThemeModeContext>;
}
