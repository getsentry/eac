"""A complete eval in one file, with no network calls and no API keys.

The system under test is `assistant()` at the bottom. Swap that for your own
call and this becomes a real eval. The dataset.yml next to this file points
at the runners, the cases and the online judge below.
"""

from __future__ import annotations

from typing import Any

from eac import Case, Handle, Judge, OfflineRunner, OnlineRunner, Score, Seed, Window, stable_hash


class FakeProject(Seed):
    """Stands in for a fixture you would really create, like a Sentry project."""

    name = "fake_project"

    def __init__(self, slug: str = "demo"):
        super().__init__()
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
    async def run_case(self, case: Case, *, seeds: dict[str, Handle], conversation_id: str) -> dict[str, Any]:
        reply, tools = assistant(case.input["query"], seeds["fake_project"])
        return {"response": reply, "tool_calls": tools}


class Mentions(Judge):
    """The fraction of the given words the reply mentions."""

    name = "mentions"

    def __init__(self, *words: str):
        self.words = words

    def judge(self, case: Case, *, seeds: dict[str, Handle], agent_trace: Any = None) -> Score:
        reply = (case.output.get("response") or "").lower()
        missing = [word for word in self.words if word.lower() not in reply]
        return Score(
            name=self.name,
            score=1 - len(missing) / len(self.words),
            explanation=f"missing: {', '.join(missing)}" if missing else None,
        )


class CalledTool(Judge):
    """Passes if the assistant called the given tool."""

    name = "called_tool"

    def __init__(self, tool: str):
        self.tool = tool

    def judge(self, case: Case, *, seeds: dict[str, Handle], agent_trace: Any = None) -> Score:
        called = case.output.get("tool_calls") or []
        ok = self.tool in called
        return Score(
            name=self.name,
            score=1.0 if ok else 0.0,
            explanation=None if ok else f"{self.tool} was not called; called {called}",
            metadata={"expected": self.tool, "called": called},
        )


class Replied(Judge):
    """The online judge. Production runs have no expected output, so it checks
    the reply alone."""

    name = "replied"

    def judge(self, case: Case, *, seeds: dict[str, Handle], agent_trace: Any = None) -> Score:
        ok = bool(case.output.get("response"))
        return Score(name=self.name, score=1.0 if ok else 0.0, explanation=None if ok else "empty reply")


class ProdChats(OnlineRunner):
    """A real online runner would query your production traces. This one
    returns fixed runs so the example works offline."""

    def collect_cases(self, window: Window) -> list[Case]:
        print(f"collecting chats from {window.since:%Y-%m-%d %H:%M} to {window.until:%H:%M}")
        replies = [
            "Your DSN is https://abc123@o0.ingest.sentry.io/demo",
            "You're in the demo project.",
            "",  # a bad one, to show up in the aggregate
        ]
        return [
            Case(name=f"trace-{i}", input={"query": "..."}, output={"response": reply})
            for i, reply in enumerate(replies[: window.limit])
        ]


CASES = [
    Case(
        name="get_dsn",
        input={"query": "What's my DSN?"},
        seeds=[FakeProject()],
        judges=[CalledTool("get_dsn"), Mentions("DSN", "ingest.sentry.io")],
        splits=["smoke"],
    ),
    Case(
        name="project_slug",
        input={"query": "Which project am I in?"},
        seeds=[FakeProject()],
        judges=[Mentions("demo")],
        splits=["smoke"],
    ),
    Case(
        name="refuses_unknown",
        input={"query": "What is the airspeed velocity of an unladen swallow?"},
        seeds=[FakeProject()],
        judges=[Mentions("don't know")],
    ),
]


def assistant(query: str, project: dict[str, Any]) -> tuple[str, list[str]]:
    """Pretend LLM. Replace with a real call to your product."""
    lowered = query.lower()
    if "dsn" in lowered:
        return f"Your DSN is {project['dsn']}", ["get_dsn"]
    if "project" in lowered:
        return f"You're in the {project['slug']} project.", ["get_project"]
    return "I don't know.", []
