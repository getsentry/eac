'use client';

import {useState} from 'react';
import NextLink from 'next/link';
import {IconArrowRight, IconBrandGithub} from '@tabler/icons-react';

import {Button} from '@/components/ui/button';
import {Card, CardContent, CardDescription, CardHeader, CardTitle} from '@/components/ui/card';
import {CodeBlock} from '@/components/ui/code-block';
import {Tabs, TabsList, TabsTrigger} from '@/components/ui/tabs';

import {LanguageSelect, useLanguage} from './languageContext';
import type {LanguageId} from './languages';
import {Terminal} from './terminal';

const REPO_URL = 'https://github.com/getsentry/eac';

const INSTALL_CLI = 'curl -fsSL https://eac.sentry.dev/install | bash';

function InlineCode({children}: {children: React.ReactNode}) {
  return (
    <code className="relative rounded bg-muted px-[0.3rem] py-[0.2rem] font-mono text-sm font-semibold">
      {children}
    </code>
  );
}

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
          <InlineCode>offline</InlineCode> section: the runner that calls your system, and the cases
          to run it on.
        </>
      ),
    },
    run: {
      description: 'eac seeds fixtures, runs each case, judges the output and prints the results.',
      result: (
        <>
          It prints the run at the top of this page: <InlineCode>greeting</InlineCode> passes,{' '}
          <InlineCode>goodbye</InlineCode> fails.
        </>
      ),
    },
    command: 'eac offline run chat',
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
    summary: 'Online evals judge what your AI system already did in production. Nothing is re-run.',
    write: {
      title: 'Collect production runs',
      description: (
        <>
          Add a <InlineCode>dataset.yml</InlineCode> with an <InlineCode>online</InlineCode>{' '}
          section: the runner that collects what your system did in production, and the judges that
          score it.
        </>
      ),
    },
    run: {
      description:
        'eac collects the last day of production runs, judges each one and prints the average scores. Online runs never fail.',
      result: (
        <>
          It prints the run at the top of this page: <InlineCode>greets_judge</InlineCode> averages
          0.667, as one of the three conversations doesn&apos;t greet.
        </>
      ),
    },
    command: 'eac online run chat --judge greets_judge --since 24h',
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
    install: `# needs Python 3.12+
pip install eac-sdk`,
    file: 'dataset.py',
    offline: {
      datasetYml: `name: chat
runtime: python
offline:
  runner: ./dataset.py:ChatRunner
  cases: ./dataset.py:CASES`,
      code: `from typing import Any

from atif.v2 import (
    AgentMetadata,
    AtifTrajectoriesDocument,
    ContentPart,
    DocumentMeta,
    Step,
    StepMetrics,
    Trajectory,
    TrajectoryWithSteps,
)
from eac import Case, Judge, OfflineRunner, Score
from openai import OpenAI


class ChatRunner(OfflineRunner):

    def run_case(self, case: Case) -> tuple[dict[str, Any], AtifTrajectoriesDocument]:
        response = OpenAI().responses.create(
            model="gpt-6-luna",
            instructions="You're a friendly assistant. Reply in one short sentence.",
            input=case.input["query"],
        )
        # The agent's run in ATIF, with the model call's usage.
        step = Step(
            step_id=1,
            source="agent",
            content=[ContentPart(type="text", text=response.output_text)],
            metrics=StepMetrics(input_tokens=response.usage.input_tokens, output_tokens=response.usage.output_tokens),
        )
        trajectory = Trajectory(agent=AgentMetadata(name="chat"))
        return {"response": response.output_text}, AtifTrajectoriesDocument(
            meta=DocumentMeta(document_type="trajectories"),
            trajectories=[TrajectoryWithSteps(trajectory_id=response.id, trajectory=trajectory, steps=[step])],
        )


class GreetsJudge(Judge):
    name = "greets_judge"

    def judge(self, case: Case, agent_trace: AtifTrajectoriesDocument) -> Score | None:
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

from atif.v2 import AgentMetadata, AtifTrajectoriesDocument, ContentPart, DocumentMeta, Step, Trajectory, TrajectoryWithSteps
from eac import Case, Judge, OnlineRunner, Score, Window


def recent_conversations(since: datetime, until: datetime) -> list[dict[str, Any]]:
    return [  # query your production logs or traces here
        {"id": "conv-1", "query": "hi", "response": "hello there"},
        {"id": "conv-2", "query": "hey", "response": "hello!"},
        {"id": "conv-3", "query": "bye", "response": "see you later"},
    ]


class ChatRunner(OnlineRunner):

    def collect_cases(self, window: Window) -> Iterator[tuple[Case, AtifTrajectoriesDocument]]:
        for c in recent_conversations(window.since, window.until)[: window.limit]:
            if not window.samples(c["id"]):
                continue
            case = Case(
                name=c["id"],
                input={"query": c["query"]},
                run_results={"response": c["response"]},
                conversation_id=c["id"],
            )
            # The agent's run in ATIF, e.g. loaded with atif.load_trajectories()
            # from where your agent saves its traces. This one is a single reply.
            step = Step(step_id=1, source="agent", content=[ContentPart(type="text", text=c["response"])])
            trajectory = Trajectory(agent=AgentMetadata(name="chat"))
            yield case, AtifTrajectoriesDocument(
                meta=DocumentMeta(document_type="trajectories"),
                trajectories=[
                    TrajectoryWithSteps(session_id=c["id"], trajectory_id=c["id"], trajectory=trajectory, steps=[step]),
                ],
            )


class GreetsJudge(Judge):
    name = "greets_judge"

    def judge(self, case: Case, agent_trace: AtifTrajectoriesDocument) -> Score | None:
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
    <main className="mx-auto w-full max-w-[82.5rem] px-4 pb-16 sm:px-6 sm:pb-24">
      <section className="grid grid-cols-1 items-center gap-10 pt-14 pb-6 lg:grid-cols-[minmax(0,5fr)_minmax(0,7fr)] lg:gap-14 lg:pt-18">
        <div className="flex flex-col gap-6 text-center lg:text-left">
          <h1 className="text-4xl font-extrabold tracking-tight text-balance lg:text-5xl">
            Evals-as-Code (eac)
          </h1>
          <div className="flex flex-col gap-3">
            <p className="text-xl">
              eac is a command line tool & SDKs to write evals for AI systems.
            </p>
            <p className="text-lg text-muted-foreground">
              It handles fixtures, running and judging your AI system, all configurable through
              code.
            </p>
          </div>
          <div className="flex flex-wrap justify-center gap-3 lg:justify-start">
            <DocsButton />
            <Button
              variant="outline"
              size="lg"
              nativeButton={false}
              render={<a href={REPO_URL} target="_blank" rel="noreferrer noopener" />}
            >
              <IconBrandGithub data-icon="inline-start" />
              GitHub
            </Button>
          </div>
        </div>
        <div className="flex min-w-0 flex-col gap-3">
          <div className="flex justify-center lg:justify-start">
            <ModeToggle mode={mode} onChange={setMode} />
          </div>
          {/* Keyed, so switching plays the new run from the start. */}
          <Terminal key={mode} command={example.command} output={example.output} />
        </div>
      </section>

      <section aria-labelledby="get-started" className="py-12">
        <div className="flex flex-col gap-3">
          <div className="flex flex-wrap items-center justify-between gap-3">
            <h2 id="get-started" className="text-3xl font-semibold tracking-tight">
              Get started
            </h2>
            <div className="flex flex-wrap items-center gap-3">
              <LanguageSelect />
              <ModeToggle mode={mode} onChange={setMode} />
            </div>
          </div>
          <p className="leading-7 text-muted-foreground">{example.summary}</p>
        </div>

        <ol className="mt-10 flex flex-col gap-10">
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
            <CodeBlock filename="evals/chat/dataset.yml" language="yaml">
              {sdk[mode].datasetYml}
            </CodeBlock>
            <CodeBlock filename={`evals/chat/${sdk.file}`} language={language.fences[0]}>
              {sdk[mode].code}
            </CodeBlock>
          </Step>
          <Step number={4} title="Run it" description={example.run.description}>
            <CodeBlock language="bash">{example.command}</CodeBlock>
            <p className="leading-7 text-muted-foreground">{example.run.result}</p>
          </Step>
        </ol>
      </section>

      <section className="py-12">
        <Card className="items-center py-10 text-center">
          <CardHeader className="w-full">
            <CardTitle className="text-2xl font-semibold tracking-tight">Learn more</CardTitle>
            <CardDescription className="text-base">
              Judges, seeds, online evals and the full CLI reference.
            </CardDescription>
          </CardHeader>
          <CardContent>
            <DocsButton />
          </CardContent>
        </Card>
      </section>
    </main>
  );
}

function DocsButton() {
  return (
    <Button size="lg" nativeButton={false} render={<NextLink href="/introduction" />}>
      Read the docs
      <IconArrowRight data-icon="inline-end" />
    </Button>
  );
}

function ModeToggle({mode, onChange}: {mode: Mode; onChange: (mode: Mode) => void}) {
  return (
    <Tabs value={mode} onValueChange={value => onChange(value as Mode)}>
      <TabsList>
        <TabsTrigger value="offline">Offline evals</TabsTrigger>
        <TabsTrigger value="online">Online evals</TabsTrigger>
      </TabsList>
    </Tabs>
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
    <li className="flex items-start gap-5">
      <div
        aria-hidden
        className="flex size-8 shrink-0 items-center justify-center rounded-full border bg-muted text-sm font-medium"
      >
        {number}
      </div>
      <div className="flex min-w-0 flex-1 flex-col gap-3">
        <div className="flex flex-col gap-1">
          <h3 className="text-xl font-semibold tracking-tight">{title}</h3>
          {description && <p className="leading-7 text-muted-foreground">{description}</p>}
        </div>
        {children}
      </div>
    </li>
  );
}
