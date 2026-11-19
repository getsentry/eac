'use client';

import styled from '@emotion/styled';
import {IconArrow} from '@sentry/icons/arrow';
import {IconGithub} from '@sentry/icons/github';
import {LinkButton} from '@sentry/scraps/button';
import {InlineCode} from '@sentry/scraps/code';
import {CodeBlock} from '@sentry/scraps/codeBlock';
import {Flex, Stack} from '@sentry/scraps/layout';
import {Heading, Text} from '@sentry/scraps/text';

const REPO_URL = 'https://github.com/getsentry/eac';

const INSTALL = `git clone ${REPO_URL}.git && cd eac
make install                 # needs Rust 1.87+
pip install -e sdks/python   # needs Python 3.11+`;

const DATASET_YML = `name: chat
runtime: python
offline:
  runner: ./dataset.py:ChatRunner
  cases: ./dataset.py:CASES`;

const DATASET_PY = `from eac import Case, Judge, OfflineRunner, Score


def reply(query: str) -> str:
    return "hello there"  # call your AI agent here


class ChatRunner(OfflineRunner):
    def run_case(self, case, *, seeds, conversation_id):
        return {"response": reply(case.input["query"])}


class Greets(Judge):
    name = "greets"

    def judge(self, case, *, seeds, agent_trace=None):
        has_greeting = "hello" in case.output.get("response", "")
        return Score(
            name=self.name,
            score=1.0 if has_greeting else 0.0,
            feedback=f"Expected 'hello' in response, got '{case.output.get('response', '')}'" if not has_greeting else None,
        )


CASES = [
  Case(name="greets", input={"query": "hi"}, judges=[Greets()]),
  Case(name="greets", input={"query": "bye"}, judges=[Greets()]),
]`;

const RUN = 'eac offline run --dataset chat';

export function Landing() {
  return (
    <Wrapper>
      <Hero>
        <Stack gap="xl" align="center">
          <HeroTitle as="h1" size="4xl">
            Evals-as-Code (eac)
          </HeroTitle>
          <Text as="p" size="lg" align="center">
            Write evals just like the code they test. Run them with one command.
          </Text>
          <Flex gap="md" wrap="wrap" justify="center">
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
          </Flex>
        </Stack>
      </Hero>

      <Section aria-labelledby="get-started">
        <Heading as="h2" size="2xl" id="get-started">
          Get started
        </Heading>

        <Steps>
          <Step number={1} title="Install">
            <CodeBlock language="bash">{INSTALL}</CodeBlock>
          </Step>
          <Step
            number={2}
            title="Write an eval"
            description={
              <>
                Add a <InlineCode>dataset.yml</InlineCode> and the code it points to, anywhere
                in your repo.
              </>
            }
          >
            <Stack gap="md">
              <CodeBlock filename="evals/chat/dataset.yml" language="yaml">
                {DATASET_YML}
              </CodeBlock>
              <CodeBlock filename="evals/chat/dataset.py" language="python">
                {DATASET_PY}
              </CodeBlock>
            </Stack>
          </Step>
          <Step
            number={3}
            title="Run it"
            description={
              <>
                Results are saved to <InlineCode>.eac/runs/</InlineCode>.
              </>
            }
          >
            <CodeBlock language="bash">{RUN}</CodeBlock>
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
  max-width: 960px;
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
  padding: 112px 0 72px;
  text-align: center;

  p {
    margin: 0;
  }

  @media (max-width: ${p => p.theme.breakpoints.sm}) {
    padding: 64px 0 40px;
  }
`;

const HeroTitle = styled(Heading)`
  font-size: clamp(2.5rem, 7vw, 4rem);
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
