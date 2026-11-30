'use client';

import {createContext, use, useCallback, useEffect, useState} from 'react';
import {Global, ThemeProvider} from '@emotion/react';
import {darkTheme, lightTheme} from '@sentry/scraps/theme';

import {isExplicitChoice, modeFromCookie, THEME_COOKIE, type ThemeMode} from './themeMode';

// 'Mono Box Drawing' (app/globals.css) supplies the box-drawing glyphs Roboto
// Mono lacks, at the same width, so diagrams line up. The theme types each
// family as a string literal, hence the cast.
function withBoxDrawing(theme: typeof lightTheme): typeof lightTheme {
  return {
    ...theme,
    font: {
      ...theme.font,
      family: {...theme.font.family, mono: `'Mono Box Drawing', ${theme.font.family.mono}`},
    },
  } as unknown as typeof lightTheme;
}

export const THEMES = {
  light: withBoxDrawing(lightTheme),
  dark: withBoxDrawing(darkTheme as unknown as typeof lightTheme),
};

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

  const theme = THEMES[mode];

  return (
    <ThemeModeContext value={{mode, toggle}}>
      <ThemeProvider theme={theme}>
        <Global
          styles={{
            html: {
              colorScheme: mode,
              background: theme.tokens.background.primary,
            },
            body: {fontFamily: theme.font.family.sans},
            'pre, code, kbd': {fontFamily: theme.font.family.mono},
          }}
        />
        {children}
      </ThemeProvider>
    </ThemeModeContext>
  );
}
