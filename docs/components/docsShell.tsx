'use client';

import styled from '@emotion/styled';
import {usePathname} from 'next/navigation';
import {IconGithub} from '@sentry/icons/github';
import {IconMoon} from '@sentry/icons/moon';
import {IconSun} from '@sentry/icons/sun';
import {Badge} from '@sentry/scraps/badge';
import {Button, LinkButton} from '@sentry/scraps/button';
import {Flex, Stack} from '@sentry/scraps/layout';
import {Link} from '@sentry/scraps/link';
import {Prose, Text} from '@sentry/scraps/text';

import {LanguageSelect} from './languageContext';
import {NAV} from './nav';
import {useThemeMode} from './themeContext';

const PAGES = NAV.flatMap(section => section.items);

export function DocsShell({children}: {children: React.ReactNode}) {
  const pathname = usePathname();
  const index = PAGES.findIndex(page => page.href === pathname);
  const prev = index > 0 ? PAGES[index - 1] : undefined;
  const next = index >= 0 && index < PAGES.length - 1 ? PAGES[index + 1] : undefined;

  // The landing page is full width, without the sidebar or pager.
  if (pathname === '/') {
    return (
      <Page>
        <SiteHeader />
        {children}
      </Page>
    );
  }

  return (
    <Page>
      <SiteHeader />
      <Body>
        <Sidebar aria-label="Docs">
          <Stack gap="xl">
            <Stack gap="sm">
              <Text size="xs" variant="muted" uppercase bold>
                Language
              </Text>
              <LanguageSelect />
            </Stack>
            {NAV.map(section => (
              <Stack key={section.title} gap="sm">
                <Text size="xs" variant="muted" uppercase bold>
                  {section.title}
                </Text>
                <Stack as="ul" gap="2xs">
                  {section.items.map(item => (
                    <li key={item.href}>
                      <NavLink
                        to={item.href}
                        aria-current={item.href === pathname ? 'page' : undefined}
                      >
                        {item.title}
                      </NavLink>
                    </li>
                  ))}
                </Stack>
              </Stack>
            ))}
          </Stack>
        </Sidebar>
        <Main>
          <Prose>{children}</Prose>
          {(prev || next) && (
            <Pager>
              {prev ? (
                <PagerLink to={prev.href}>
                  <Text size="xs" variant="muted">
                    Previous
                  </Text>
                  <Text size="md">{prev.title}</Text>
                </PagerLink>
              ) : (
                <span />
              )}
              {next ? (
                <PagerLink to={next.href} data-align="end">
                  <Text size="xs" variant="muted">
                    Next
                  </Text>
                  <Text size="md">{next.title}</Text>
                </PagerLink>
              ) : null}
            </Pager>
          )}
        </Main>
      </Body>
    </Page>
  );
}

function SiteHeader() {
  return (
    <Header>
      <Flex align="center" gap="md">
        <Link to="/" aria-label="eac home">
          <Stack gap="2xs">
            <Text size="xl" bold density="compressed">
              eac
            </Text>
            <Text size="xs" variant="muted" density="compressed">
              evals as code
            </Text>
          </Stack>
        </Link>
        <Badge variant="muted" aria-label={`Latest version ${process.env.EAC_VERSION}`}>
          v{process.env.EAC_VERSION}
        </Badge>
      </Flex>
      <Flex align="center" gap="xs">
        <LinkButton to="/introduction" size="sm" variant="transparent">
          Docs
        </LinkButton>
        <LinkButton
          href="https://github.com/getsentry/eac"
          external
          size="sm"
          variant="transparent"
          icon={<IconGithub />}
          aria-label="GitHub repository"
        />
        <ThemeToggle />
      </Flex>
    </Header>
  );
}

function ThemeToggle() {
  const {mode, toggle} = useThemeMode();
  const label = mode === 'dark' ? 'Switch to light theme' : 'Switch to dark theme';
  return (
    <Button
      size="sm"
      variant="transparent"
      icon={mode === 'dark' ? <IconSun /> : <IconMoon />}
      aria-label={label}
      tooltipProps={{title: label}}
      onClick={toggle}
    />
  );
}

const Page = styled('div')`
  min-height: 100vh;
  background: ${p => p.theme.tokens.background.primary};
  color: ${p => p.theme.tokens.content.primary};
`;

const Header = styled('header')`
  position: sticky;
  top: 0;
  z-index: 10;
  display: flex;
  align-items: center;
  justify-content: space-between;
  height: 56px;
  padding: 0 ${p => p.theme.space['2xl']};
  background: ${p => p.theme.tokens.background.primary};
  border-bottom: 1px solid ${p => p.theme.tokens.border.primary};

  a {
    color: inherit;
    text-decoration: none;
  }
`;

const Body = styled('div')`
  display: flex;
  max-width: 1200px;
  margin: 0 auto;
`;

const Sidebar = styled('nav')`
  position: sticky;
  top: 56px;
  flex-shrink: 0;
  align-self: flex-start;
  width: 240px;
  height: calc(100vh - 56px);
  overflow-y: auto;
  padding: ${p => p.theme.space['2xl']};
  border-right: 1px solid ${p => p.theme.tokens.border.secondary};

  ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  @media (max-width: ${p => p.theme.breakpoints.sm}) {
    display: none;
  }
`;

const NavLink = styled(Link)`
  display: block;
  padding: ${p => `${p.theme.space.xs} ${p.theme.space.md}`};
  border-radius: ${p => p.theme.radius.md};
  color: ${p => p.theme.tokens.content.secondary};
  font-size: ${p => p.theme.font.size.md};
  text-decoration: none;

  &:hover {
    color: ${p => p.theme.tokens.content.primary};
    background: ${p => p.theme.tokens.background.secondary};
  }

  &[aria-current='page'] {
    color: ${p => p.theme.tokens.content.accent};
    background: ${p => p.theme.tokens.background.transparent.accent.muted};
    font-weight: ${p => p.theme.font.weight.sans.medium};
  }
`;

const Main = styled('main')`
  flex: 1;
  min-width: 0;
  max-width: 820px;
  padding: ${p => `${p.theme.space['3xl']} ${p.theme.space['3xl']} 96px`};
  font-size: ${p => p.theme.font.size.lg};
  line-height: 1.6;

  @media (max-width: ${p => p.theme.breakpoints.sm}) {
    padding: ${p => p.theme.space.xl};
  }
`;

const Pager = styled('nav')`
  display: flex;
  justify-content: space-between;
  gap: ${p => p.theme.space.lg};
  margin-top: 64px;
  padding-top: ${p => p.theme.space['2xl']};
  border-top: 1px solid ${p => p.theme.tokens.border.secondary};
`;

const PagerLink = styled(Link)`
  display: flex;
  flex-direction: column;
  gap: ${p => p.theme.space.xs};
  padding: ${p => `${p.theme.space.md} ${p.theme.space.lg}`};
  border: 1px solid ${p => p.theme.tokens.border.primary};
  border-radius: ${p => p.theme.radius.md};
  text-decoration: none;

  &[data-align='end'] {
    align-items: flex-end;
    margin-left: auto;
  }
`;
