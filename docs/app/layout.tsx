import type {Metadata} from 'next';
import {cookies} from 'next/headers';

import {DocsShell} from '@/components/docsShell';
import {Providers} from '@/components/providers';
import {LANGUAGE_COOKIE} from '@/components/languages';
import {modeFromCookie, THEME_COOKIE} from '@/components/themeMode';

import '@sentry/scraps/fonts.css';
import './globals.css';

export const metadata: Metadata = {
  title: {default: 'eac docs', template: '%s · eac docs'},
  description: 'Define evals as code and run them with one CLI.',
};

export default async function RootLayout({children}: {children: React.ReactNode}) {
  const cookieStore = await cookies();
  const themeCookie = cookieStore.get(THEME_COOKIE)?.value;
  const languageCookie = cookieStore.get(LANGUAGE_COOKIE)?.value;
  return (
    <html
      lang="en"
      style={{colorScheme: modeFromCookie(themeCookie)}}
    >
      <body>
        <Providers themeCookie={themeCookie} languageCookie={languageCookie}>
          <DocsShell>{children}</DocsShell>
        </Providers>
      </body>
    </html>
  );
}
