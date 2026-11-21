import json

from eac import AgentTrace, Judge, LLMMetrics, Score

from agent import client, usage_of
from evals.triage.credentials.openrouter import OpenRouterKey
from traces import load_conversation

# TODO: Better judge
JUDGE_MODEL = "openai/gpt-6-luna"


class TriageLLMJudge(Judge):
    """Has a model review the investigation. It reads the agent trace (conversation history) the agent.py saved, so it works online too."""

    name = "triage_llm_judge"
    credentials = [OpenRouterKey()]

    PROMPT = """\
You review a triage agent's investigation of an alert about an online shop. Grade \
its final answer: is the root cause backed by what its tools returned, and would \
the fix solve the problem without breaking anything else? When no issue explains \
the alert, the right answer says so.
Reply with JSON: {"score": <a number from 0 to 1>, "explanation": "<one sentence>"}"""

    def get_agent_trace(self, run):
        conversation = load_conversation(run.conversation_id)
        if conversation is None:
            return None
        return AgentTrace(trace=conversation["messages"], metrics=LLMMetrics(**conversation["usage"]))

    async def judge(self, case, *, seeds, agent_trace=None):
        if agent_trace is None:
            return None
        async with client() as openrouter:
            result = await openrouter.chat.send_async(
                model=self.args.get("model", JUDGE_MODEL),
                messages=[
                    {"role": "system", "content": self.PROMPT},
                    {"role": "user", "content": json.dumps(agent_trace)},
                ],
                response_format={"type": "json_object"},
                temperature=0,
            )
        grade = json.loads(result.choices[0].message.content)
        return Score(
            name=self.name,
            score=float(grade["score"]),
            explanation=grade.get("explanation"),
            llm_judge_metrics=LLMMetrics(**usage_of(result)),
        )
