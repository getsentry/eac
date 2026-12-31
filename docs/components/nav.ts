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
      {title: 'How eac works', href: '/concepts'},
    ],
  },
  {
    title: 'Writing evals',
    items: [
      // Shared by offline and online evals, so above both groups.
      {title: 'Judges', href: '/judges'},
      {title: 'Credentials', href: '/credentials'},
      {
        title: 'Offline evals',
        items: [
          {title: 'Cases and runners', href: '/cases-and-runners'},
          {title: 'Fixtures', href: '/fixtures'},
          {title: 'Comparing variants', href: '/comparing-variants'},
        ],
      },
      {
        title: 'Online evals',
        items: [
          {title: 'Online runners', href: '/online-evals'},
          {title: 'Sampling', href: '/sampling'},
        ],
      },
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

/** Every page in sidebar order, for the previous and next links. */
export const PAGES: NavItem[] = NAV.flatMap(section =>
  section.items.flatMap(entry => (isNavGroup(entry) ? entry.items : [entry]))
);
