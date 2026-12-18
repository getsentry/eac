'use client';

import {createContext, use, useCallback, useState} from 'react';

import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from '@/components/ui/select';
import {cn} from '@/lib/utils';

import {
  DEFAULT_LANGUAGE,
  getLanguage,
  type Language,
  LANGUAGE_COOKIE,
  LANGUAGES,
} from './languages';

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

const LANGUAGE_ITEMS = LANGUAGES.map(({id, label}) => ({value: id, label}));

/** Picks the site's language. */
export function LanguageSelect({className}: {className?: string}) {
  const {language, setLanguage} = useLanguage();
  return (
    <Select
      items={LANGUAGE_ITEMS}
      value={language.id}
      onValueChange={id => {
        const next = getLanguage(id);
        if (next) {
          setLanguage(next);
        }
      }}
    >
      <SelectTrigger size="sm" aria-label="Language" className={cn('min-w-32', className)}>
        <SelectValue />
      </SelectTrigger>
      <SelectContent>
        {LANGUAGE_ITEMS.map(item => (
          <SelectItem key={item.value} value={item.value}>
            {item.label}
          </SelectItem>
        ))}
      </SelectContent>
    </Select>
  );
}
