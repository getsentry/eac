'use client';

import {useState} from 'react';
import Image from 'next/image';
import NextLink from 'next/link';
import {usePathname} from 'next/navigation';
import {IconBook, IconBrandGithub, IconMenu2, IconMoon, IconSun} from '@tabler/icons-react';

import {Badge} from '@/components/ui/badge';
import {Button} from '@/components/ui/button';
import {Sheet, SheetContent, SheetHeader, SheetTitle, SheetTrigger} from '@/components/ui/sheet';
import {
  Sidebar,
  SidebarContent,
  SidebarGroup,
  SidebarGroupLabel,
  SidebarHeader,
  SidebarMenu,
  SidebarMenuButton,
  SidebarMenuItem,
  SidebarMenuSub,
  SidebarMenuSubButton,
  SidebarMenuSubItem,
  SidebarProvider,
} from '@/components/ui/sidebar';
import {Tooltip, TooltipContent, TooltipTrigger} from '@/components/ui/tooltip';

import {LanguageSelect} from './languageContext';
import {isNavGroup, NAV, PAGES} from './nav';
import {useThemeMode} from './themeContext';

const REPO_URL = 'https://github.com/getsentry/eac';

export function DocsShell({children}: {children: React.ReactNode}) {
  const pathname = usePathname();
  const index = PAGES.findIndex(page => page.href === pathname);
  const prev = index > 0 ? PAGES[index - 1] : undefined;
  const next = index >= 0 && index < PAGES.length - 1 ? PAGES[index + 1] : undefined;

  // The landing page is full width, without the sidebar or pager.
  if (pathname === '/') {
    return (
      <div className="flex min-h-svh flex-col">
        <SiteHeader showMenu={false} />
        {children}
      </div>
    );
  }

  return (
    // The provider gives the sidebar's menu components their context; the nav
    // itself doesn't collapse, it moves into a sheet below md.
    <SidebarProvider className="flex-col">
      <SiteHeader showMenu />
      <div className="flex flex-1">
        <Sidebar
          collapsible="none"
          aria-label="Docs"
          className="sticky top-14 hidden h-[calc(100svh-3.5rem)] shrink-0 border-r md:flex"
        >
          <DocsNav pathname={pathname} />
        </Sidebar>
        <main className="min-w-0 flex-1 px-4 pt-10 pb-24 sm:px-6 lg:px-10">
          <article data-slot="prose" className="mx-auto max-w-3xl leading-7">
            {children}
          </article>
          {(prev || next) && (
            <nav
              aria-label="Pages"
              className="mx-auto mt-16 flex max-w-3xl justify-between gap-4 border-t pt-6"
            >
              {prev ? <PagerLink href={prev.href} label="Previous" title={prev.title} /> : <span />}
              {next && <PagerLink href={next.href} label="Next" title={next.title} end />}
            </nav>
          )}
        </main>
      </div>
    </SidebarProvider>
  );
}

function PagerLink({
  end = false,
  href,
  label,
  title,
}: {
  href: string;
  label: string;
  title: string;
  end?: boolean;
}) {
  return (
    <Button
      variant="outline"
      nativeButton={false}
      render={<NextLink href={href} />}
      className={`h-auto flex-col gap-1 px-4 py-3 ${end ? 'ml-auto items-end' : 'items-start'}`}
    >
      <span className="text-xs font-normal text-muted-foreground">{label}</span>
      <span>{title}</span>
    </Button>
  );
}

function DocsNav({pathname}: {pathname: string}) {
  return (
    <>
      <SidebarHeader className="px-4 pt-4">
        <LanguageSelect className="w-full" />
      </SidebarHeader>
      <SidebarContent>
        {NAV.map(section => (
          <SidebarGroup key={section.title}>
            <SidebarGroupLabel>{section.title}</SidebarGroupLabel>
            <SidebarMenu>
              {section.items.map(entry =>
                isNavGroup(entry) ? (
                  <SidebarMenuItem key={entry.title}>
                    <div className="flex h-8 items-center px-2 text-sm font-medium">
                      {entry.title}
                    </div>
                    <SidebarMenuSub>
                      {entry.items.map(item => (
                        <SidebarMenuSubItem key={item.href}>
                          <SidebarMenuSubButton
                            isActive={item.href === pathname}
                            aria-current={item.href === pathname ? 'page' : undefined}
                            render={<NextLink href={item.href} />}
                          >
                            {item.title}
                          </SidebarMenuSubButton>
                        </SidebarMenuSubItem>
                      ))}
                    </SidebarMenuSub>
                  </SidebarMenuItem>
                ) : (
                  <SidebarMenuItem key={entry.href}>
                    <SidebarMenuButton
                      isActive={entry.href === pathname}
                      aria-current={entry.href === pathname ? 'page' : undefined}
                      render={<NextLink href={entry.href} />}
                    >
                      {entry.title}
                    </SidebarMenuButton>
                  </SidebarMenuItem>
                )
              )}
            </SidebarMenu>
          </SidebarGroup>
        ))}
      </SidebarContent>
    </>
  );
}

function SiteHeader({showMenu}: {showMenu: boolean}) {
  return (
    <header className="sticky top-0 z-40 w-full border-b bg-background">
      <div className="flex h-14 items-center gap-2 px-4 sm:px-6">
        {showMenu && <MobileNav />}
        <NextLink href="/" aria-label="eac home" className="flex shrink-0 items-center gap-3">
          <Image src="/logo.svg" alt="" width={48} height={28} priority />
          <span className="hidden text-sm text-muted-foreground sm:inline">Evals-as-Code</span>
        </NextLink>
        <Badge variant="secondary" aria-label={`Latest version ${process.env.EAC_VERSION}`}>
          v{process.env.EAC_VERSION}
        </Badge>
        <div className="ml-auto flex shrink-0 items-center gap-1">
          <Button
            className="hidden sm:inline-flex"
            variant="ghost"
            size="sm"
            nativeButton={false}
            render={<NextLink href="/introduction" />}
          >
            <IconBook data-icon="inline-start" />
            Docs
          </Button>
          <Button
            variant="ghost"
            size="icon-sm"
            nativeButton={false}
            render={<a href={REPO_URL} target="_blank" rel="noreferrer noopener" />}
            aria-label="GitHub repository"
          >
            <IconBrandGithub />
          </Button>
          <ThemeToggle />
        </div>
      </div>
    </header>
  );
}

/** Below md, the docs nav moves into a sheet. */
function MobileNav() {
  const pathname = usePathname();
  const [open, setOpen] = useState(false);
  // Navigating anywhere closes the sheet; it stays closed when you come back.
  const [openedOn, setOpenedOn] = useState(pathname);
  if (openedOn !== pathname) {
    setOpenedOn(pathname);
    setOpen(false);
  }

  return (
    <Sheet open={open} onOpenChange={setOpen}>
      <SheetTrigger
        render={
          <Button variant="ghost" size="icon-sm" className="-ml-2 md:hidden" aria-label="Menu" />
        }
      >
        <IconMenu2 />
      </SheetTrigger>
      <SheetContent side="left" className="w-72 gap-0 bg-sidebar">
        <SheetHeader>
          <SheetTitle>eac docs</SheetTitle>
        </SheetHeader>
        <Sidebar collapsible="none" aria-label="Docs" className="w-full overflow-y-auto">
          <DocsNav pathname={pathname} />
        </Sidebar>
      </SheetContent>
    </Sheet>
  );
}

function ThemeToggle() {
  const {mode, toggle} = useThemeMode();
  const label = mode === 'dark' ? 'Switch to light theme' : 'Switch to dark theme';
  return (
    <Tooltip>
      <TooltipTrigger
        render={<Button variant="ghost" size="icon-sm" aria-label={label} onClick={toggle} />}
      >
        {mode === 'dark' ? <IconSun /> : <IconMoon />}
      </TooltipTrigger>
      <TooltipContent>{label}</TooltipContent>
    </Tooltip>
  );
}
