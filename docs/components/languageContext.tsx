'use client';

import {createContext, use, useCallback, useState} from 'react';
import styled from '@emotion/styled';
import {CompactSelect} from '@sentry/scraps/compactSelect';
import {OverlayTrigger} from '@sentry/scraps/overlayTrigger';

import {DEFAULT_LANGUAGE, getLanguage, type Language, LANGUAGE_COOKIE, LANGUAGES} from './languages';

const LanguageContext = createContext<{
  language: Language;
  setLanguage: (language: Language) => void;
}>({language: DEFAULT_LANGUAGE, setLanguage: () => {}});

export function useLanguage() {
  return use(LanguageContext);
}

/**
 * Holds the reader's language for the whole site. The layout doesn't remount
 * between pages, so the choice carries across navigation. It's also saved in a
 * cookie that the layout reads, so the server renders the right samples.
 */
export function LanguageProvider({
  children,
  initialCookie,
}: {
  children: React.ReactNode;
  initialCookie: string | undefined;
}) {
  const [language, setLanguageState] = useState<Language>(
    () => getLanguage(initialCookie) ?? DEFAULT_LANGUAGE
  );

  const setLanguage = useCallback((next: Language) => {
    setLanguageState(next);
    document.cookie = `${LANGUAGE_COOKIE}=${next.id}; path=/; max-age=31536000; samesite=lax`;
  }, []);

  return <LanguageContext value={{language, setLanguage}}>{children}</LanguageContext>;
}

/** Picks the site's language. `fullWidth` fills the sidebar. */
export function LanguageSelect({fullWidth = false}: {fullWidth?: boolean}) {
  const {language, setLanguage} = useLanguage();
  const Select = fullWidth ? FullWidthSelect : CompactSelect;
  const Trigger = fullWidth ? FullWidthTrigger : OverlayTrigger.Button;
  return (
    <Select
      size="sm"
      aria-label="Language"
      // The sidebar scrolls, which would clip an absolutely positioned menu and
      // squeeze it sideways to fit, so position it against the whole page.
      strategy="fixed"
      preventOverflowOptions={{
        boundary: typeof document === 'undefined' ? undefined : document.body,
      }}
      value={language.id}
      options={LANGUAGES.map(({id, label}) => ({value: id, label}))}
      onChange={option => {
        const next = getLanguage(option.value);
        if (next) {
          setLanguage(next);
        }
      }}
      trigger={triggerProps => (
        <Trigger {...triggerProps} size="sm">
          {language.label}
        </Trigger>
      )}
    />
  );
}

// Fill the sidebar's width, with the chevron at the far edge.
const FullWidthSelect = styled(CompactSelect)`
  width: 100%;
` as typeof CompactSelect;

const FullWidthTrigger = styled(OverlayTrigger.Button)`
  width: 100%;

  > span {
    justify-content: space-between;
  }
`;
