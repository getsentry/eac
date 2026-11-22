'use client';

import {Children, createContext, Fragment, isValidElement, use} from 'react';
import styled from '@emotion/styled';
import {Alert, type AlertProps} from '@sentry/scraps/alert';
import {CodeBlock} from '@sentry/scraps/codeBlock';
import {Container, Stack} from '@sentry/scraps/layout';
import {ExternalLink, Link} from '@sentry/scraps/link';
import {Table as ScrapsTable} from '@sentry/scraps/table';
import {Heading, Text} from '@sentry/scraps/text';

import {useLanguage} from './languageContext';
import {getLanguage, type Language, languageForFence} from './languages';

type HeadingLevel = 'h1' | 'h2' | 'h3' | 'h4';

const HEADING_SIZES = {h1: '3xl', h2: '2xl', h3: 'xl', h4: 'lg'} as const;

function textOf(node: React.ReactNode): string {
  if (typeof node === 'string' || typeof node === 'number') {
    return String(node);
  }
  if (Array.isArray(node)) {
    return node.map(textOf).join('');
  }
  if (isValidElement<{children?: React.ReactNode}>(node)) {
    return textOf(node.props.children);
  }
  return '';
}

function slugify(text: string): string {
  return text
    .toLowerCase()
    .replace(/[^a-z0-9\s-]/g, '')
    .trim()
    .replace(/\s+/g, '-');
}

function makeHeading(as: HeadingLevel) {
  return function MdxHeading({children}: {children?: React.ReactNode}) {
    const id = slugify(textOf(children));
    return (
      <AnchoredHeading as={as} id={id} size={HEADING_SIZES[as]}>
        {as === 'h1' ? children : <a href={`#${id}`}>{children}</a>}
      </AnchoredHeading>
    );
  };
}

export const H1 = makeHeading('h1');
export const H2 = makeHeading('h2');
export const H3 = makeHeading('h3');
export const H4 = makeHeading('h4');

const AnchoredHeading = styled(Heading)`
  scroll-margin-top: 72px;

  &:is(h2) {
    margin-top: 48px;
  }

  &:is(h3) {
    margin-top: ${p => p.theme.space['3xl']};
  }

  a {
    color: inherit;
    text-decoration: none;
  }

  a:hover::after {
    content: ' #';
    color: ${p => p.theme.tokens.content.secondary};
  }
`;

export function Paragraph({children}: {children?: React.ReactNode}) {
  return (
    <Text as="p" size="lg" density="comfortable">
      {children}
    </Text>
  );
}

export function Anchor({href = '', children}: React.AnchorHTMLAttributes<HTMLAnchorElement>) {
  if (/^https?:\/\//.test(href)) {
    return <ExternalLink href={href}>{children}</ExternalLink>;
  }
  return <Link to={href}>{children}</Link>;
}

// Set by <CodeFile> for the fenced code block inside it.
const CodeFileContext = createContext<{filename?: string; source?: string}>({});

const REPO_URL = 'https://github.com/getsentry/eac/blob/main';

/**
 * MDX renders fenced code as <pre><code className="language-x">...</code></pre>.
 * Pull the language and source out of that and hand them to Scraps' CodeBlock.
 */
export function Pre({children}: {children?: React.ReactNode}) {
  const {filename, source: sourcePath} = use(CodeFileContext);
  const code = Children.toArray(children).find(child => isValidElement(child));
  if (!isValidElement<{children?: React.ReactNode; className?: string}>(code)) {
    return <pre>{children}</pre>;
  }
  const language = code.props.className?.replace(/^language-/, '');
  const source = textOf(code.props.children).replace(/\n$/, '');
  return (
    <BlockSpacing>
      <CodeBlock
        filename={filename}
        icon={
          sourcePath ? (
            <SourceLink>
              <ExternalLink href={`${REPO_URL}/${sourcePath}`}>View on GitHub</ExternalLink>
            </SourceLink>
          ) : undefined
        }
        language={language === 'text' ? undefined : language}
      >
        {source}
      </CodeBlock>
    </BlockSpacing>
  );
}

// CodeBlock puts its icon before the filename. Move it to the right, by the
// copy button.
const SourceLink = styled('span')`
  order: 1;
  margin-left: auto;
  font-size: ${p => p.theme.font.size.sm};
`;

const BlockSpacing = styled('div')`
  margin-bottom: ${p => p.theme.space['2xl']};
`;

/**
 * Wrap a fenced code block to show a filename above it, and with `source`, a
 * link to the file in the repo:
 *
 *   <CodeFile filename="evals/triage/seed.py" source="examples/sentry-assistant-python/evals/triage/seed.py">
 *
 *   ```python
 *   ...
 *   ```
 *
 *   </CodeFile>
 */
export function CodeFile({
  children,
  filename,
  source,
}: {
  children: React.ReactNode;
  filename: string;
  /** Inside <LanguageCode>, the language this file is for. Overrides the fence. */
  lang?: string;
  /** The file's path from the repo root, linked to on GitHub. */
  source?: string;
}) {
  return <CodeFileContext value={{filename, source}}>{children}</CodeFileContext>;
}

/**
 * Content that only applies to some languages, e.g. install steps:
 *
 *   <ForLanguage lang="python">The SDK imports as `eac`.</ForLanguage>
 *
 * `lang` takes one id or several, comma-separated.
 */
export function ForLanguage({children, lang}: {children: React.ReactNode; lang: string}) {
  const {language} = useLanguage();
  const forceShow = use(ForceShowContext);
  const ids = lang.split(',').map(id => id.trim());
  return forceShow || ids.includes(language.id) ? children : null;
}

// Set by <LanguageCode> around its fallback sample, which is for a language
// other than the selected one but should still show.
const ForceShowContext = createContext(false);

/**
 * Which language a sample inside <LanguageCode> is for: its `lang` prop if it
 * has one, otherwise the first code fence inside it.
 */
function sampleLanguage(node: React.ReactNode): Language | undefined {
  if (!isValidElement<{children?: React.ReactNode; className?: string; lang?: string}>(node)) {
    return undefined;
  }
  if (node.props.lang) {
    return getLanguage(node.props.lang.split(',')[0]?.trim());
  }
  const fence = node.props.className?.match(/language-(\S+)/)?.[1];
  if (fence) {
    return languageForFence(fence);
  }
  for (const child of Children.toArray(node.props.children)) {
    const found = sampleLanguage(child);
    if (found) {
      return found;
    }
  }
  return undefined;
}

/**
 * The same example in each language. Shows the one for the selected language,
 * or the first one with a note when there isn't one yet:
 *
 *   <LanguageCode>
 *
 *   ```python
 *   ...
 *   ```
 *
 *   ```typescript
 *   ...
 *   ```
 *
 *   </LanguageCode>
 */
export function LanguageCode({children}: {children: React.ReactNode}) {
  const {language} = useLanguage();
  const samples = Children.toArray(children).filter(child => isValidElement(child));
  const match = samples.find(sample => sampleLanguage(sample)?.id === language.id);
  if (match) {
    return match;
  }
  const fallback = samples[0];
  if (!fallback) {
    return null;
  }
  const fallbackLanguage = sampleLanguage(fallback);
  return (
    <Fragment>
      <MissingSample>
        <Text size="sm" variant="muted">
          {`There's no ${language.label} example for this yet`}
          {fallbackLanguage ? `, so here's the ${fallbackLanguage.label} one.` : '.'}
        </Text>
      </MissingSample>
      <ForceShowContext value>{fallback}</ForceShowContext>
    </Fragment>
  );
}

const MissingSample = styled('div')`
  margin-bottom: ${p => p.theme.space.md};
`;

const CALLOUT_VARIANTS = {
  note: 'info',
  tip: 'success',
  warning: 'warning',
  danger: 'danger',
} as const satisfies Record<string, AlertProps['variant']>;

export function Callout({
  children,
  type = 'note',
}: {
  children: React.ReactNode;
  type?: keyof typeof CALLOUT_VARIANTS;
}) {
  return (
    <CalloutWrapper>
      <Alert variant={CALLOUT_VARIANTS[type]}>{children}</Alert>
    </CalloutWrapper>
  );
}

const CalloutWrapper = styled('div')`
  margin-bottom: ${p => p.theme.space['2xl']};

  p {
    margin: 0;
    font-size: inherit;
  }
`;

/** Render `backticks` in a plain string as inline code. */
function withInlineCode(text: string): React.ReactNode {
  return text
    .split('`')
    .map((part, index) => (index % 2 === 1 ? <code key={index}>{part}</code> : part));
}

/**
 * A simple table for reference pages. Each row is an array of plain-string
 * cells, in the same order as `columns`. Wrap code in `backticks`.
 */
export function Table({
  columns,
  rows,
  widths,
}: {
  columns: string[];
  rows: string[][];
  widths?: Array<number | string>;
}) {
  return (
    <Container border="primary" radius="md" overflow="hidden" marginBottom="2xl">
      <ScrapsTable
        columns={columns.map((key, index) => ({
          key,
          resizable: false,
          width: widths?.[index] ?? 'auto',
        }))}
      >
        <ScrapsTable.Head>
          <HeadRow divider>
            {columns.map(column => (
              <HeadCell key={column}>
                <Text size="sm" variant="muted" bold>
                  {column}
                </Text>
              </HeadCell>
            ))}
          </HeadRow>
        </ScrapsTable.Head>
        <ScrapsTable.Body>
          {rows.map((row, rowIndex) => (
            <ScrapsTable.Row key={rowIndex} divider>
              {row.map((cell, cellIndex) => (
                <Cell key={cellIndex}>
                  <Text size="md" density="comfortable">
                    {withInlineCode(cell)}
                  </Text>
                </Cell>
              ))}
            </ScrapsTable.Row>
          ))}
        </ScrapsTable.Body>
      </ScrapsTable>
    </Container>
  );
}

const HeadRow = styled(ScrapsTable.Row)`
  background: ${p => p.theme.tokens.background.secondary};
  text-align: left;
`;

const HeadCell = styled(ScrapsTable.HeadCell)`
  padding: ${p => `${p.theme.space.md} ${p.theme.space.lg}`};
`;

const Cell = styled(ScrapsTable.Cell)`
  padding: ${p => `${p.theme.space.md} ${p.theme.space.lg}`};
  border-top: 1px solid ${p => p.theme.tokens.border.secondary};

  tr:first-of-type > & {
    border-top: none;
  }
`;

/**
 * The phases of a run, left to right, with what each one writes.
 */
export function PhaseFlow({
  phases,
}: {
  phases: Array<{command: string; description: string; title: string; writes: string}>;
}) {
  return (
    <FlowGrid steps={phases.length}>
      {phases.map((phase, index) => (
        <Fragment key={phase.title}>
          {index > 0 && (
            <FlowArrow aria-hidden>
              <Text variant="muted" size="lg">
                →
              </Text>
            </FlowArrow>
          )}
          <Container background="secondary" border="primary" radius="md" padding="lg">
            <Stack gap="md">
              <Text bold size="lg">
                {phase.title}
              </Text>
              <Text monospace size="sm" variant="accent">
                {phase.command}
              </Text>
              <Text size="sm" variant="muted" density="comfortable">
                {phase.description}
              </Text>
            </Stack>
          </Container>
        </Fragment>
      ))}
    </FlowGrid>
  );
}

// Cards share the width equally, with a narrow column for each arrow.
const FlowGrid = styled('div')<{steps: number}>`
  display: grid;
  grid-template-columns: ${p => Array.from({length: p.steps}, () => '1fr').join(' auto ')};
  gap: ${p => p.theme.space.md};
  margin-bottom: ${p => p.theme.space['2xl']};

  @media (max-width: ${p => p.theme.breakpoints.sm}) {
    grid-template-columns: 1fr;
  }
`;

const FlowArrow = styled('div')`
  display: flex;
  align-items: center;
  justify-content: center;

  @media (max-width: ${p => p.theme.breakpoints.sm}) {
    transform: rotate(90deg);
  }
`;

export const List = styled('ul')`
  padding-left: ${p => p.theme.space['2xl']};
  font-size: ${p => p.theme.font.size.lg};
  line-height: 1.6;

  li + li {
    margin-top: ${p => p.theme.space.sm};
  }

  li > p {
    margin: 0;
  }
`;

export const OrderedList = List.withComponent('ol');
