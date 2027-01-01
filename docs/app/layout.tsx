import type {Metadata} from 'next';
import {Analytics} from '@vercel/analytics/next';
import {cookies} from 'next/headers';

import {DocsShell} from '@/components/docsShell';
import {Providers} from '@/components/providers';
import {LANGUAGE_COOKIE} from '@/components/languages';
import {modeFromCookie, THEME_COOKIE} from '@/components/themeMode';

import './globals.css';

export const metadata: Metadata = {
  title: {default: 'eac docs', template: '%s · eac docs'},
  description: 'Define evals as code and run them with one CLI.',
};

export default async function RootLayout({children}: {children: React.ReactNode}) {
  const cookieStore = await cookies();
  const themeCookie = cookieStore.get(THEME_COOKIE)?.value;
  const languageCookie = cookieStore.get(LANGUAGE_COOKIE)?.value;
  const mode = modeFromCookie(themeCookie);
  return (
    // Scraps colors follow `data-color-scheme`; shadcn/ui's `dark:` variants follow the class.
    // ThemeModeProvider keeps both in step when the mode changes.
    <html
      lang="en"
      className={mode === 'dark' ? 'dark' : undefined}
      data-color-scheme={mode}
      style={{colorScheme: mode}}
    >
      <body>
        <Providers themeCookie={themeCookie} languageCookie={languageCookie}>
          <DocsShell>{children}</DocsShell>
        </Providers>
        <Analytics />
      </body>
    </html>
  );
}
