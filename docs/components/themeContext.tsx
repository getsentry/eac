'use client';

import {createContext, use, useCallback, useEffect, useState} from 'react';
import {Global, ThemeProvider} from '@emotion/react';
import {darkTheme, lightTheme} from '@sentry/scraps/theme';

import {isExplicitChoice, modeFromCookie, THEME_COOKIE, type ThemeMode} from './themeMode';

// Scraps' theme names its fonts directly, while next/font serves them under
// generated names, so point the theme at the CSS variables next/font sets.
// The theme types each family as a string literal, hence the cast.
function withFonts(theme: typeof lightTheme): typeof lightTheme {
  return {
    ...theme,
    font: {
      ...theme.font,
      family: {
        sans: `var(--font-rubik), ${theme.font.family.sans}`,
        // 'Mono Box Drawing' (app/globals.css) supplies the box-drawing
        // glyphs Roboto Mono lacks, at the same width, so diagrams line up.
        mono: `'Mono Box Drawing', var(--font-roboto-mono), Menlo, ${theme.font.family.mono}`,
      },
    },
  } as unknown as typeof lightTheme;
}

export const THEMES = {
  light: withFonts(lightTheme),
  dark: withFonts(darkTheme as unknown as typeof lightTheme),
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
          }}
        />
        {children}
      </ThemeProvider>
    </ThemeModeContext>
  );
}
