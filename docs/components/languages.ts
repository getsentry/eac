/**
 * The languages eac has an SDK for. The first is the default.
 *
 * `fences` are the code fence languages that count as this language, so a
 * ```python block inside <LanguageCode> is picked when Python is selected.
 */
export const LANGUAGES = [{id: 'python', label: 'Python', fences: ['python', 'py']}] as const;

/** Cookie holding the reader's language, read by the layout. */
export const LANGUAGE_COOKIE = 'eac-docs-language';

export type LanguageId = (typeof LANGUAGES)[number]['id'];

export type Language = (typeof LANGUAGES)[number];

export const DEFAULT_LANGUAGE: Language = LANGUAGES[0];

export function getLanguage(id: string | null | undefined): Language | undefined {
  return LANGUAGES.find(language => language.id === id);
}

/** Which language a code fence (e.g. `py`) belongs to, if any. */
export function languageForFence(fence: string): Language | undefined {
  return LANGUAGES.find(language => (language.fences as readonly string[]).includes(fence));
}
