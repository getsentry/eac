export interface NavItem {
  href: string;
  title: string;
}

export interface NavSection {
  items: NavItem[];
  title: string;
}

export const NAV: NavSection[] = [
  {
    title: 'Getting started',
    items: [
      {title: 'Introduction', href: '/introduction'},
      {title: 'Quick start', href: '/quick-start'},
      {title: 'How eac works', href: '/concepts'},
    ],
  },
  {
    title: 'Writing evals',
    items: [
      {title: 'Cases and runners', href: '/cases-and-runners'},
      {title: 'Judges', href: '/judges'},
      {title: 'Seeds', href: '/seeds'},
      {title: 'Online evals', href: '/online-evals'},
      {title: 'Credentials', href: '/credentials'},
    ],
  },
  {
    title: 'Reference',
    items: [
      {title: 'CLI', href: '/cli'},
      {title: 'Configuration', href: '/configuration'},
      {title: 'Run directory', href: '/run-directory'},
      {title: 'Worker protocol', href: '/protocol'},
    ],
  },
];
