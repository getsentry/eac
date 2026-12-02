import json

from eac import AgentTrajectory, Case, Judge, LLMMetrics, Score

from agent import client, usage_of
from evals.triage.credentials.openrouter import OpenRouterKey

JUDGE_MODEL = "openai/gpt-6-luna"


class TriageLLMJudge(Judge):
    """A separate model judges the triage. It reads the agent's trajectory, its model calls and tool results, so it works for offline and online evaluation."""

    name = "triage_llm_judge"
    credentials = [OpenRouterKey()]

    PROMPT = """\
You review a triage agent's investigation of an alert about an online shop. Answer \
two questions about its final answer, each with true or false:

- grounded: Is the root cause backed by what the agent's tools returned, rather than \
guessed? When no issue explains the alert, the right answer says so instead of \
picking one anyway.
- fix_works: Would the fix solve the problem without breaking anything else? When \
there's nothing to fix, the right answer doesn't change any code.

Reply with JSON: {"grounded": <true or false>, "fix_works": <true or false>, \
"explanation": "<one sentence>"}"""

    def judge(
        self,
        case: Case,
        *,
        agent_trajectory: AgentTrajectory,
    ) -> Score | None:
        with client() as openrouter:
            result = openrouter.chat.send(
                model=self.args.get("model", JUDGE_MODEL),
                messages=[
                    {"role": "system", "content": self.PROMPT},
                    {"role": "user", "content": json.dumps(agent_trajectory)},
                ],
                response_format={"type": "json_object"},
                temperature=0,
            )
        judge = json.loads(result.choices[0].message.content)

        # Anything but a JSON true, like a missing answer, counts as false.
        grounded = judge.get("grounded") is True
        fix_works = judge.get("fix_works") is True

        # Each check is worth half the score: 0, 0.5 or 1.
        score = (int(grounded) + int(fix_works)) / 2

        return Score(
            name=self.name,
            score=score,
            explanation=judge.get("explanation"),
            metadata={"grounded": grounded, "fix_works": fix_works},
            llm_judge_metrics=LLMMetrics(**usage_of(result)),
        )
