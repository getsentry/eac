# eac Python SDK

Write evals in Python and run them with the [`eac` CLI](https://eac.sentry.dev).
[`examples/sentry-assistant-python`](https://github.com/getsentry/eac/tree/main/examples/sentry-assistant-python)
uses most of what's below on a small, real agent. For coding agents, the docs are
Markdown at [`eac.sentry.dev/llms.txt`](https://eac.sentry.dev/llms.txt).

> **Early release:** eac is used internally at Sentry. There may be breaking changes in the future.

## Install

The SDK needs Python 3.12 or newer. Install it into the environment your evals
run in:

```sh
pip install eac-sdk
# or
uv add eac-sdk
```

It installs as `eac-sdk` and imports as `eac`. It brings the
[`atif`](https://pypi.org/project/atif/) package, whose models runners
return and judges read.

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
    dataset.py           that code: runner, cases, judges, fixtures
```

The project root is the nearest folder with an `eac.yml`, or else the git
repository's root. eac finds every `dataset.yml` under it. Run `eac` from the
root or below it, or point it at the root with `-C dir`.

## eac.yml

Most projects don't need one. Every key is optional:

```yaml
artifacts: .eac                    # where runs and the fixture cache go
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
the cases with different `--args`, for `eac offline compare <dataset> <name>`.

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
- `run_results` and `conversation_id` are what the system produced. Before
  judging, eac sets `run_results` to what the runner returned and
  `conversation_id` to its ATIF document's `session_id`. An online runner sets them on
  the cases it collects.
- `fixture_results` maps each of the case's fixture names to what its `setup()`
  returned. eac sets it before running and judging. It's empty online.
- `enabled=False` leaves a case out unless it's picked by name or split.
- `fixtures` lists the fixtures the case needs. See [Fixtures](#fixtures).
- `cache=False` sets the case's fixtures up fresh and tears them down after the
  run, for cases that change their fixtures or use ones that can't be reused.

To keep cases in data files, `from_jsonl("cases/*.jsonl", judges=[...])` reads
one case per line, `{"name", "input", "expected_output", "splits"}`, from
files relative to the calling file.

## Offline runner

The runner calls your system on one case, and returns its results and the
agent's run as an ATIF document. Scoring is left to the judges.

```python
import uuid

import atif
from atif.v2 import AtifTrajectoriesDocument
from eac import Case, OfflineRunner

class ChatRunner(OfflineRunner):

    def run_case(self, case: Case) -> tuple[dict[str, Any], AtifTrajectoriesDocument]:
        model = self.args.get("model", "small")
        conversation_id = str(uuid.uuid4())
        reply = my_chatbot(case.input["query"], model=model, tag=conversation_id)
        document = atif.load_trajectories(f"runs/{conversation_id}.atif.jsonl")   # what the chatbot recorded
        return {"response": reply}, document
```

- Read what the case's fixtures set up from `case.fixture_results`.
- `self.args` is the run's `--args`, as a plain dict. eac doesn't check them,
  so check any you rely on yourself. Each distinct set of args gets its own
  copy of the runner, as in a comparison's arms.

Return plain JSON data. eac writes the run results and ATIF document to disk and the
judge phase reads them back, maybe in another process.

## ATIF documents

Every case has an ATIF document: the agent's run, with its messages, tool
calls, what they returned, and its LLM usage. The runner returns it with the
case's results, and every judge gets it as `atif`.

It's an [ATIF v2.0](https://github.com/harbor-framework/atif) trajectories
document, as the `atif` package's `AtifTrajectoriesDocument`: the agent's
trajectory, with its steps. A step is a user or system message, or one LLM call
of the agent's with the tools it called, each with what it returned. Runners
return one, and judges get it:

```python
from atif.v2 import (
    Action,
    AgentMetadata,
    AtifTrajectoriesDocument,
    ContentPart,
    DocumentMeta,
    Step,
    StepMetrics,
    Trajectory,
    TrajectoryWithSteps,
)

search = Action(
    action_id="c1",
    name="search_issues",
    arguments={"query": "is:unresolved"},
    output=[ContentPart(type="text", text="SHOP-1: KeyError in checkout")],
)
atif = AtifTrajectoriesDocument(
    meta=DocumentMeta(document_type="trajectories"),
    trajectories=[
        TrajectoryWithSteps(
            session_id="abc",
            trajectory_id="abc",
            trajectory=Trajectory(agent=AgentMetadata(name="chatbot")),
            steps=[
                Step(step_id=1, source="user", content=[ContentPart(type="text", text="What broke?")]),
                Step(
                    step_id=2,
                    source="agent",
                    content=[ContentPart(type="action", action_id="c1")],  # where it called search_issues
                    actions=[search],
                    stop_reason="tools",
                    metrics=StepMetrics(input_tokens=1200, output_tokens=40, cost_usd=0.002, duration_ms=1800),
                ),
            ],
        ),
    ],
)

def tools_called(atif: AtifTrajectoriesDocument) -> list[str]:
    return [action.name for step in atif.trajectories[0].steps for action in step.actions]
```

- Build it as the agent runs, as the [example](../../examples/sentry-assistant-python)
  does, or load it with `atif`: `atif.load_trajectories(path)` reads
  `.atif.jsonl` files and event streams, `atif.adapters.load(path)` converts
  Claude Code, Codex and Cursor sessions and OpenTelemetry traces, and
  `AtifTrajectoriesDocument.model_validate()` reads one you stored as JSON.
- Subagents, retries and forks are trajectories of their own, with a
  `parent_trajectory_id`. A tool call that failed has `errored` set and an
  `error`.
- Token counts follow ATIF: `input_tokens` includes `cache_read_tokens` and
  `cache_write_tokens`, and `output_tokens` includes `reasoning_tokens`.
  Anthropic's `input_tokens` leaves cached tokens out, so add them in.
- eac checks an `ATIF-v2.0` document against ATIF's own JSON Schemas, and its
  token counts, and says where it's wrong, which errors the case. It reads a
  later v2 minor version too, like `ATIF-v2.1`, checking only what it reads.
  Data of your own goes in the `extensions` every ATIF object has. Raise if
  there's no ATIF document, which errors the case too.
- It's saved with the run's output, so judging again reads it from there.
- The case's `llm_metrics` add up the `metrics` of the steps in every
  trajectory, and of tools that called a model themselves: their tokens,
  `cost_usd`, and `duration_ms` as `llm_duration_seconds`. `llm_calls` counts
  the calls, and `tool_calls` the actions whose `type` is `tool` or unset. A
  step copied from another trajectory isn't counted again, and neither are
  totals like `final_metrics`.

## Judges

A judge scores one case's output from 0 to 1. Judges are your own code: subclass
`Judge` and read `case.run_results`.

```python
from atif.v2 import AtifTrajectoriesDocument
from eac import Case, Judge, Score

class Matches(Judge):
    name = "matches"                       # what its scores are called

    def judge(self, case: Case, atif: AtifTrajectoriesDocument) -> Score | None:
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

    def judge(self, case: Case, atif: AtifTrajectoriesDocument) -> Score | None:
        called = [
            action.name
            for trajectory in atif.trajectories
            for step in trajectory.steps
            for action in step.actions
        ]
        return Score(name=self.name, score=1.0 if self.tool in called else 0.0)
```

- `atif` is the case's [ATIF document](#atif-documents), from the runner.
- Return `None` when the judge doesn't apply to the case.
- A score of `None` is recorded but doesn't count toward pass or fail. Use
  `Score.not_applicable(self.name, "no code changes")` to say why it doesn't
  apply.
- For results that aren't better or worse, return a metric: a count per
  item, like `Score.metric(self.name, {"search_issues": 3, "read_file": 0})`.
  Counts are 0 or more, and `True` and `False` count as 1 and 0. A metric
  doesn't count toward pass or fail by default.

A judge's `conclusion()` decides whether each of its scores passed or failed.
By default a score of 1 passes and a lower one fails. Override `conclusion()`
to decide another way. It returns a `Conclusion`, `PASSED`, `FAILED` or `ERROR`, or
`None` for a score that doesn't count.

An offline run fails when any judge concludes `FAILED` or `ERROR`, or a
case's runner raised. A case whose runner raised isn't judged. A judge that
raises concludes `ERROR`, with the exception as its explanation.

For settings that change per run, like a rubric, pass
`--judge-args '{"called_tool": {...}}'`, keyed by the judge's name. The judge
gets its entry as `self.args`, a plain dict, or `{}` without one. eac doesn't
check them, so check any you rely on yourself. eac does reject a name that no
judge in the run has.

## Fixtures

A fixture sets up something a case needs, like a project or a user, and tears it
down after.

```python
from eac import Fixture, stable_hash

class Project(Fixture):
    name = "project"                       # how runners and judges look it up

    def __init__(self, slug: str = "demo"):
        self.slug = slug

    def key(self) -> str:
        return stable_hash({"fixture": self.name, "slug": self.slug})

    def setup(self) -> dict[str, Any]:
        project = create_project(self.slug)
        return {"id": project.id, "slug": self.slug}

    def cleanup(self, fixture_results: dict[str, Any]) -> None:
        delete_project(fixture_results["id"])
```

- `setup()` returns the fixture's results: plain JSON, like ids and URLs, never
  live clients.
- `key()` decides sharing. Cases whose fixtures have the same key share one
  setup. The default hashes the fixture's module source, so editing the fixture
  sets it up again. Override it when instances differ, as above.
- Fixtures are cached between runs until their key changes. `eac offline prune
  <dataset>` tears down the ones no case uses anymore, and `--all` tears down
  every one. Use `Case(cache=False)` for a fixture that can never be reused.

### Sharing fixtures between machines

eac caches fixtures on the machine that set them up. To share them, like across
CI jobs, give the fixture a cache of its own:

```python
class SharedFixture(Fixture):
    """A base for fixtures that machines share through a bucket."""

    def load_cached(self, key: str) -> dict[str, Any] | None:
        return bucket.get(f"fixtures/{self.name}/{key}")   # the fixture's results, or None

    def save_cached(self, key: str, fixture_results: dict[str, Any]) -> None:
        bucket.put(f"fixtures/{self.name}/{key}", fixture_results)

    def delete_cached(self, key: str) -> None:
        bucket.delete(f"fixtures/{self.name}/{key}")
```

- For a cached fixture its local cache doesn't have, eac calls `load_cached()`
  first, and uses the results it returns instead of setting the fixture up.
  Otherwise it sets it up and calls `save_cached()` with its results. Either
  failing only warns.
- Before `eac offline prune` tears a cached fixture down, it calls
  `delete_cached()` with the key it was set up with, which isn't `key()` once
  the fixture has changed. If it raises, the fixture isn't torn down.
- Fixtures of a case with `cache=False` never use them.

## Online runner

An online runner collects what your system already did in production, as
cases with their outputs, so the online judges can score them. Nothing is
re-run.

```python
from atif.v2 import AtifTrajectoriesDocument
from eac import Case, OnlineRunner, Window

class ProdChats(OnlineRunner):

    def collect_cases(self, window: Window) -> Iterator[tuple[Case, AtifTrajectoriesDocument]]:
        for row in query_runs(window.since, window.until, window.limit):
            case = Case(
                name=row.id,
                input={"query": row.query},
                run_results={"response": row.reply},
                conversation_id=row.conversation_id,
            )
            yield case, AtifTrajectoriesDocument.model_validate(row.atif)
```

`collect_cases` returns at most `window.limit` runs from
`[window.since, window.until)`, each a case and its
[ATIF document](#atif-documents). As offline, `self.args` is the run's
`--args`.

With `--sample-rate 0.1`, keep the tenth of runs `window.samples()` picks
by a stable id:

```python
rows = [row for row in query_runs(window.since, window.until) if window.samples(row.conversation_id)]
```

Online judges are named in each `dataset.yml` and picked with
`--judge <name>`. `eac online run <dataset> --judge <name>` collects cases
and judges them in one go, or `eac online execute <dataset>` saves them in a run for
`eac online judge --run <id> --judge <name>` to score later. Production runs
have no `expected_output`, so judges that compare against it should return
`None`. Online runs report each judge's mean score and never fail.

## Storing results

eac doesn't send results anywhere. To store or upload a run, have a script of
your own read its directory, `.eac/runs/<id>/`, after the judge phase. Every
command that judges prints the run's id to stdout, even when judges fail.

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

- A fixture's `credentials`, e.g. `self.credentials = (GitHub(self.repo),)` in
  `__init__`. eac checks them before setting up and pruning. Include
  what its shared cache needs.
- A runner's `credentials`. eac checks them before executing. Include what
  fetching ATIF documents needs.
- A judge's `credentials`, checked before judging.

Build clients when they're first used, not in `__init__`, since eac checks
credentials after building your fixtures and judges.

Every distinct credential is checked once, and credentials with the same class
and arguments are the same. On a terminal, eac offers to log in to the ones that
aren't set up. `authenticate()` runs on the terminal, so it can prompt or run
a login command. Once the credential checks out, eac saves the variables it
returned in `.eac/credentials/saved.json`, never your `.env`, and later
commands use them ahead of `.env` and your shell. If `authenticate()` raises,
eac shows the error, so say what to do by hand in it. A credential without
`authenticate()` can only be set up by hand, so eac doesn't offer to log in.
CI, where `$CI` is set, skips the checks.

## Running

```sh
eac list                        # the datasets and cases eac found
eac offline run chat            # set up, execute and judge, then print the results
eac offline judge --run latest  # judge the last run again, without re-running it
eac online run chat --judge polite --since 24h
eac --help                      # every command and flag
```

Each run names its one dataset, like `eac offline run chat`. Narrow it with `--case` and `--split`, and pass runner args
with `--args '{"model": "big"}'`. Each run is saved under `.eac/runs/<id>/`.
eac exits with `1` when a judge failed or errored, or a case's runner raised,
`2` when eac itself failed, and `0` otherwise.

Runner, judge, fixture and credential methods are plain `def`s. To call async
code from one, use `asyncio.run()`. Each call starts a new event loop, so
create async clients inside it rather than keeping them on `self`. eac runs
cases in parallel with `concurrency`, which starts more workers, so your code
handles one case at a time.

[`core/README.md`](https://github.com/getsentry/eac/blob/main/core/README.md) is the CLI's full reference.
