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

// From https://sentry.io/branding/
function SentryLogo({className}: {className?: string}) {
  return (
    <svg viewBox="0 0 30.682 27" fill="currentColor" aria-hidden className={className}>
      <path d="M17.6034 1.36866C17.3509 0.951093 16.9941 0.605636 16.5679 0.365826C16.1417 0.126017 15.6605 0 15.1711 0C14.6815 0 14.2003 0.126017 13.7741 0.365826C13.3479 0.605636 12.9913 0.951093 12.7386 1.36866L8.73718 8.19429C11.7941 9.71429 14.3986 12.0043 16.2921 14.8368C18.1856 17.6691 19.3023 20.9457 19.5311 24.3408H16.7216C16.4932 21.4306 15.5056 18.6301 13.8567 16.2167C12.2078 13.8032 9.95466 11.8604 7.32036 10.5806L3.61696 16.958C5.09792 17.6195 6.38807 18.6412 7.36884 19.9292C8.34973 21.2171 8.98963 22.7301 9.22982 24.3287H2.77777C2.70125 24.3234 2.62729 24.299 2.56253 24.2582C2.49779 24.2171 2.4443 24.1608 2.40689 24.0941C2.36948 24.0273 2.34933 23.9525 2.34826 23.8761C2.34718 23.7997 2.36523 23.7243 2.40074 23.6565L4.18858 20.6282C3.58286 20.1249 2.8906 19.735 2.14533 19.4775L0.375743 22.5058C0.191513 22.8205 0.0719262 23.1685 0.0238999 23.5296C-0.0241263 23.8908 0.000387371 24.2578 0.0960011 24.6094C0.191626 24.9611 0.356439 25.2903 0.580887 25.5779C0.805336 25.8655 1.08493 26.1059 1.40344 26.285C1.8231 26.5204 2.2961 26.6456 2.77777 26.6484H11.6136C11.7777 24.6316 11.416 22.6068 10.5637 20.7701C9.71143 18.9334 8.39732 17.347 6.74874 16.1646L8.15342 13.7421C10.234 15.1653 11.9061 17.1042 13.0044 19.3676C14.1029 21.6309 14.5898 24.1404 14.417 26.6484H21.9027C22.0771 22.8492 21.2472 19.0709 19.496 15.6912C17.7449 12.3115 15.1338 9.44863 11.9237 7.3888L14.7636 2.54362C14.8268 2.43803 14.9294 2.3616 15.049 2.33097C15.1686 2.30035 15.2955 2.31801 15.4021 2.3801C15.7244 2.55573 27.7406 23.4384 27.9656 23.6807C28.0053 23.7515 28.0254 23.8315 28.0241 23.9125C28.0227 23.9935 27.9999 24.0728 27.9579 24.1423C27.916 24.2117 27.8563 24.2689 27.7851 24.308C27.7138 24.3471 27.6335 24.3668 27.5521 24.3652H24.6575C24.694 25.1362 24.694 25.9054 24.6575 26.6726H27.5643C27.9334 26.6751 28.2992 26.6045 28.6408 26.4651C28.9823 26.3257 29.2927 26.1202 29.5541 25.8606C29.8154 25.6009 30.0223 25.2922 30.163 24.9524C30.3038 24.6124 30.3753 24.2482 30.3737 23.8806C30.3741 23.3951 30.2439 22.9182 29.9966 22.4997L17.6034 1.36866Z" />
    </svg>
  );
}

function InlineCode({children}: {children: React.ReactNode}) {
  return (
    <code className="relative rounded bg-muted px-[0.3rem] py-[0.2rem] font-mono text-sm font-semibold">
      {children}
    </code>
  );
}

// eac's colors (core/src/report/mod.rs), for the outputs below.
const [B, D, R, G, X] = ['1', '2', '31', '32', '0'].map(c => `\x1b[${c}m`);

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
      description: 'eac sets up fixtures, runs each case, judges the output and prints the results.',
      result: (
        <>
          It prints the run at the top of this page: <InlineCode>greets_judge</InlineCode> passes{' '}
          <InlineCode>greeting</InlineCode> and fails <InlineCode>goodbye</InlineCode>.
        </>
      ),
    },
    command: 'eac offline run chat',
    output: `
${B}DISCOVER${X}
  chat                     2/2 cases  evals/chat/dataset.yml

${B}SETUP${X}
  ${D}no fixtures${X}

${B}EXECUTE${X}
  ${D}chat/greeting ran in 0.84s${X}
  ${D}chat/goodbye ran in 0.61s${X}

${B}JUDGE${X}
  ${D}chat/greeting judged${X}
  ${D}chat/goodbye judged${X}

${B}RESULTS${X}
  +------------------+-------+------------+----------+
  | Case             | Score | Conclusion | Duration |
  +==================+=======+============+==========+
  | chat/greeting    |       |            | 0.84s    |
  |   └ greets_judge | 1     | ${G}passed${X}     |          |
  | chat/goodbye     |       |            | 0.61s    |
  |   └ greets_judge | 0     | ${R}failed${X}     |          |
  +------------------+-------+------------+----------+

  ${B}Failures${X}
    ${D}chat/goodbye › greets_judge: no greeting in 'Goodbye! Take care.'${X}

  ${B}2 cases${X}`,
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

  ${B}3 cases${X}`,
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

    def judge(self, case: Case, atif: AtifTrajectoriesDocument) -> Score | None:
        response = case.output.get("response", "")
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
    return [  # query your production runs here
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
                output={"response": c["response"]},
                conversation_id=c["id"],
            )
            # The agent's run in ATIF, e.g. loaded with atif.load_trajectories()
            # from where your agent saves its runs. This one is a single reply.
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

    def judge(self, case: Case, atif: AtifTrajectoriesDocument) -> Score | None:
        response = case.output.get("response", "")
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
          <div className="flex justify-center lg:justify-start">
            <div className="inline-flex items-center gap-2.5 rounded-full border border-primary/30 bg-primary/10 py-1.5 pr-4 pl-2 text-sm">
              <span className="flex size-7 items-center justify-center rounded-full bg-primary text-primary-foreground">
                <SentryLogo className="h-3.5 w-auto" />
              </span>
              <span className="font-medium">
                Sentry uses eac to run thousands of evals every week.
              </span>
            </div>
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
              Judges, fixtures, online evals and the full CLI reference.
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
