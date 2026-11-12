# eac Python SDK

Write evals in Python and run them with the `eac` CLI.
[`examples/basic-example-python`](../../examples/basic-example-python) uses
most of what's below in one file.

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
eac.yml                  marks the project root, and holds what datasets share
evals/
  chat/
    dataset.yml          the dataset: its name, and the code it runs
    dataset.py           that code: runner, cases, judges, seeds
```

eac finds every `dataset.yml` under the root, so adding a dataset doesn't
touch `eac.yml`. Run `eac` from the root or below it, or point it at the root
with `-C dir`.

## eac.yml

An empty file is fine. Every key is optional:

```yaml
artifacts: .eac                    # where runs and the seed cache go
exclude: [legacy_evals]            # folders not searched for dataset.yml; each must exist

runtimes:
  python:
    command: [uv, run, python]     # the interpreter to use
    env: {PYTHONPATH: src}         # extra environment for your code

offline:
  seed_cache_provider: []          # see Providers
  agent_trace_provider: []
  result_upload_provider: []

online:
  judges:                          # judges every online dataset offers
    - {name: polite, path: "evals.judges:Polite", runtime: python}
  agent_trace_provider: []
  result_upload_provider: []
```

Your code also gets the variables in a `.env` next to `eac.yml`, unless the
real environment already sets them.

## dataset.yml

```yaml
name: chat                         # lowercase letters, digits and _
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

The `offline` section can also have:

- `shard_config: {cases_per_shard: 20, max_shards: 8}`, for splitting runs
  across CI jobs with `--shard-index`.
- `comparisons`, named sets of arms that run the cases with different
  `--args`, for `eac offline compare <name>`.
- Its own `seed_cache_provider`, `agent_trace_provider` or
  `result_upload_provider` list, replacing `eac.yml`'s for this dataset. An
  empty list turns that kind off.

## Cases

```python
from eac import Case
from eac.judges import Contains, Equals

CASES = [
    Case(
        name="greets",
        input={"query": "hi"},
        expected_output={"response": "hello"},
        judges=[Contains(["hello"]), Equals()],
        splits=["smoke"],               # pick with --split smoke
    ),
]
```

- `name` must be unique in the dataset. `--case` picks by it.
- `input` and `expected_output` are dicts that your runner and judges read.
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
from eac import Case, Context, OfflineRunner

class ChatRunner(OfflineRunner):
    def execute(self, case: Case, ctx: Context) -> dict:
        reply = my_chatbot(case.input["query"], tag=ctx.conversation_id)
        return {"response": reply}
```

`ctx` holds:

- `ctx.seed(name)`: a seed's handle, by the seed's name.
- `ctx.args`: the run's `--args`, as a dict.
- `ctx.conversation_id`: tag your agent's run with it, so an agent trace
  provider can find the trace for the judges.

Return plain JSON data. eac writes the output to disk and the judge phase
reads it back, maybe in another process.

## Judges

A judge scores one case's output from 0 to 1. Three come built in:

```python
from eac.judges import Contains, Equals
from eac.common.judges.regex_judge import Regex

Contains(["hello", "world"])               # fraction of substrings in output["response"]
Contains(["error"], field="log")           # ...or in another field
Equals()                                   # output["response"] == expected_output["response"]
Regex([r"https://\S+"], output_lambda=lambda out: (out or {}).get("response", ""))
```

A custom judge subclasses `Judge`:

```python
from eac import Judge, Score

class CalledTool(Judge):
    name = "called_tool"                   # what its scores are called

    def __init__(self, tool: str):
        self.tool = tool

    def judge(self, *, case_output, case, seed_results, agent_trace=None):
        called = case_output.get("tool_calls") or []
        ok = self.tool in called
        return Score(
            name=self.name,
            score=1.0 if ok else 0.0,
            explanation=None if ok else f"{self.tool} wasn't called",
        )
```

- `seed_results` maps each of the case's seed names to its handle.
- `agent_trace` is the trace from an agent trace provider, or `None`.
- Return `None` when the judge doesn't apply to the case.
- A score of `None` is recorded but doesn't count toward pass or fail.

A case passes when every score is 1. It fails when any is lower or it has no
scores, and errors when the runner raised. A judge that raises scores 0 with
the label "judge error".

For settings that change per run, like a rubric, give the judge an
`args_model`: a pydantic model whose fields all have defaults. eac validates
`--judge-args '{"called_tool": {...}}'`, keyed by the judge's name, against
it, and sets `self.args` before judging.

## Seeds

A seed sets up a fixture a case needs, like a project or a user, and tears it
down after.

```python
from eac import Seed, stable_hash

class Project(Seed):
    name = "project"                       # how runners and judges look it up

    def __init__(self, slug: str = "demo"):
        super().__init__()
        self.slug = slug

    def key(self) -> str:
        return stable_hash({"seed": self.name, "slug": self.slug})

    def setup(self) -> dict:
        project = create_project(self.slug)
        return {"id": project.id, "slug": self.slug}

    def cleanup(self, handle: dict) -> None:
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

## Online runner

An online runner fetches what your system already did in production, so the
online judges can score it. Nothing is re-run.

```python
from eac import OnlineRunner, Record

class ProdChats(OnlineRunner):
    def fetch(self, since, until, limit):
        return [
            Record(
                id=row.id,
                input={"query": row.query},
                output={"response": row.reply},
                conversation_id=row.trace_id,   # for the agent trace provider
            )
            for row in query_traces(since, until, limit)
        ]
```

`fetch` returns at most `limit` records from `[since, until)`.

Online judges are named in `dataset.yml`, or shared from `eac.yml`, and picked
with `--judge <name>`. `eac online run --judge <name>` collects records and
judges them in one go, or `eac online collect` saves them in a run for
`eac online judge --run <id> --judge <name>` to score later. Production records have no
`expected_output`, so judges like `Equals` don't apply. Online runs report each
judge's mean score and never fail.

## Providers

Providers are code that eac runs in a separate process. They're configured in
`eac.yml`, and a `dataset.yml` can replace them for its dataset. eac builds
each one with its `config` as keyword arguments. `${VAR}` in `config` reads the
environment, then `.env`, `${VAR:-default}` has a fallback, and `$$` is a
literal `$`. A provider whose variable isn't set is off for the run.

```yaml
offline:
  seed_cache_provider:
    - path: evals.providers:GcsSeedCache
      runtime: python
      config: {bucket: "${EVALS_SEED_CACHE_BUCKET}"}
```

There are three kinds, each a base class to subclass:

- `SeedCacheProvider` shares cached seeds between machines, e.g. in a
  bucket. Implement `get(ref)`, `put(ref, handle)`, `delete(ref)` and
  `list()`. eac checks its local cache first, then each provider in order.
- `AgentTraceProvider` fetches the trace of a case's agent run for the
  judges. Implement `fetch(*, conversation_id, dataset, agent, case,
  started_at, ended_at)` and return an `AgentTrace(trace, metrics)`, any JSON
  value, or `None` if it has no trace.
- `ResultUploadProvider` sends judged runs somewhere, such as an evals
  platform. Implement `upload(*, run_id, run_dir, manifest, summary,
  results)` and return the run's URL, or `None`.

## Credentials

A credential is something your code needs set up before it can run, like a
token in `.env` or a CLI login. Before each phase, eac checks the credentials
that phase needs, so a missing token stops the run before anything is set up
instead of halfway through.

```python
import subprocess
from dataclasses import dataclass

import httpx
from eac import Credential

@dataclass(frozen=True)
class GitHub(Credential):
    name = "github"                        # shown in status lines and prompts
    repo: str

    def is_authenticated(self, env) -> bool:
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
  down.
- A runner's `credentials(args)` method, since `--args` can change what it
  needs. eac checks them before collecting.
- A judge's `credentials`, checked before judging.
- A provider's `credentials`, checked before the phases that use it. Build
  clients when they're first used, not in `__init__`.

Every distinct credential is checked once, and credentials with the same class
and fields are the same. On a terminal, eac offers to log in to the ones that
aren't set up. `authenticate()` runs on the terminal, so it can prompt or run
a login command. Once the credential checks out, eac saves the variables it
returned in `.eac/credentials/saved.json`, never your `.env`, and later
commands use them ahead of `.env` and your shell. A credential without
`authenticate()` can only be set up by hand, so eac shows its
`setup_instructions` instead. `eac auth` logs in to every missing credential
the datasets need, and CI, where `$CI` is set, skips the checks.

eac rebuilds credentials in other processes from their class and fields, so
make each one a frozen dataclass whose fields are JSON values, or a class that
takes no arguments.

## Running

```sh
eac list                        # the datasets and cases eac found
eac offline run                 # seed, collect outputs and judge them, then print the results
eac offline judge --run latest  # judge the last run again, without re-running it
eac online run --judge polite --since 24h
eac --help                      # every command and flag
```

Narrow a run with `--dataset`, `--case` and `--split`, and pass runner args
with `--args '{"model": "big"}'`. Each run is saved under `.eac/runs/<id>/`.
eac exits with `0` when everything passed, `1` on failures or errors, and `2`
when eac itself failed.

Runner, judge, seed and provider methods can be sync or async. Async ones run
on the worker's event loop and sync ones in a thread, so sync code can call
`asyncio.run()`.

[`core/README.md`](../../core/README.md) is the CLI's full reference.
