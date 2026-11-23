# eac Python SDK

Write evals in Python and run them with the `eac` CLI.
[`examples/sentry-assistant-python`](../../examples/sentry-assistant-python)
uses most of what's below on a small, real agent.

## Install

The SDK needs Python 3.11 or newer. Install it into the environment your evals
run in:

```sh
pip install -e path/to/eac/sdks/python
# or
uv add --editable path/to/eac/sdks/python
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
- `output` and `conversation_id` are what the system produced. eac sets them
  to what the runner returned before judging, and an online runner sets them
  on the cases it collects.
- `enabled=False` leaves a case out unless it's picked by name or split.
- `seeds` lists the fixtures the case needs. See [Seeds](#seeds).
- `cache=False` sets the case's seeds up fresh and tears them down after the
  run, for cases that change their fixtures.

To keep cases in data files, `from_jsonl("cases/*.jsonl", judges=[...])` reads
one case per line, `{"name", "input", "expected_output", "splits"}`, from
files relative to the calling file.

## Offline runner

The runner calls your system on one case and returns its raw output. Scoring
is left to the judges.

```python
from typing import Any

from eac import Case, OfflineRunner

class ChatRunner(OfflineRunner):
    def run_case(self, case: Case, *, seeds: dict[str, dict[str, Any]], conversation_id: str) -> dict[str, Any]:
        model = self.args.get("model", "small")
        reply = my_chatbot(case.input["query"], model=model, tag=conversation_id)
        return {"response": reply}
```

- `seeds` maps each of the case's seed names to its handle.
- Tag your agent's run with `conversation_id`, so a judge's
  `get_agent_trace()` can find the trace.
- `self.args` is the run's `--args`, as a plain dict. eac doesn't check them,
  so check any you rely on yourself. Each distinct set of args gets its own
  copy of the runner, as in a comparison's arms.

Return plain JSON data. eac writes the output to disk and the judge phase
reads it back, maybe in another process.

## Judges

A judge scores one case's output from 0 to 1. Judges are your own code: subclass
`Judge` and read `case.output`.

```python
from typing import Any

from eac import Case, Judge, Score

class Matches(Judge):
    name = "matches"                       # what its scores are called

    def judge(self, case: Case, *, seeds: dict[str, dict[str, Any]], agent_trace: Any = None) -> Score | None:
        expected = case.expected_output.get("response")
        if expected is None:
            return None                    # doesn't apply, e.g. online
        if case.output.get("response") == expected:
            return Score.passed(self.name)
        return Score.failed(self.name, "wrong reply")

class CalledTool(Judge):
    name = "called_tool"

    def __init__(self, tool: str):
        self.tool = tool

    def judge(self, case: Case, *, seeds: dict[str, dict[str, Any]], agent_trace: Any = None) -> Score | None:
        ok = self.tool in (case.output.get("tool_calls") or [])
        return Score(name=self.name, score=1.0 if ok else 0.0)
```

- `seeds` maps each of the case's seed names to its handle.
- `agent_trace` is the case's agent trace, from a judge's
  `get_agent_trace()`, or `None`.
- Return `None` when the judge doesn't apply to the case.
- A score of `None` is recorded but doesn't count toward pass or fail.

A case passes when every score is 1 and fails when any is lower. It's skipped
when it has no scores, which counts as neither, and errors when the runner
raised, in which case it isn't judged. A judge that raises scores 0, with an
explanation starting "judge error".

For settings that change per run, like a rubric, pass
`--judge-args '{"called_tool": {...}}'`, keyed by the judge's name. The judge
gets its entry as `self.args`, a plain dict, or `{}` without one. eac doesn't
check them, so check any you rely on yourself. eac does reject a name that no
judge in the run has.

### Agent traces

A judge can fetch the trace of the agent's run, like its conversation and tool
calls, by implementing `get_agent_trace()`. A base class shares it between
judges:

```python
from typing import Any

from eac import AgentRun, AgentTrace, Case, Judge, LLMMetrics, Score

class SentryJudge(Judge):
    """A base for judges that read the agent's trace from Sentry."""

    credentials = (SentryToken(),)

    def get_agent_trace(self, run: AgentRun) -> AgentTrace | None:
        trace = fetch_trace(run.conversation_id, since=run.started_at)
        if trace is None:
            return None
        return AgentTrace(trace=trace.spans, metrics=LLMMetrics(total_tokens=trace.tokens))

class UsedTheRightTool(SentryJudge):
    name = "used_the_right_tool"

    def judge(self, case: Case, *, seeds: dict[str, dict[str, Any]], agent_trace: Any = None) -> Score | None:
        ...
```

- `run` is an `AgentRun`: the case's `conversation_id`, the dataset, the
  case's name, and when the runner ran it, which is `None` for collected
  production runs.
- Before judging a case, eac asks its judges in order and gives the first
  trace found to every one of them. Each class's `get_agent_trace()` is asked
  once per case, so judges sharing a base class cost one lookup. One that
  raises only warns.
- The trace is saved in the run, so judging it again doesn't fetch it again,
  and its `metrics` replace the usage the runner reported.

## Seeds

A seed sets up a fixture a case needs, like a project or a user, and tears it
down after.

```python
from typing import Any

from eac import Seed, stable_hash

class Project(Seed):
    name = "project"                       # how runners and judges look it up

    def __init__(self, slug: str = "demo"):
        super().__init__()
        self.slug = slug

    def key(self) -> str:
        return stable_hash({"seed": self.name, "slug": self.slug})

    def setup(self) -> dict[str, Any]:
        project = create_project(self.slug)
        return {"id": project.id, "slug": self.slug}

    def cleanup(self, handle: dict[str, Any]) -> None:
        delete_project(handle["id"])
```

- `setup()` returns a handle: plain JSON, like ids and URLs, never live
  clients.
- `key()` decides sharing. Cases whose seeds have the same key share one
  setup. The default hashes the seed's module source, so editing the seed
  sets it up again. Override it when instances differ, as above, and add
  `current_week_salt()` for data that should be refreshed weekly.
- Seeds are cached between runs until their key changes. `eac offline prune`
  tears down the ones no case uses anymore. Set `cacheable = False` on a seed
  that can never be reused.
- A seed can hold others: pass them to `super().__init__(*children)`, and
  they're set up after it, inside what it created, and cleaned up before it.
  Each child gets the parent's `share(handle)` as `self.parent`, which by
  default is the parent's handle.

### Sharing seeds between machines

eac caches seeds on the machine that set them up. To share them, like across
CI jobs, give the seed a cache of its own:

```python
class SharedSeed(Seed):
    """A base for seeds that machines share through a bucket."""

    def load_cached(self, key: str) -> dict[str, Any] | None:
        return bucket.get(f"seeds/{self.name}/{key}")   # the handle, or None

    def save_cached(self, key: str, handle: dict[str, Any]) -> None:
        bucket.put(f"seeds/{self.name}/{key}", handle)

    def delete_cached(self, key: str) -> None:
        bucket.delete(f"seeds/{self.name}/{key}")
```

- For a cached seed its local cache doesn't have, eac calls `load_cached()`
  first, and uses a handle it returns instead of setting the seed and its
  children up. Otherwise it sets them up and calls `save_cached()` with the
  handle, children's included. Either failing only warns.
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
from eac import Case, OnlineRunner, Window

class ProdChats(OnlineRunner):
    def collect_cases(self, window: Window) -> list[Case]:
        return [
            Case(
                name=row.id,
                input={"query": row.query},
                output={"response": row.reply},
                conversation_id=row.trace_id,   # for get_agent_trace()
            )
            for row in query_traces(window.since, window.until, window.limit)
        ]
```

`collect_cases` returns at most `window.limit` cases from
`[window.since, window.until)`. As offline, `self.args` is the run's `--args`.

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
import subprocess
from collections.abc import Mapping

import httpx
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
        token = subprocess.run(["gh", "auth", "token"], capture_output=True, text=True).stdout.strip()
        return {"GITHUB_TOKEN": token}     # saved for later commands

    @property
    def setup_instructions(self) -> str:
        return f"Set GITHUB_TOKEN in .env to a token that can read {self.repo}."
```

Declare credentials on whatever needs them:

- A seed's `credentials`, e.g. `self.credentials = (GitHub(self.repo),)` in
  `__init__`. eac checks them, and its children's, before seeding and tearing
  down. Include what its shared cache needs.
- A runner's `credentials`. eac checks them before executing.
- A judge's `credentials`, checked before judging. Include what
  `get_agent_trace()` needs.

Build clients when they're first used, not in `__init__`, since eac checks
credentials after building your seeds and judges.

Every distinct credential is checked once, and credentials with the same class
and arguments are the same. On a terminal, eac offers to log in to the ones that
aren't set up. `authenticate()` runs on the terminal, so it can prompt or run
a login command. Once the credential checks out, eac saves the variables it
returned in `.eac/credentials/saved.json`, never your `.env`, and later
commands use them ahead of `.env` and your shell. A credential without
`authenticate()` can only be set up by hand, so eac shows its
`setup_instructions` instead. CI, where `$CI` is set, skips the checks.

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

[`core/README.md`](../../core/README.md) is the CLI's full reference.
