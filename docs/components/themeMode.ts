/**
 * The light/dark choice is kept in a cookie so the server can render the
 * right theme and there's no flash of the wrong one on load.
 *
 * - `light` / `dark`: the reader picked one with the switcher.
 * - `system-light` / `system-dark`: no pick yet, so follow the OS. The suffix
 *   is what the OS was last time, for the server to render with.
 */
export const THEME_COOKIE = 'eac-docs-theme';

export type ThemeMode = 'light' | 'dark';

export function modeFromCookie(value: string | undefined): ThemeMode {
  return value?.endsWith('dark') ? 'dark' : 'light';
}

export function isExplicitChoice(value: string | undefined): boolean {
  return value === 'light' || value === 'dark';
}
