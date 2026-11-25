'use client';

import {Fragment, useEffect, useMemo, useRef, useState} from 'react';
import {ThemeProvider} from '@emotion/react';
import styled from '@emotion/styled';

import {THEMES} from './themeContext';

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
    // Terminals are dark, whichever theme the page is in.
    <ThemeProvider theme={THEMES.dark}>
      <Window>
        <TitleBar>
          <Lights aria-hidden>
            <span />
            <span />
            <span />
          </Lights>
          <Title>~/my-app</Title>
        </TitleBar>
        <Body ref={body}>
          <code>
            <Prompt aria-hidden>$ </Prompt>
            <Command>{command.slice(0, step)}</Command>
            {lines.slice(0, Math.max(0, step - command.length)).map((line, i) => (
              <Fragment key={i}>
                {'\n'}
                {colored(line)}
              </Fragment>
            ))}
            {step > command.length && '\n'}
            {done && <Prompt aria-hidden>$ </Prompt>}
            {/* Solid while it types or prints, blinking while it waits. */}
            <Cursor aria-hidden blink={step === 0 || done} />
          </code>
        </Body>
      </Window>
    </ThemeProvider>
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
        <Ansi key={i} code={Number(parts[i - 1])}>
          {part}
        </Ansi>
      );
    }
    return null;
  });
}

const COLORS = {1: 'headings', 2: 'secondary', 31: 'danger', 32: 'success', 33: 'warning'} as const;

const Ansi = styled('span')<{code: number}>`
  color: ${p => p.theme.tokens.content[COLORS[p.code as keyof typeof COLORS]]};
  font-weight: ${p => (p.code === 1 ? p.theme.font.weight.mono.medium : 'inherit')};
`;

const Window = styled('figure')`
  margin: 0;
  overflow: hidden;
  border: 1px solid ${p => p.theme.tokens.border.primary};
  border-radius: ${p => p.theme.radius.lg};
  background: ${p => p.theme.tokens.background.tertiary};
  color: ${p => p.theme.tokens.content.primary};
  box-shadow:
    0 1px 2px rgb(0 0 0 / 0.12),
    0 16px 40px -12px rgb(0 0 0 / 0.45);
`;

const TitleBar = styled('div')`
  display: grid;
  grid-template-columns: 1fr auto 1fr;
  align-items: center;
  padding: ${p => p.theme.space.md};
  border-bottom: 1px solid ${p => p.theme.tokens.border.primary};
  background: ${p => p.theme.tokens.background.secondary};
`;

const Lights = styled('div')`
  display: flex;
  gap: 8px;

  span {
    width: 12px;
    height: 12px;
    border-radius: 50%;
    background: #ff5f57;
  }
  span:nth-of-type(2) {
    background: #febc2e;
  }
  span:nth-of-type(3) {
    background: #28c840;
  }
`;

const Title = styled('figcaption')`
  color: ${p => p.theme.tokens.content.secondary};
  font-family: ${p => p.theme.font.family.mono};
  font-size: ${p => p.theme.font.size.sm};
`;

// A fixed height, so the page doesn't move as it prints: it scrolls instead.
const Body = styled('pre')`
  height: calc(22lh + 2 * ${p => p.theme.space.xl});
  margin: 0;
  padding: ${p => p.theme.space.xl};
  overflow: auto;
  font-size: 13px;
  line-height: 1.5;
  scrollbar-width: thin;
  scrollbar-color: ${p => p.theme.tokens.border.primary} transparent;
`;

const Prompt = styled('span')`
  color: ${p => p.theme.tokens.content.accent};
  user-select: none;
`;

const Command = styled('span')`
  color: ${p => p.theme.tokens.content.headings};
`;

const Cursor = styled('span')<{blink: boolean}>`
  display: inline-block;
  width: 0.6em;
  height: 1.2em;
  vertical-align: text-bottom;
  background: ${p => p.theme.tokens.content.secondary};
  animation: ${p => (p.blink ? 'blink 1.1s steps(1) infinite' : 'none')};

  @keyframes blink {
    50% {
      opacity: 0;
    }
  }

  @media (prefers-reduced-motion: reduce) {
    animation: none;
  }
`;
