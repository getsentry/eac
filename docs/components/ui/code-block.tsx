'use client';

import Prism from 'prismjs';
import 'prismjs/components/prism-bash';
import 'prismjs/components/prism-json';
import 'prismjs/components/prism-python';
import 'prismjs/components/prism-yaml';

import {CopyButton} from '@/components/ui/copy-button';
import {ExternalLink} from '@/components/ui/link';
import {cn} from '@/lib/utils';

interface CodeBlockProps {
  children: string;
  /** A Prism language. Unknown languages render as plain text. */
  language?: string;
  /** Heads the block, like the file or command the code is. */
  filename?: string;
  /** Where the file lives on GitHub, linked from the header. */
  sourceUrl?: string;
  className?: string;
}

/**
 * Syntax-highlighted code with a copy button, colored by the Scraps syntax
 * tokens (see `app/globals.css`). From sentry-evals' `components/ui/code-block.tsx`.
 */
export function CodeBlock({children, language, filename, sourceUrl, className}: CodeBlockProps) {
  const grammar = language ? Prism.languages[language] : undefined;
  const hasHeader = filename !== undefined || sourceUrl !== undefined;

  return (
    <div
      data-slot="code-block"
      className={cn(
        'relative min-w-0 overflow-hidden rounded-md border border-border bg-muted',
        className
      )}
    >
      {hasHeader && (
        <div className="flex items-center gap-4 border-b border-border py-1.5 pr-10 pl-4 font-mono text-xs text-muted-foreground">
          <span className="min-w-0 truncate">{filename}</span>
          {sourceUrl && (
            <ExternalLink href={sourceUrl} className="ml-auto shrink-0 font-sans">
              View on GitHub
            </ExternalLink>
          )}
        </div>
      )}
      <CopyButton
        text={children}
        variant="ghost"
        size="icon-xs"
        aria-label="Copy snippet"
        className={cn('absolute right-2', hasHeader ? 'top-1' : 'top-2')}
      />
      <pre className="overflow-x-auto px-4 py-2 font-mono text-xs leading-5 whitespace-pre text-(--scraps-syntax-base)">
        {grammar && language ? (
          <code dangerouslySetInnerHTML={{__html: Prism.highlight(children, grammar, language)}} />
        ) : (
          <code>{children}</code>
        )}
      </pre>
    </div>
  );
}
