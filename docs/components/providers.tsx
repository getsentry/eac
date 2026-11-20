'use client';

import NextLink from 'next/link';
import {LinkBehaviorContextProvider, type LinkProps} from '@sentry/scraps/link';

import {EmotionRegistry} from './emotionRegistry';
import {LanguageProvider} from './languageContext';
import {ThemeModeProvider} from './themeContext';

// Route Scraps' <Link> through next/link for client-side navigation.
function RouterLink({
  to,
  replace,
  preventScrollReset: _preventScrollReset,
  reloadDocument: _reloadDocument,
  state: _state,
  ...props
}: LinkProps) {
  const href = typeof to === 'string' ? to : (to.pathname ?? '') + (to.hash ?? '');
  // Spread first: Scraps' <LinkButton> passes `href: undefined` alongside `to`.
  return <NextLink {...props} href={href} replace={replace} />;
}

const linkBehavior = {
  component: RouterLink,
  behavior: (props: LinkProps) => props,
};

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
    <EmotionRegistry>
      <ThemeModeProvider initialCookie={themeCookie}>
        <LinkBehaviorContextProvider value={linkBehavior}>
          <LanguageProvider initialCookie={languageCookie}>{children}</LanguageProvider>
        </LinkBehaviorContextProvider>
      </ThemeModeProvider>
    </EmotionRegistry>
  );
}
