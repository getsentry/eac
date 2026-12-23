"""A simple triage agent for the shop in app/. Given an alert, it finds the
Sentry issue behind it and works out the root cause, with tools to search
Sentry and read the shop's code.

Every run's ATIF document is saved to .runs/ (see runs.py).

    uv run --env-file .env python agent.py "Checkout is failing since shop@1.4.0"
"""

import json
import os
import sys
import time
import uuid
from datetime import UTC, datetime
from pathlib import Path

from atif.v2 import (
    Action,
    AgentMetadata,
    AtifTrajectoriesDocument,
    ContentPart,
    DocumentMeta,
    ErrorInfo,
    ModelMetadata,
    Step,
    StepMetrics,
    ToolDefinition,
    Trajectory,
    TrajectoryWithSteps,
)
from openrouter import OpenRouter
from openrouter.utils import BackoffStrategy, RetryConfig

from sentry_cli import ORG, PROJECT, cli
from runs import save_run

DEFAULT_MODEL = "openai/gpt-6-luna"

# Stops an agent that keeps calling tools.
MAX_TURNS = 10

ROOT = Path(__file__).parent

SYSTEM_PROMPT = """\
You triage production errors in an online shop, whose code is in app/. Given an \
alert, find the Sentry issue behind it and work out its root cause, reading the code \
when the stack trace isn't enough. Sentry's search matches error messages rather than \
symptoms, so start from all of a release's issues. If no issue explains the alert, say so.

Reply with JSON: {"issue": "<the issue's short ID, or null>", "function": "<the name \
of the function your fix changes, or null>", "root_cause": "<a sentence or two>", \
"fix": "<the change to make>"}"""


def triage(alert, *, model=DEFAULT_MODEL):
    """Investigate `alert` and return the agent's answer and the run's ATIF
    document, saving both."""
    conversation_id = str(uuid.uuid4())
    log(conversation_id, f"{model}: {alert}")

    messages = [
        {"role": "system", "content": SYSTEM_PROMPT},
        {"role": "user", "content": alert},
    ]
    # The run's ATIF trajectory: the alert, then a step for each model call
    # with the tools it called and what they returned.
    started_at = now()
    steps = [Step(step_id=1, source="user", start_time=started_at, content=[ContentPart(type="text", text=alert)])]

    with client() as openrouter:
        for _ in range(MAX_TURNS):
            step = Step(step_id=len(steps) + 1, source="agent", start_time=now())
            steps.append(step)
            start = time.monotonic()
            result = openrouter.chat.send(
                model=model,
                messages=messages,
                tools=TOOLS,
                response_format={"type": "json_object"},
                temperature=0,
            )
            message = result.choices[0].message
            messages.append(message.model_dump(exclude_none=True))
            if message.content:
                step.content.append(ContentPart(type="text", text=message.content))
            step.metrics = StepMetrics(
                input_tokens=result.usage.prompt_tokens,
                output_tokens=result.usage.completion_tokens,
                cost_usd=result.usage.cost or 0.0,
                duration_ms=(time.monotonic() - start) * 1000,
            )

            # No tool calls means the model has given its answer.
            if not message.tool_calls:
                step.stop_reason = "completed"
                step.end_time = now()
                break

            step.stop_reason = "tools"
            for call in message.tool_calls:
                started = now()
                arguments, output, error = run_tool(call, conversation_id)
                messages.append({"role": "tool", "tool_call_id": call.id, "content": output})
                # Where in the reply the model called it.
                step.content.append(ContentPart(type="action", action_id=call.id))
                step.actions.append(
                    Action(
                        action_id=call.id,
                        name=call.function.name,
                        arguments=arguments if isinstance(arguments, dict) else None,
                        output=[ContentPart(type="text", text=output)],
                        errored=True if error else None,
                        error=ErrorInfo(message=error) if error else None,
                        start_time=started,
                        end_time=now(),
                    )
                )
            step.end_time = now()

    if message.tool_calls:
        log(conversation_id, f"gave up after {MAX_TURNS} turns")

    answer = json.loads(message.content or "{}")
    model_calls = [s for s in steps if s.source == "agent"]
    cost = sum(s.metrics.cost_usd for s in model_calls)
    log(
        conversation_id,
        f"answer: {answer.get('issue')} in {answer.get('function')} "
        f"({len(model_calls)} model calls, ${cost:.4f})",
    )

    agent = AgentMetadata(
        name="triage",
        version="1.0",
        model=ModelMetadata(name=model),
        system_instructions=SYSTEM_PROMPT,
        # The tools, as MCP describes them.
        tools=[
            ToolDefinition(
                name=t["function"]["name"],
                description=t["function"]["description"],
                input_schema=t["function"]["parameters"],
            )
            for t in TOOLS
        ],
    )
    trajectory = Trajectory(
        agent=agent,
        status="max_steps" if message.tool_calls else "completed",
        start_time=started_at,
        end_time=now(),
    )
    atif = AtifTrajectoriesDocument(
        meta=DocumentMeta(document_type="trajectories"),
        trajectories=[
            TrajectoryWithSteps(session_id=conversation_id, trajectory_id=conversation_id, trajectory=trajectory, steps=steps),
        ],
    )
    save_run(
        {
            "conversation_id": conversation_id,
            "started_at": started_at,
            "alert": alert,
            "answer": answer,
            "atif": atif.model_dump(mode="json", exclude_none=True),
        }
    )
    return answer, atif


def now():
    return datetime.now(UTC).isoformat()


def run_tool(call, conversation_id):
    """Run a tool the model called, and return its arguments, its output and
    the error if it failed. An error goes back to the model as the output, so
    it can try something else."""
    name = call.function.name
    log(conversation_id, f"{name} {call.function.arguments}")
    arguments = error = None
    try:
        arguments = json.loads(call.function.arguments)
        output = FUNCTIONS[name](**arguments)
    except Exception as e:
        output = error = f"{type(e).__name__}: {e}"
        log(conversation_id, f"  failed: {output}")
    return arguments, json.dumps(output), error


# Tools


def search_issues(query):
    fields = "shortId,title,culprit,count"
    issues = cli("issue", "list", PROJECT, "--query", f"is:unresolved {query}", "--fields", fields)
    return issues["data"]


def get_issue(id):
    event = cli("issue", "view", f"{ORG}/{id}")["event"]

    exception = None
    for entry in event["entries"]:
        if entry["type"] == "exception":
            exception = entry
            break
    if exception is None:
        return "This issue's latest event has no error."

    # With chained errors, the last one is the error that was raised.
    error = exception["data"]["values"][-1]

    stack_trace = []
    for frame in error["stacktrace"]["frames"]:
        source = dict(frame["context"]).get(frame["lineNo"], "").strip()
        stack_trace.append(f"{frame['filename']}:{frame['lineNo']} in {frame['function']}: {source}")

    return {"error": f"{error['type']}: {error['value']}", "stack_trace": stack_trace}


def read_file(path):
    file = (ROOT / path).resolve()
    if not file.is_relative_to(ROOT / "app"):
        return "Only the shop's code, in app/, can be read."
    return file.read_text()


# What runs when the model calls a tool, by name.
FUNCTIONS = {
    "search_issues": search_issues,
    "get_issue": get_issue,
    "read_file": read_file,
}

# What the model is told about each tool.
TOOLS = [
    {
        "type": "function",
        "function": {
            "name": "search_issues",
            "description": "Search the shop's unresolved Sentry issues.",
            "parameters": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "Sentry search syntax, like release:shop@1.0.0"},
                },
                "required": ["query"],
            },
        },
    },
    {
        "type": "function",
        "function": {
            "name": "get_issue",
            "description": "An issue's latest error and its stack trace.",
            "parameters": {
                "type": "object",
                "properties": {
                    "id": {"type": "string", "description": "The issue's short ID"},
                },
                "required": ["id"],
            },
        },
    },
    {
        "type": "function",
        "function": {
            "name": "read_file",
            "description": "Read one of the shop's files.",
            "parameters": {
                "type": "object",
                "properties": {
                    "path": {"type": "string", "description": "Like app/app.py"},
                },
                "required": ["path"],
            },
        },
    },
]


# Helpers


def client():
    """An OpenRouter client that gives up on a failing provider after 20
    seconds. The SDK's default is to keep retrying for an hour."""
    return OpenRouter(
        api_key=os.environ["OPENROUTER_API_KEY"],
        timeout_ms=60_000,
        retry_config=RetryConfig("backoff", BackoffStrategy(500, 5_000, 2, 20_000), retry_connection_errors=True),
    )


def usage_of(result):
    """What one model call used, in the shape of eac's LLMMetrics."""
    return {
        "input_tokens": result.usage.prompt_tokens,
        "output_tokens": result.usage.completion_tokens,
        "total_tokens": result.usage.total_tokens,
        "cost_usd": result.usage.cost or 0.0,
        "llm_calls": 1,
    }


def log(conversation_id, message):
    """Print what the agent is doing, which eac shows as the run's logs. Cases
    run at the same time, so each line starts with its conversation."""
    print(f"[{conversation_id[-6:]}] {message}", flush=True)


if __name__ == "__main__":
    answer, _ = triage(" ".join(sys.argv[1:]))
    print(json.dumps(answer, indent=2))
