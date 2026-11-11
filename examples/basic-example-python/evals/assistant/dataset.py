"""A complete eval in one file, with no network calls and no API keys.

The system under test is `assistant()` at the bottom. Swap that for your own
call and this becomes a real eval. The dataset.yml next to this file points
at the runners, the cases and the online judge below.
"""

from __future__ import annotations

from datetime import datetime
from typing import Any

from eac import Case, Context, OfflineRunner, OnlineRunner, Record, Seed, judges, stable_hash
from eac.common.judges.regex_judge import Regex


class FakeProject(Seed):
    """Stands in for a fixture you would really create, like a Sentry project."""

    name = "fake_project"

    def __init__(self, slug: str = "demo"):
        self.slug = slug

    def key(self) -> str:
        # Cases asking for the same key share one setup.
        return stable_hash({"seed": self.name, "slug": self.slug})

    def setup(self) -> dict[str, Any]:
        print(f"creating project {self.slug}")
        return {
            "project_id": 42,
            "slug": self.slug,
            "dsn": f"https://abc123@o0.ingest.sentry.io/{self.slug}",
        }

    def cleanup(self, handle: dict[str, Any]) -> None:
        print(f"deleting project {handle['slug']}")


class AssistantRunner(OfflineRunner):
    async def execute(self, case: Case, ctx: Context) -> dict[str, Any]:
        project = ctx.seed("fake_project")
        reply, tools = assistant(case.input["query"], project)
        return {"response": reply, "tool_calls": tools}


class CalledTool(judges.Judge):
    """A custom judge. Passes if the assistant called the given tool."""

    name = "called_tool"

    def __init__(self, tool: str):
        self.tool = tool

    def judge(
        self,
        *,
        case_output: dict[str, Any],
        case: Case,
        seed_results: dict[str, dict[str, Any]],
        agent_trace: Any = None,
    ) -> judges.Score:
        called = case_output.get("tool_calls") or []
        ok = self.tool in called
        return judges.Score(
            name=self.name,
            score=1.0 if ok else 0.0,
            explanation=None if ok else f"{self.tool} was not called; called {called}",
            metadata={"expected": self.tool, "called": called},
        )


class ProdChats(OnlineRunner):
    """A real online runner would query your production traces. This one
    returns fixed records so the example runs offline."""

    def fetch(self, since: datetime, until: datetime, limit: int) -> list[Record]:
        print(f"fetching chats from {since:%Y-%m-%d %H:%M} to {until:%H:%M}")
        replies = [
            "Your DSN is https://abc123@o0.ingest.sentry.io/demo",
            "You're in the demo project.",
            "",  # a bad one, to show up in the aggregate
        ]
        return [
            Record(id=f"trace-{i}", input={"query": "..."}, output={"response": reply})
            for i, reply in enumerate(replies[:limit])
        ]


def response(output: dict[str, Any] | None) -> str:
    return (output or {}).get("response") or ""


CASES = [
    Case(
        name="get_dsn",
        input={"query": "What's my DSN?"},
        seeds=[FakeProject()],
        judges=[
            CalledTool("get_dsn"),
            Regex([r"(?i)dsn", r"https://[^\s]+@[^\s]+/[^\s]+"], output_lambda=response),
        ],
        splits=["smoke"],
    ),
    Case(
        name="project_slug",
        input={"query": "Which project am I in?"},
        seeds=[FakeProject()],
        judges=[judges.Contains(["demo"])],
        splits=["smoke"],
    ),
    Case(
        name="refuses_unknown",
        input={"query": "What is the airspeed velocity of an unladen swallow?"},
        seeds=[FakeProject()],
        judges=[judges.Contains(["don't know"])],
    ),
]

# The online judge. Production records have no expected output, so it checks
# the reply alone.
ENDS_A_SENTENCE = judges.Contains(["."])


def assistant(query: str, project: dict[str, Any]) -> tuple[str, list[str]]:
    """Pretend LLM. Replace with a real call to your product."""
    lowered = query.lower()
    if "dsn" in lowered:
        return f"Your DSN is {project['dsn']}", ["get_dsn"]
    if "project" in lowered:
        return f"You're in the {project['slug']} project.", ["get_project"]
    return "I don't know.", []
