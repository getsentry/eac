import type {MDXComponents} from 'mdx/types';

import {
  Anchor,
  Callout,
  Code,
  CodeFile,
  ForLanguage,
  H1,
  H2,
  H3,
  H4,
  LanguageCode,
  List,
  OrderedList,
  PhaseFlow,
  Pre,
  Table,
} from '@/components/mdx';

const components: MDXComponents = {
  h1: H1,
  h2: H2,
  h3: H3,
  h4: H4,
  a: Anchor,
  pre: Pre,
  ul: List,
  ol: OrderedList,
  // Available in every .mdx page without an import.
  Callout,
  Code,
  CodeFile,
  ForLanguage,
  LanguageCode,
  PhaseFlow,
  Table,
};

export function useMDXComponents(): MDXComponents {
  return components;
}
