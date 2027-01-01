'use client';

import {Children, createContext, Fragment, isValidElement, use} from 'react';
import {
  IconAlertOctagon,
  IconAlertTriangle,
  IconArrowRight,
  IconBulb,
  IconInfoCircle,
} from '@tabler/icons-react';

import {Alert, AlertDescription} from '@/components/ui/alert';
import {Card, CardContent, CardDescription, CardHeader, CardTitle} from '@/components/ui/card';
import {CodeBlock} from '@/components/ui/code-block';
import {ExternalLink, Link} from '@/components/ui/link';
import {cn} from '@/lib/utils';

import {CopyPageButton} from './copyPageButton';
import {useLanguage} from './languageContext';
import {getLanguage, type Language, languageForFence} from './languages';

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

export function H1({children}: {children?: React.ReactNode}) {
  return (
    <div className="flex flex-wrap items-start justify-between gap-x-4 gap-y-2">
      <h1 className="scroll-m-20 text-4xl font-extrabold tracking-tight text-balance">
        {children}
      </h1>
      <CopyPageButton />
    </div>
  );
}

// Gives section headings an id, so shared links can jump to them. Styles from
// shadcn's typography (https://ui.shadcn.com/docs/typography).
function makeHeading(Tag: 'h2' | 'h3' | 'h4', className: string) {
  return function MdxHeading({children}: {children?: React.ReactNode}) {
    const id = slugify(textOf(children));
    return (
      <Tag id={id} className={cn('group scroll-m-20 font-semibold tracking-tight', className)}>
        {children}
        <a
          href={`#${id}`}
          aria-label="Link to this section"
          className="ml-2 text-muted-foreground no-underline opacity-0 transition-opacity group-hover:opacity-100 after:content-['#'] focus-visible:opacity-100"
        />
      </Tag>
    );
  };
}

export const H2 = makeHeading('h2', 'mt-10 border-b pb-2 text-3xl first:mt-0');
export const H3 = makeHeading('h3', 'mt-8 text-2xl');
export const H4 = makeHeading('h4', 'mt-6 text-xl');

export function Anchor({href = '', children}: React.AnchorHTMLAttributes<HTMLAnchorElement>) {
  if (/^https?:\/\//.test(href)) {
    return <ExternalLink href={href}>{children}</ExternalLink>;
  }
  return <Link href={href}>{children}</Link>;
}

// Set by <CodeFile> for the fenced code block inside it.
const CodeFileContext = createContext<{filename?: string; source?: string}>({});

const REPO_URL = 'https://github.com/getsentry/eac/blob/main';

/**
 * MDX renders fenced code as <pre><code className="language-x">...</code></pre>.
 * Pull the language and source out of that and hand them to CodeBlock.
 */
export function Pre({children}: {children?: React.ReactNode}) {
  const {filename, source: sourcePath} = use(CodeFileContext);
  const code = Children.toArray(children).find(child => isValidElement(child));
  if (!isValidElement<{children?: React.ReactNode; className?: string}>(code)) {
    return <pre>{children}</pre>;
  }
  const language = code.props.className?.replace(/^language-/, '');
  // Fences end with a newline, which would otherwise render as an empty last line.
  const source = textOf(code.props.children).replace(/\n$/, '');
  return (
    <CodeBlock
      filename={filename}
      sourceUrl={sourcePath ? `${REPO_URL}/${sourcePath}` : undefined}
      language={language === 'text' ? undefined : language}
      className="mb-6 last:mb-0"
    >
      {source}
    </CodeBlock>
  );
}

/**
 * A code block from a string, for code that fills in values a fence can't,
 * like the release version:
 *
 *   <Code language="sh">{`EAC_VERSION=${process.env.EAC_VERSION}`}</Code>
 */
export function Code({children, language}: {children: string; language?: string}) {
  return (
    <CodeBlock language={language} className="mb-6 last:mb-0">
      {children}
    </CodeBlock>
  );
}

/**
 * Wrap a fenced code block to show a filename above it, and with `source`, a
 * link to the file in the repo:
 *
 *   <CodeFile filename="evals/triage/fixture.py" source="examples/sentry-assistant-python/evals/triage/fixture.py">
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
      <p className="mb-3 text-sm text-muted-foreground">
        {`There's no ${language.label} example for this yet`}
        {fallbackLanguage ? `, so here's the ${fallbackLanguage.label} one.` : '.'}
      </p>
      <ForceShowContext value>{fallback}</ForceShowContext>
    </Fragment>
  );
}

const CALLOUTS = {
  note: {icon: IconInfoCircle, variant: 'default'},
  tip: {icon: IconBulb, variant: 'default'},
  warning: {icon: IconAlertTriangle, variant: 'default'},
  danger: {icon: IconAlertOctagon, variant: 'destructive'},
} as const;

export function Callout({
  children,
  type = 'note',
}: {
  children: React.ReactNode;
  type?: keyof typeof CALLOUTS;
}) {
  const {icon: Icon, variant} = CALLOUTS[type];
  return (
    <Alert variant={variant} className="mb-6 last:mb-0">
      <Icon />
      <AlertDescription>{children}</AlertDescription>
    </Alert>
  );
}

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
    <div className="mb-6 w-full overflow-x-auto last:mb-0">
      <table className="w-full text-sm">
        {widths && (
          <colgroup>
            {columns.map((column, index) => (
              <col key={column} style={{width: widths[index]}} />
            ))}
          </colgroup>
        )}
        <thead>
          <tr className="m-0 border-t p-0">
            {columns.map(column => (
              <th key={column} className="border px-4 py-2 text-left font-bold">
                {column}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row, rowIndex) => (
            <tr key={rowIndex} className="m-0 border-t p-0 even:bg-muted">
              {row.map((cell, cellIndex) => (
                <td key={cellIndex} className="border px-4 py-2 text-left align-top">
                  {withInlineCode(cell)}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

/**
 * The phases of a run, left to right, with what each one writes.
 */
export function PhaseFlow({
  phases,
}: {
  phases: Array<{command: string; description: string; title: string; writes: string}>;
}) {
  return (
    <div
      // Cards share the width equally, with a narrow column for each arrow.
      className="mb-6 grid grid-cols-1 gap-3 last:mb-0 sm:grid-cols-(--flow-columns)"
      style={
        {
          '--flow-columns': phases.map(() => 'minmax(0, 1fr)').join(' auto '),
        } as React.CSSProperties
      }
    >
      {phases.map((phase, index) => (
        <Fragment key={phase.title}>
          {index > 0 && (
            <div aria-hidden className="flex items-center justify-center text-muted-foreground">
              <IconArrowRight className="size-4 rotate-90 sm:rotate-0" />
            </div>
          )}
          <Card size="sm">
            <CardHeader>
              <CardTitle>{phase.title}</CardTitle>
              <CardDescription className="font-mono text-xs text-link">
                {phase.command}
              </CardDescription>
            </CardHeader>
            <CardContent className="text-muted-foreground">{phase.description}</CardContent>
          </Card>
        </Fragment>
      ))}
    </div>
  );
}

export function List(props: React.ComponentProps<'ul'>) {
  return <ul className="ml-6 list-disc [&>li]:mt-2 [&>li>p]:m-0" {...props} />;
}

export function OrderedList(props: React.ComponentProps<'ol'>) {
  return <ol className="ml-6 list-decimal [&>li]:mt-2 [&>li>p]:m-0" {...props} />;
}
