'use client';

import {Fragment, useEffect, useMemo, useRef, useState} from 'react';

import {cn} from '@/lib/utils';

export function Terminal({command, output}: {command: string; output: string}) {
  const lines = useMemo(() => output.split('\n'), [output]);
  // The characters of the command typed, then the lines of output printed.
  const [step, setStep] = useState(0);
  const total = command.length + lines.length;
  const done = step >= total;
  const body = useRef<HTMLPreElement>(null);

  useEffect(() => {
    if (done) {
      return undefined;
    }
    const reduceMotion = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
    const timeout = setTimeout(
      () => setStep(reduceMotion ? total : step + 1),
      reduceMotion ? 0 : delayBefore(step, command, lines)
    );
    return () => clearTimeout(timeout);
  }, [command, done, lines, step, total]);

  useEffect(() => {
    body.current?.scrollTo({top: body.current.scrollHeight});
  }, [step]);

  return (
    // Terminals are dark, whichever theme the page is in: `data-color-scheme`
    // switches the Scraps tokens, `dark` shadcn's `dark:` variants.
    <figure
      data-color-scheme="dark"
      className="dark m-0 overflow-hidden rounded-xl border bg-background text-foreground shadow-2xl"
    >
      <div className="grid grid-cols-[1fr_auto_1fr] items-center border-b bg-card px-3 py-2.5">
        <div aria-hidden className="flex gap-2">
          <span className="size-3 rounded-full bg-[#ff5f57]" />
          <span className="size-3 rounded-full bg-[#febc2e]" />
          <span className="size-3 rounded-full bg-[#28c840]" />
        </div>
        <figcaption className="font-mono text-xs text-muted-foreground">~/my-app</figcaption>
      </div>
      {/* A fixed height, so the page doesn't move as it prints: it scrolls instead. */}
      <pre
        ref={body}
        className="m-0 h-[calc(22lh+2.5rem)] overflow-auto p-5 font-mono text-[13px] leading-normal [scrollbar-color:var(--border)_transparent] [scrollbar-width:thin]"
      >
        <code>
          <span aria-hidden className="text-(--scraps-content-accent) select-none">
            ${' '}
          </span>
          <span className="text-(--scraps-content-headings)">{command.slice(0, step)}</span>
          {lines.slice(0, Math.max(0, step - command.length)).map((line, i) => (
            <Fragment key={i}>
              {'\n'}
              {colored(line)}
            </Fragment>
          ))}
          {step > command.length && '\n'}
          {done && (
            <span aria-hidden className="text-(--scraps-content-accent) select-none">
              ${' '}
            </span>
          )}
          {/* Solid while it types or prints, blinking while it waits. */}
          <span
            aria-hidden
            className={cn(
              'inline-block h-[1.2em] w-[0.6em] bg-muted-foreground align-text-bottom',
              (step === 0 || done) && 'animate-blink motion-reduce:animate-none'
            )}
          />
        </code>
      </pre>
    </figure>
  );
}

/** How long to wait before taking `step`, in milliseconds. */
function delayBefore(step: number, command: string, lines: string[]): number {
  if (step === 0) {
    return 800;
  }
  // A keystroke, at an uneven pace.
  if (step < command.length) {
    return 30 + Math.random() * 70;
  }
  // Enter.
  if (step === command.length) {
    return 500;
  }
  // A blank line starts the next phase; the rest of a phase follows quickly.
  return lines[step - command.length] ? 40 : 300;
}

/** A line, with each `ESC[<code>m…ESC[0m` span colored. */
function colored(line: string) {
  // Alternates text, a span's code, the span's text, text, ...
  const parts = line.split(/\x1b\[(\d+)m(.*?)\x1b\[0m/);
  return parts.map((part, i) => {
    if (i % 3 === 0) {
      return part;
    }
    if (i % 3 === 2) {
      return (
        <span key={i} className={COLORS[Number(parts[i - 1])]}>
          {part}
        </span>
      );
    }
    return null;
  });
}

const COLORS: Record<number, string> = {
  1: 'font-medium text-(--scraps-content-headings)',
  2: 'text-muted-foreground',
  31: 'text-destructive',
  32: 'text-success',
  33: 'text-warning',
};
