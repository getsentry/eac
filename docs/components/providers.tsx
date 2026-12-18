'use client';

import {TooltipProvider} from '@/components/ui/tooltip';

import {LanguageProvider} from './languageContext';
import {ThemeModeProvider} from './themeContext';

export function Providers({
  children,
  languageCookie,
  themeCookie,
}: {
  children: React.ReactNode;
  languageCookie: string | undefined;
  themeCookie: string | undefined;
}) {
  return (
    <ThemeModeProvider initialCookie={themeCookie}>
      <TooltipProvider>
        <LanguageProvider initialCookie={languageCookie}>{children}</LanguageProvider>
      </TooltipProvider>
    </ThemeModeProvider>
  );
}
