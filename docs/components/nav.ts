export interface NavItem {
  href: string;
  title: string;
}

/** A sub-heading inside a section, with its own pages. */
export interface NavGroup {
  items: NavItem[];
  title: string;
}

export interface NavSection {
  items: Array<NavItem | NavGroup>;
  title: string;
}

export function isNavGroup(entry: NavItem | NavGroup): entry is NavGroup {
  return 'items' in entry;
}

export const NAV: NavSection[] = [
  {
    title: 'Getting started',
    items: [
      {title: 'Introduction', href: '/introduction'},
      {title: 'Quick start', href: '/quick-start'},
    ],
  },
  {
    title: 'Evals',
    items: [
      {title: 'Offline evals', href: '/offline-evals'},
      {title: 'Online evals', href: '/online-evals'},
    ],
  },
  {
    title: 'Concepts',
    items: [
      {title: 'Cases', href: '/cases'},
      {title: 'Judges', href: '/judges'},
      {title: 'Fixtures', href: '/fixtures'},
      {title: 'Trajectories', href: '/atif'},
      {title: 'Credentials', href: '/credentials'},
      {title: 'Runs', href: '/runs'},
    ],
  },
  {
    title: 'Reference',
    items: [
      {title: 'CLI', href: '/cli'},
      {title: 'Configuration', href: '/configuration'},
      {title: 'Worker protocol', href: '/protocol'},
    ],
  },
];

/** Every page in sidebar order, for the previous and next links. */
export const PAGES: NavItem[] = NAV.flatMap(section =>
  section.items.flatMap(entry => (isNavGroup(entry) ? entry.items : [entry]))
);
