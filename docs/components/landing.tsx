'use client';

import {useState} from 'react';
import styled from '@emotion/styled';
import {IconArrow} from '@sentry/icons/arrow';
import {IconGithub} from '@sentry/icons/github';
import {LinkButton} from '@sentry/scraps/button';
import {InlineCode} from '@sentry/scraps/code';
import {CodeBlock} from '@sentry/scraps/codeBlock';
import {Flex, Stack} from '@sentry/scraps/layout';
import {SegmentedControl} from '@sentry/scraps/segmentedControl';
import {Heading, Text} from '@sentry/scraps/text';

import {LanguageSelect, useLanguage} from './languageContext';
import type {LanguageId} from './languages';
import {Terminal} from './terminal';

const REPO_URL = 'https://github.com/getsentry/eac';

const INSTALL_CLI = 'curl -fsSL https://eac.sentry.dev/install | bash';

// eac's colors (core/src/report/mod.rs), for the outputs below.
const [B, D, R, G, Y, X] = ['1', '2', '31', '32', '33', '0'].map(c => `\x1b[${c}m`);

const EXAMPLES = {
  offline: {
    summary: 'Offline evals run your AI system on cases you write, and judge what it does.',
    write: {
      title: 'Write an eval',
      description: (
        <>
          Add a <InlineCode>dataset.yml</InlineCode> anywhere in your repo, with an{' '}
          <InlineCode>offline</InlineCode> section: the runner that calls your system, and
          the cases to run it on.
        </>
      ),
    },
    run: {
      description:
        'eac seeds fixtures, runs each case, judges the output and prints the results.',
      result: (
        <>
          It prints the run at the top of this page: <InlineCode>greeting</InlineCode>{' '}
          passes, <InlineCode>goodbye</InlineCode> fails.
        </>
      ),
    },
    command: 'eac offline run --dataset chat',
    output: `
${B}DISCOVER${X}
  chat                     2/2 cases  evals/chat/dataset.yml

${B}SEED${X}
  ${D}no seeds${X}

${B}EXECUTE${X}
  ${D}chat/greeting ran in 0.84s${X}
  ${D}chat/goodbye ran in 0.61s${X}

${B}JUDGE${X}
  ${D}chat/greeting judged${X}
  ${D}chat/goodbye judged${X}

${B}RESULTS${X}
  +------------------+----------------+----------+
  | Case             | Status / score | Duration |
  +==================+================+==========+
  | chat/greeting    | ${G}PASSED        ${X} | 0.84s    |
  |   └ greets_judge | 1              |          |
  | chat/goodbye     | ${R}FAILED        ${X} | 0.61s    |
  |   └ greets_judge | 0              |          |
  +------------------+----------------+----------+

  ${B}Below 1${X}
    ${D}chat/goodbye › greets_judge: no greeting in 'Goodbye! Take care.'${X}

  ${B}2 cases${X}  ${G}1 passed${X}  ${R}1 failed${X}  ${Y}0 errored${X}`,
  },
  online: {
    summary:
      'Online evals judge what your AI system already did in production. Nothing is re-run.',
    write: {
      title: 'Collect production runs',
      description: (
        <>
          Add a <InlineCode>dataset.yml</InlineCode> with an <InlineCode>online</InlineCode>{' '}
          section: the runner that collects what your system did in production, and the
          judges that score it.
        </>
      ),
    },
    run: {
      description:
        'eac collects the last day of production runs, judges each one and prints the average scores. Online runs never fail.',
      result: (
        <>
          It prints the run at the top of this page: <InlineCode>greets_judge</InlineCode>{' '}
          averages 0.667, as one of the three conversations doesn&apos;t greet.
        </>
      ),
    },
    command: 'eac online run --judge greets_judge --since 24h',
    output: `
${B}EXECUTE${X}
  chat                     3 cases

${B}JUDGE${X}
  ${D}chat/conv-1 judged${X}
  ${D}chat/conv-2 judged${X}
  ${D}chat/conv-3 judged${X}

${B}RESULTS${X}
  +--------------+------------+-------+
  | Judge        | Mean score | Cases |
  +==============+============+=======+
  | greets_judge | 0.667      | 3     |
  +--------------+------------+-------+

  ${B}3 cases${X}  ${D}1 below 1 or errored${X}`,
  },
};

// What each SDK's steps show, for the language picked on the page (the same
// setting as the docs' sidebar).
const SDKS: Record<
  LanguageId,
  {
    install: string;
    file: string;
    offline: {datasetYml: string; code: string};
    online: {datasetYml: string; code: string};
  }
> = {
  python: {
    install: `# needs Python 3.11+
pip install eac-sdk`,
    file: 'dataset.py',
    offline: {
      datasetYml: `name: chat
runtime: python
offline:
  runner: ./dataset.py:ChatRunner
  cases: ./dataset.py:CASES`,
      code: `from typing import Any

from eac import AgentTrajectory, Case, Judge, OfflineRunner, Score
from openai import OpenAI


class ChatRunner(OfflineRunner):

    def run_case(
        self,
        case: Case,
        *,
        conversation_id: str,
    ) -> tuple[dict[str, Any], AgentTrajectory]:
        response = OpenAI().responses.create(
            model="gpt-6-luna",
            instructions="You're a friendly assistant. Reply in one short sentence.",
            input=case.input["query"],
        )
        # The agent's run as ATIF steps, with the model call's usage.
        return {"response": response.output_text}, {
            "schema_version": "ATIF-v1.8",
            "agent": {"name": "chat", "version": "1.0", "model_name": "gpt-6-luna"},
            "steps": [
                {"step_id": 1, "source": "user", "message": case.input["query"]},
                {
                    "step_id": 2,
                    "source": "agent",
                    "message": response.output_text,
                    "metrics": {
                        "prompt_tokens": response.usage.input_tokens,
                        "completion_tokens": response.usage.output_tokens,
                    },
                },
            ],
        }


class GreetsJudge(Judge):
    name = "greets_judge"

    def judge(
        self,
        case: Case,
        *,
        agent_trajectory: AgentTrajectory,
    ) -> Score | None:
        response = case.run_results.get("response", "")
        if response.lower().startswith(("hello", "hi", "hey")):
            return Score(name=self.name, score=1.0)

        return Score(
            name=self.name,
            score=0.0,
            explanation=f"no greeting in {response!r}",
        )


CASES = [
    Case(name="greeting", input={"query": "hi"}, judges=[GreetsJudge()]),
    Case(name="goodbye", input={"query": "bye"}, judges=[GreetsJudge()]),
]`,
    },
    online: {
      datasetYml: `name: chat
runtime: python
online:
  runner: ./dataset.py:ChatRunner
  judges:
    - name: greets_judge
      path: ./dataset.py:GreetsJudge`,
      code: `from datetime import datetime
from typing import Any, Iterator

from eac import AgentTrajectory, Case, Judge, OnlineRunner, Score, Window


def recent_conversations(since: datetime, until: datetime) -> list[dict[str, Any]]:
    return [  # query your production logs or traces here
        {"id": "conv-1", "query": "hi", "response": "hello there"},
        {"id": "conv-2", "query": "hey", "response": "hello!"},
        {"id": "conv-3", "query": "bye", "response": "see you later"},
    ]


class ChatRunner(OnlineRunner):

    def collect_cases(self, window: Window) -> Iterator[tuple[Case, AgentTrajectory]]:
        for c in recent_conversations(window.since, window.until)[: window.limit]:
            if not window.samples(c["id"]):
                continue
            case = Case(
                name=c["id"],
                input={"query": c["query"]},
                run_results={"response": c["response"]},
                conversation_id=c["id"],
            )
            # The agent's run, e.g. from_otel() on its spans. This one is
            # built from what went in and came out.
            yield case, {
                "schema_version": "ATIF-v1.8",
                "agent": {"name": "chat", "version": "1.0"},
                "steps": [
                    {"step_id": 1, "source": "user", "message": c["query"]},
                    {"step_id": 2, "source": "agent", "message": c["response"]},
                ],
            }


class GreetsJudge(Judge):
    name = "greets_judge"

    def judge(
        self,
        case: Case,
        *,
        agent_trajectory: AgentTrajectory,
    ) -> Score | None:
        response = case.run_results.get("response", "")
        if "hello" in response:
            return Score(name=self.name, score=1.0)

        return Score(
            name=self.name,
            score=0.0,
            explanation=f"no greeting in {response!r}",
        )`,
    },
  },
};

type Mode = keyof typeof EXAMPLES;

export function Landing() {
  const [mode, setMode] = useState<Mode>('offline');
  const {language} = useLanguage();
  const example = EXAMPLES[mode];
  const sdk = SDKS[language.id];

  return (
    <Wrapper>
      <Hero>
        <HeroCopy>
          <HeroTitle as="h1" size="4xl">
            Evals-as-Code (eac)
          </HeroTitle>
          <Stack gap="md">
            <Text as="p" size="xl">
              eac is a command line tool & SDKs to write evals for AI systems.
            </Text>
            <Text as="p" size="lg" variant="muted">
              It handles fixtures, running and judging your AI system, all configurable through code.
            </Text>
          </Stack>
          <HeroRow>
            <LinkButton
              to="/introduction"
              variant="primary"
              icon={<IconArrow direction="right" />}
            >
              Read the docs
            </LinkButton>
            <LinkButton href={REPO_URL} external icon={<IconGithub />}>
              GitHub
            </LinkButton>
          </HeroRow>
        </HeroCopy>
        <Stack gap="md" minWidth="0">
          <HeroRow>
            <ModeToggle mode={mode} onChange={setMode} />
          </HeroRow>
          {/* Keyed, so switching plays the new run from the start. */}
          <Terminal key={mode} command={example.command} output={example.output} />
        </Stack>
      </Hero>

      <Section aria-labelledby="get-started">
        <Stack gap="md">
          <Flex gap="md" wrap="wrap" align="center" justify="between">
            <Heading as="h2" size="2xl" id="get-started">
              Get started
            </Heading>
            <Flex gap="md" wrap="wrap" align="center">
              <LanguageSelect />
              <ModeToggle mode={mode} onChange={setMode} />
            </Flex>
          </Flex>
          <Text as="p" variant="muted" size="md" density="comfortable">
            {example.summary}
          </Text>
        </Stack>

        <Steps>
          <Step number={1} title="Install the CLI" description="On macOS or Linux.">
            <CodeBlock language="bash">{INSTALL_CLI}</CodeBlock>
          </Step>
          <Step
            number={2}
            title={`Install the ${language.label} SDK`}
            description="Into the environment your evals run in."
          >
            <CodeBlock language="bash">{sdk.install}</CodeBlock>
          </Step>
          <Step number={3} title={example.write.title} description={example.write.description}>
            <Stack gap="md">
              <CodeBlock filename="evals/chat/dataset.yml" language="yaml">
                {sdk[mode].datasetYml}
              </CodeBlock>
              <CodeBlock filename={`evals/chat/${sdk.file}`} language={language.fences[0]}>
                {sdk[mode].code}
              </CodeBlock>
            </Stack>
          </Step>
          <Step number={4} title="Run it" description={example.run.description}>
            <CodeBlock language="bash">{example.command}</CodeBlock>
            <Text variant="muted" size="md" density="comfortable">
              {example.run.result}
            </Text>
          </Step>
        </Steps>
      </Section>

      <Section>
        <CtaBand>
          <Stack gap="lg" align="center">
            <Heading as="h2" size="xl">
              Learn more
            </Heading>
            <Text variant="muted" size="md" align="center">
              Judges, seeds, online evals and the full CLI reference.
            </Text>
            <LinkButton
              to="/introduction"
              variant="primary"
              icon={<IconArrow direction="right" />}
            >
              Read the docs
            </LinkButton>
          </Stack>
        </CtaBand>
      </Section>
    </Wrapper>
  );
}

function ModeToggle({mode, onChange}: {mode: Mode; onChange: (mode: Mode) => void}) {
  return (
    <SegmentedControl value={mode} onChange={onChange} size="sm">
      <SegmentedControl.Item key="offline">Offline evals</SegmentedControl.Item>
      <SegmentedControl.Item key="online">Online evals</SegmentedControl.Item>
    </SegmentedControl>
  );
}

function Step({
  children,
  description,
  number,
  title,
}: {
  children: React.ReactNode;
  number: number;
  title: string;
  description?: React.ReactNode;
}) {
  return (
    <StepRow>
      <StepNumber aria-hidden>{number}</StepNumber>
      <Stack gap="md" flexGrow={1} minWidth="0">
        <Stack gap="xs">
          <Heading as="h3" size="lg">
            {title}
          </Heading>
          {description && (
            <Text variant="muted" size="md" density="comfortable">
              {description}
            </Text>
          )}
        </Stack>
        {children}
      </Stack>
    </StepRow>
  );
}

const Wrapper = styled('main')`
  max-width: 1320px;
  margin: 0 auto;
  padding: 0 ${p => p.theme.space['2xl']} 96px;

  a[role='button'] {
    text-decoration: none;
  }

  @media (max-width: ${p => p.theme.breakpoints.sm}) {
    padding: 0 ${p => p.theme.space.xl} 64px;
  }
`;

const Hero = styled('section')`
  display: grid;
  grid-template-columns: minmax(0, 5fr) minmax(0, 7fr);
  gap: 56px;
  align-items: center;
  padding: 72px 0 24px;

  p {
    margin: 0;
  }

  @media (max-width: ${p => p.theme.breakpoints.md}) {
    grid-template-columns: minmax(0, 1fr);
    gap: 40px;
    padding: 56px 0 24px;
  }
`;

const HeroCopy = styled('div')`
  display: flex;
  flex-direction: column;
  gap: ${p => p.theme.space.xl};

  @media (max-width: ${p => p.theme.breakpoints.md}) {
    text-align: center;
  }
`;

const HeroRow = styled('div')`
  display: flex;
  flex-wrap: wrap;
  gap: ${p => p.theme.space.md};

  @media (max-width: ${p => p.theme.breakpoints.md}) {
    justify-content: center;
  }
`;

const HeroTitle = styled(Heading)`
  font-size: clamp(2.5rem, 5vw, 3.5rem);
  line-height: 1.1;
  letter-spacing: -0.02em;
`;

const Section = styled('section')`
  padding: 48px 0;
`;

const Steps = styled('ol')`
  display: flex;
  flex-direction: column;
  gap: ${p => p.theme.space['3xl']};
  margin: ${p => p.theme.space['3xl']} 0 0;
  padding: 0;
  list-style: none;
`;

// Don't stretch the content to the row's height: a stretched (definite) height
// makes CodeBlock's \`height: 100%\` panels overflow under their filename header.
const StepRow = styled('li')`
  display: flex;
  align-items: flex-start;
  gap: ${p => p.theme.space.xl};
`;

const StepNumber = styled('div')`
  display: flex;
  flex-shrink: 0;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  border-radius: 50%;
  background: ${p => p.theme.tokens.background.transparent.accent.muted};
  color: ${p => p.theme.tokens.content.accent};
  font-weight: ${p => p.theme.font.weight.sans.medium};
`;

const CtaBand = styled('div')`
  padding: 40px ${p => p.theme.space['2xl']};
  border: 1px solid ${p => p.theme.tokens.border.primary};
  border-radius: ${p => p.theme.radius.lg};
  background: ${p => p.theme.tokens.background.secondary};

  p {
    margin: 0;
  }
`;
