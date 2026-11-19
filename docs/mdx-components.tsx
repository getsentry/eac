import type {MDXComponents} from 'mdx/types';

import {
  Anchor,
  Callout,
  CodeFile,
  ForLanguage,
  H1,
  H2,
  H3,
  H4,
  LanguageCode,
  List,
  OrderedList,
  Paragraph,
  PhaseFlow,
  Pre,
  Table,
} from '@/components/mdx';

const components: MDXComponents = {
  h1: H1,
  h2: H2,
  h3: H3,
  h4: H4,
  p: Paragraph,
  a: Anchor,
  pre: Pre,
  ul: List,
  ol: OrderedList,
  // Available in every .mdx page without an import.
  Callout,
  CodeFile,
  ForLanguage,
  LanguageCode,
  PhaseFlow,
  Table,
};

export function useMDXComponents(): MDXComponents {
  return components;
}
