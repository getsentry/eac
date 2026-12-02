# eac Python SDK

Write evals in Python and run them with the [`eac` CLI](https://eac.sentry.dev).
[`examples/sentry-assistant-python`](https://github.com/getsentry/eac/tree/main/examples/sentry-assistant-python)
uses most of what's below on a small, real agent.

> **Early release:** eac is used internally at Sentry. There may be breaking changes in the future.

## Install

The SDK needs Python 3.11 or newer. Install it into the environment your evals
run in:

```sh
pip install eac-sdk
# or
uv add eac-sdk
```

It installs as `eac-sdk` and imports as `eac`.

eac runs your code with the first Python it finds, in this order:
`$EAC_PYTHON`, `runtimes.python.command` in `eac.yml`, the active virtualenv,
the nearest `.venv`, `uv run python` if the project has a `uv.lock`, and
`python3`.

## Project layout

```
eac.yml                  optional: marks the project root, and holds what datasets share
evals/
  chat/
    dataset.yml          the dataset: its name, and the code it runs
    dataset.py           that code: runner, cases, judges, seeds
```

The project root is the nearest folder with an `eac.yml`, or else the git
repository's root. eac finds every `dataset.yml` under it. Run `eac` from the
root or below it, or point it at the root with `-C dir`.

## eac.yml

Most projects don't need one. Every key is optional:

```yaml
artifacts: .eac                    # where runs and the seed cache go
exclude: [legacy_evals]            # folders not searched for dataset.yml; each must exist

runtimes:
  python:
    command: [uv, run, python]     # the interpreter to use
    env: {PYTHONPATH: src}         # extra environment for your code
```

Your code also gets the variables in a `.env` in the project root, unless the
real environment already sets them.

## dataset.yml

```yaml
name: chat                         # lowercase letters, digits and _
metadata: {team: chat}             # optional: recorded in its results
runtime: python

offline:                           # run your system on your cases
  runner: ./dataset.py:ChatRunner
  cases: ./dataset.py:CASES

online:                            # judge what production already did
  runner: ./dataset.py:ProdChats
  judges:
    - {name: polite, path: ./judges.py:Polite}
```

A dataset needs at least one of `offline` and `online`. References to code are
`./file.py:name`, relative to the `dataset.yml`, or `module.path:name`. A
runner or judge reference can name a class, which eac builds with no
arguments, or an instance you've configured.

The `offline` section can also have `comparisons`: named sets of arms that run
the cases with different `--args`, for `eac offline compare <name>`.

## Cases

```python
from eac import Case

CASES = [
    Case(
        name="greets",
        input={"query": "hi"},
        expected_output={"response": "hello"},
        judges=[Matches()],             # see Judges below
        splits=["smoke"],               # pick with --split smoke
    ),
]
```

- `name` must be unique in the dataset. `--case` picks by it.
- `input` and `expected_output` are dicts that your runner and judges read.
- `run_results` and `conversation_id` are what the system produced. eac sets
  them to what the runner returned before judging, and an online runner sets
  them on the cases it collects.
- `seed_results` maps each of the case's seed names to what its `setup()`
  returned. eac sets it before running and judging. It's empty online.
- `enabled=False` leaves a case out unless it's picked by name or split.
- `seeds` lists the fixtures the case needs. See [Seeds](#seeds).
- `cache=False` sets the case's seeds up fresh and tears them down after the
  run, for cases that change their fixtures.

To keep cases in data files, `from_jsonl("cases/*.jsonl", judges=[...])` reads
one case per line, `{"name", "input", "expected_output", "splits"}`, from
files relative to the calling file.

## Offline runner

The runner calls your system on one case, and returns its results and the
agent's trajectory. Scoring is left to the judges.

```python
from eac import AgentTrajectory, Case, OfflineRunner, from_otel

class ChatRunner(OfflineRunner):

    def run_case(
        self,
        case: Case,
        *,
        conversation_id: str,
    ) -> tuple[dict[str, Any], AgentTrajectory]:
        model = self.args.get("model", "small")
        reply = my_chatbot(case.input["query"], model=model, tag=conversation_id)
        spans = fetch_spans(conversation_id)   # e.g. from Sentry
        return {"response": reply}, from_otel(spans, agent_name="chatbot", agent_version="1.0")
```

- Read what the case's seeds set up from `case.seed_results`.
- Tag your agent's run with `conversation_id`.
- `self.args` is the run's `--args`, as a plain dict. eac doesn't check them,
  so check any you rely on yourself. Each distinct set of args gets its own
  copy of the runner, as in a comparison's arms.

Return plain JSON data. eac writes the run results and trajectory to disk and
the judge phase reads them back, maybe in another process.

## Agent trajectories

Every case has an agent trajectory: the agent's run, with its messages, tool
calls, what they returned, and its LLM usage. The runner returns it with the
case's results, and every judge gets it as `agent_trajectory`.

It's an `AgentTrajectory`, in
[Harbor's Agent Trajectory Interchange Format, ATIF-v1.8](https://github.com/harbor-framework/harbor/blob/main/rfcs/0001-trajectory-format.md):

```python
{
    "schema_version": "ATIF-v1.8",
    "agent": {"name": "chatbot", "version": "1.0", "model_name": "gpt-6"},
    "steps": [
        {"step_id": 1, "source": "user", "message": "What's broken?"},
        {
            "step_id": 2,
            "source": "agent",
            "message": "",
            "tool_calls": [{"tool_call_id": "c1", "function_name": "search_issues", "arguments": {"query": "is:unresolved"}}],
            "observation": {"results": [{"source_call_id": "c1", "content": "SHOP-1: KeyError in checkout"}]},
            "metrics": {"prompt_tokens": 1200, "completion_tokens": 40, "cost_usd": 0.004},
        },
        {"step_id": 3, "source": "agent", "message": "Checkout raises a KeyError.", "metrics": {"prompt_tokens": 1300, "completion_tokens": 12}},
    ],
}
```

- Build it as the agent runs, as the [example](../../examples/sentry-assistant-python)
  does, or from its traces. `from_otel(spans, agent_name=..., agent_version=...)`
  builds one from the attributes of the run's
  [OpenTelemetry GenAI spans](https://github.com/open-telemetry/semantic-conventions-genai/tree/v0.1.0),
  like the ones Sentry records: one agent step per model call, with its
  reply, tool calls, results and token usage. OpenTelemetry records no cost,
  so its steps have none.
- Spans sent to a tracing service may take a moment to arrive, so a runner
  that fetches them should retry until they do. Raise if there's no
  trajectory, which errors the case.
- eac checks the trajectory is ATIF and says where it isn't. Fields of your
  own go in the `extra` objects ATIF has at every level, and eac keeps any
  others too.
- It's saved with the run's output, so judging again reads it from there.
- The case's `llm_metrics` come from the trajectory's agent steps and its
  subagents': tokens, cost, model calls (`llm_call_count`, 1 by default) and
  tool calls. `reasoning_tokens` and `cache_creation_input_tokens` are read
  from a step's `metrics.extra`. `final_metrics` totals win over the steps'.
  ATIF doesn't record how long model calls took.

## Judges

A judge scores one case's output from 0 to 1. Judges are your own code: subclass
`Judge` and read `case.run_results`.

```python
from eac import AgentTrajectory, Case, Judge, Score

class Matches(Judge):
    name = "matches"                       # what its scores are called

    def judge(
        self,
        case: Case,
        *,
        agent_trajectory: AgentTrajectory,
    ) -> Score | None:
        expected = case.expected_output.get("response")
        if expected is None:
            return None                    # doesn't apply, e.g. online
        if case.run_results.get("response") == expected:
            return Score.passed(self.name)
        return Score.failed(self.name, "wrong reply")

class CalledTool(Judge):
    name = "called_tool"

    def __init__(self, tool: str):
        self.tool = tool

    def judge(
        self,
        case: Case,
        *,
        agent_trajectory: AgentTrajectory,
    ) -> Score | None:
        called = [call["function_name"] for step in agent_trajectory["steps"] for call in step.get("tool_calls", [])]
        return Score(name=self.name, score=1.0 if self.tool in called else 0.0)
```

- `agent_trajectory` is the case's [agent trajectory](#agent-trajectories),
  from the runner.
- Return `None` when the judge doesn't apply to the case.
- A score of `None` is recorded but doesn't count toward pass or fail.

A case passes when every score is 1 and fails when any is lower. It's skipped
when it has no scores, which counts as neither, and errors when the runner or a
judge raised. A case whose runner raised isn't judged. A judge that raises
gets its error in place of a score.

For settings that change per run, like a rubric, pass
`--judge-args '{"called_tool": {...}}'`, keyed by the judge's name. The judge
gets its entry as `self.args`, a plain dict, or `{}` without one. eac doesn't
check them, so check any you rely on yourself. eac does reject a name that no
judge in the run has.

## Seeds

A seed sets up a fixture a case needs, like a project or a user, and tears it
down after.

```python
from eac import Seed, stable_hash

class Project(Seed):
    name = "project"                       # how runners and judges look it up

    def __init__(self, slug: str = "demo"):
        self.slug = slug

    def key(self) -> str:
        return stable_hash({"seed": self.name, "slug": self.slug})

    def setup(self) -> dict[str, Any]:
        project = create_project(self.slug)
        return {"id": project.id, "slug": self.slug}

    def cleanup(self, seed_results: dict[str, Any]) -> None:
        delete_project(seed_results["id"])
```

- `setup()` returns the seed's results: plain JSON, like ids and URLs, never
  live clients.
- `key()` decides sharing. Cases whose seeds have the same key share one
  setup. The default hashes the seed's module source, so editing the seed
  sets it up again. Override it when instances differ, as above.
- Seeds are cached between runs until their key changes. `eac offline prune`
  tears down the ones no case uses anymore. Set `cacheable = False` on a seed
  that can never be reused.

### Sharing seeds between machines

eac caches seeds on the machine that set them up. To share them, like across
CI jobs, give the seed a cache of its own:

```python
class SharedSeed(Seed):
    """A base for seeds that machines share through a bucket."""

    def load_cached(self, key: str) -> dict[str, Any] | None:
        return bucket.get(f"seeds/{self.name}/{key}")   # the seed's results, or None

    def save_cached(self, key: str, seed_results: dict[str, Any]) -> None:
        bucket.put(f"seeds/{self.name}/{key}", seed_results)

    def delete_cached(self, key: str) -> None:
        bucket.delete(f"seeds/{self.name}/{key}")
```

- For a cached seed its local cache doesn't have, eac calls `load_cached()`
  first, and uses the results it returns instead of setting the seed up.
  Otherwise it sets it up and calls `save_cached()` with its results. Either
  failing only warns.
- Before tearing a cached seed down, eac calls `delete_cached()` with the key
  it was set up with, which isn't `key()` once the seed has changed. If it
  raises, the seed isn't torn down.
- Seeds that aren't cached, with `cacheable = False` or `Case(cache=False)`,
  never use them.
- `eac offline prune` tears down the seeds in the local cache. Fixtures that
  only other machines set up are yours to clean up, e.g. by listing them.

## Online runner

An online runner collects what your system already did in production, as
cases with their outputs, so the online judges can score them. Nothing is
re-run.

```python
from eac import AgentTrajectory, Case, OnlineRunner, Window, from_otel

class ProdChats(OnlineRunner):

    def collect_cases(self, window: Window) -> Iterator[tuple[Case, AgentTrajectory]]:
        for row in query_traces(window.since, window.until, window.limit):
            case = Case(
                name=row.id,
                input={"query": row.query},
                run_results={"response": row.reply},
                conversation_id=row.trace_id,
            )
            yield case, from_otel(row.spans, agent_name="chatbot", agent_version="1.0")
```

`collect_cases` returns at most `window.limit` runs from
`[window.since, window.until)`, each a case and its
[agent trajectory](#agent-trajectories). As offline, `self.args` is the run's
`--args`.

With `--sample-rate 0.1`, keep the tenth of runs `window.samples()` picks
by a stable id:

```python
rows = [row for row in query_traces(window.since, window.until) if window.samples(row.trace_id)]
```

Online judges are named in each `dataset.yml` and picked with
`--judge <name>`. `eac online run --judge <name>` collects cases and
judges them in one go, or `eac online execute` saves them in a run for
`eac online judge --run <id> --judge <name>` to score later. Production runs
have no `expected_output`, so judges that compare against it should return
`None`. Online runs report each judge's mean score and never fail.

## Storing results

eac doesn't send results anywhere. To store or upload a run, have a script of
your own read its directory, `.eac/runs/<id>/`, after the judge phase. Every
command that judges prints the run's id to stdout, even when cases fail.

## Credentials

A credential is something your code needs set up before it can run, like a
token in `.env` or a CLI login. Before each phase, eac checks the credentials
that phase needs, so a missing token stops the run before anything is set up
instead of halfway through.

```python
from eac import Credential

class GitHub(Credential):
    name = "github"                        # shown in status lines and prompts

    def __init__(self, repo: str):
        self.repo = repo

    def is_authenticated(self, env: Mapping[str, str]) -> bool:
        token = env.get("GITHUB_TOKEN", "")
        url = f"https://api.github.com/repos/{self.repo}"
        return bool(token) and httpx.get(url, headers={"Authorization": f"Bearer {token}"}).is_success

    def authenticate(self) -> dict[str, str]:
        subprocess.run(["gh", "auth", "login"], check=True)
        token = subprocess.run(
            ["gh", "auth", "token"],
            capture_output=True,
            text=True,
        ).stdout.strip()
        return {"GITHUB_TOKEN": token}     # saved for later commands
```

Declare credentials on whatever needs them:

- A seed's `credentials`, e.g. `self.credentials = (GitHub(self.repo),)` in
  `__init__`. eac checks them before seeding and tearing down. Include what
  its shared cache needs.
- A runner's `credentials`. eac checks them before executing. Include what
  fetching trajectories needs.
- A judge's `credentials`, checked before judging.

Build clients when they're first used, not in `__init__`, since eac checks
credentials after building your seeds and judges.

Every distinct credential is checked once, and credentials with the same class
and arguments are the same. On a terminal, eac offers to log in to the ones that
aren't set up. `authenticate()` runs on the terminal, so it can prompt or run
a login command. Once the credential checks out, eac saves the variables it
returned in `.eac/credentials/saved.json`, never your `.env`, and later
commands use them ahead of `.env` and your shell. If `authenticate()` raises,
eac shows the error, so say what to do by hand in it. A credential without
`authenticate()` can only be set up by hand, so eac doesn't offer to log in.
CI, where `$CI` is set, skips the checks.

eac rebuilds credentials in other processes from their class and
arguments, so build them with plain values like strings.

## Running

```sh
eac list                        # the datasets and cases eac found
eac offline run                 # seed, execute and judge, then print the results
eac offline judge --run latest  # judge the last run again, without re-running it
eac online run --judge polite --since 24h
eac --help                      # every command and flag
```

Narrow a run with `--dataset`, `--case` and `--split`, and pass runner args
with `--args '{"model": "big"}'`. Each run is saved under `.eac/runs/<id>/`.
eac exits with `0` when no case failed or errored, `1` when any did, and `2`
when eac itself failed.

Runner, judge, seed and credential methods are plain `def`s. To call async
code from one, use `asyncio.run()`. Each call starts a new event loop, so
create async clients inside it rather than keeping them on `self`. eac runs
cases in parallel with `concurrency`, which starts more workers, so your code
handles one case at a time.

[`core/README.md`](https://github.com/getsentry/eac/blob/main/core/README.md) is the CLI's full reference.
