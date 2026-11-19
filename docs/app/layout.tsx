import type {Metadata} from 'next';
import {cookies} from 'next/headers';
import {Roboto_Mono, Rubik} from 'next/font/google';

import {DocsShell} from '@/components/docsShell';
import {Providers} from '@/components/providers';
import {LANGUAGE_COOKIE} from '@/components/languages';
import {modeFromCookie, THEME_COOKIE} from '@/components/themeMode';

import './globals.css';

const rubik = Rubik({subsets: ['latin'], variable: '--font-rubik'});
const robotoMono = Roboto_Mono({subsets: ['latin'], variable: '--font-roboto-mono'});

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
      className={`${rubik.variable} ${robotoMono.variable}`}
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
