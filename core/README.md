# core

This folder holds the `eac` CLI and eval orchestration framework. The core framework reads a project's config, works out which cases to run, starts the processes that run
them, and saves every run so you can inspect it or judge it again later.

The CLI never runs eval code itself. Users write runners, cases, judges and providers using an SDK (see [`sdks`](../sdks)).

The CLI runs that code in separate processes and talks to them over a small JSON protocol, described in [PROTOCOL.md](PROTOCOL.md). Because of this split, the CLI doesn't depend on any one language and supporting a new one just involves writing a new SDK.

If you want to write evals rather than work on the CLI, see the relevant [SDK's](../sdks) README instead.

## How it works

The CLI drives every run, but your code runs in separate SDK processes. The CLI reads the config, sends each phase's work to those processes as JSON requests, and saves the results to the run's directory.

```
   eac.yml + dataset.yml
             │
             ▼
┌────────────────────────┐                ┌──────────────────────────────────┐
│                        │ ── requests ─► │ workers   python -m eac.worker   │
│        eac CLI         │ ◄─ responses ─ │ your runners, judges and seeds   │
│                        │                └──────────────────────────────────┘
│ seed → collect → judge │                ┌──────────────────────────────────┐
│                        │ ── requests ─► │ providers python -m eac.plugin   │
│                        │ ◄─ responses ─ │ seed cache, traces and uploads   │
└────────────┬───────────┘                └──────────────────────────────────┘
             │ each phase's results
             ▼
      .eac/runs/<id>/
```

**Projects and datasets.** 

`eac.yml` marks the root of a project and holds settings that every dataset shares. Each dataset is a `dataset.yml` file that sits next to its code, anywhere under the root. 

The CLI finds all of them, checks everything up front into a single `Config`, and then picks the datasets the command applies to.

**Workers.** 

For each runtime, eac starts a worker process. The worker imports the user's code and does the real work, setting up seeds (fixtures), running the system under test on a case, and judges the output.

eac sends requests on the child's file descriptor 3 and reads responses on fd 4. That leaves stdout and stderr to user code, and eac prints them as logs.

**Providers.** 

Connections to outside services are also code that users plug in. There are three kinds of providers: 
- Seed cache providers - to skip seeding if a cached seed is present
- Agent trace providers - provides agent traces (conversations) for judging
- Result handler providers - where the results are uploaded/stored

Providers run in their own process and speaks the same protocol as workers.

**Concurrency.** 

A worker handles one request at a time, so neither the SDK nor the user's code has to handle concurrent calls. 

To run a dataset's cases in parallel, eac starts several workers and drives each one from its own thread.

## The flow of a run

A run moves through phases, each phase is its own command. Every phase writes its results to the run's directory and the next phase reads them from there. 

The separate commands for each phase allows them to run separately, even in separate CI jobs and you can judge a run again without running its cases again.

### Offline

Offline evals run evals on cases you wrote, in three phases:

```
eac offline seed       pick the cases, create a run, set up its seeds                 -> seeds.json
eac offline collect    run the system under test on each case & collect results       -> outputs/
eac offline judge      score each output                                              -> scores/ traces/ results/ summary.json
```

**Seed**

Picks the cases, checks `--args`, creates the run and sets up each case's seeds (fixtures like a project or a database). Cases that share a seed share one setup, and cached seeds are reused from earlier runs. The run id is printed to stdout so CI can pass it to the later phases.

**Collect**

Sends each case to a worker along with its seeds and a conversation id for tagging the agent's run. The worker calls the dataset's runner and eac saves whatever it returns as the case's output.

**Judge**

Fetches each case's agent trace, runs the case's judges on its output, saves the scores and a summary, then uploads the results. Exits with `1` if any case failed or errored.

`eac offline run` runs all three phases in one go, then tears down any seeds that weren't cached.

### Online

Online evals judge what your system already did in production. There are no seeds, so there are only two phases:

```
eac online collect     fetch production records from a time window                    -> outputs/
eac online judge       score each record with the picked judges                       -> scores/ traces/ results/ summary.json
```

**Collect**

Asks each dataset's online runner for the records in a time window (`--since`, `--window-end`, `--limit`) and saves each one as an output.

**Judge**

Works like offline judging, except you pick the judges with `--judge`. Online runs report each judge's mean score and never fail.

`eac online run` runs both phases in one go.

### Credentials

Seeds, runners, judges and providers can declare the credentials they need, like a GitHub token or a gcloud login. Before the first phase, eac checks every credential the command will need and stops before setting anything up if one is missing.

On a terminal, eac offers to log in first. Whatever a login returns is saved to `<artifacts>/credentials/saved.json` (owner-only, git-ignored and never your `.env`), and later commands use it ahead of `.env` and your shell. If a saved value goes stale, its check fails and logging in again replaces it.

`eac auth` checks and logs in to everything the datasets need up front, which is handy on a new machine. Checks are skipped when `$CI` is set, since CI sets up its own credentials.

`eac --help` lists every other command (`list`, `compare`, `upload`, ...) and flag.

## Build

Building needs Rust 1.87 or newer ([rustup](https://rustup.rs)) on macOS or Linux. Run these from the repo root, and `make` on its own lists every target:

```sh
make build             # release build -> core/target/release/eac
make install           # install eac into ~/.cargo/bin
make test              # unit and end-to-end tests
make lint              # clippy, failing on any warning
make generate          # regenerate the files derived from src/schema/
make generate-check    # fail if a generated file is out of date
```

`cargo run` builds and runs the CLI in one step, and the example project makes a handy target:

```sh
cargo run --manifest-path core/Cargo.toml -- list -C examples/basic-example-python
```

### Tests

Unit tests sit next to the code they test. The end-to-end tests in `tests/cli.rs` run the real binary against `tests/fixtures/project`, which uses a stand-in `eac` package (`worker.py` and `plugin.py`) instead of the real SDK. It logs every call it gets, so tests can check exactly what the CLI sent, and only needs `python3` on your PATH.

## Making common changes

- **New flag or command** - define it in `src/cli/args.rs` (shared flags go in `flags.rs`), route it in `dispatch.rs` and implement it in `src/commands/`.
- **New config key** - add it to `eac_yml.rs` or `dataset_yml.rs` in `src/eac/config/` and check it in that module's `impl Loader`, so mistakes fail before anything runs. Then document it below.
- **Protocol change** - edit the types in `src/schema/` and run `make generate` (needs Python 3.9+), which rewrites `protocol.schema.json` and the Python SDK's `protocol.py`. Then update [PROTOCOL.md](PROTOCOL.md), the Python SDK and the stand-in worker in `tests/fixtures/project`.

## Reference

The full reference for the config files and the run directory. The [Python SDK's README](../sdks/python/README.md) covers the same config from the eval writer's side.

### eac.yml

eac looks for `eac.yml` in the current directory (or `-C`), then in each parent. Paths in it are relative to it, workers run in its directory, and every key is optional.

```yaml
artifacts: .eac                                 # where runs and the seed cache go
exclude: [legacy_evals]                         # not searched for dataset.yml

offline:
  seed_cache_provider:
    - path: evals.providers.gcs:GCSSeedCache
      runtime: python
      config: {bucket: "${EVALS_SEED_CACHE_BUCKET}"}
  agent_trace_provider:
    - path: evals.providers.sentry:SentryTraces
      runtime: python
      config: {org: sentry, token: "${EVALS_SENTRY_ORG_READ_TOKEN}"}
  result_upload_provider:
    - path: evals.providers.sentry_evals:Upload
      runtime: python
      config: {token: "${EVALS_API_TOKEN}"}

online:
  judges:                                       # every online dataset offers these
    - {name: llm_judge, path: "evals.judges.llm:LlmJudge", runtime: python}
  # and agent_trace_provider and result_upload_provider, as in offline

runtimes:
  python:
    command: [uv, run, python]                  # eac appends: -u -m eac.worker
    env: {PYTHONPATH: sdks/python}
```

- `exclude` - folders and files not searched for `dataset.yml`, like another tool's datasets with the same file name. Each must exist.
- `runtimes` - how each runtime's processes start. Python comes from the first of `$EAC_PYTHON`, `runtimes.python.command`, the active virtualenv, the nearest `.venv` up to the repo root, `uv run python` if there's a `uv.lock`, then `python3`.
- `offline` / `online` - the providers every dataset uses unless its `dataset.yml` replaces them.

#### Providers

Each provider entry runs in its own process. There are three kinds:

- `seed_cache_provider` - shares cached seeds between machines. eac checks `<artifacts>/seed-cache.json` first, then each provider in order, and saves a newly set up seed to all of them.
- `agent_trace_provider` - fetches agent traces, with their cost and token metrics, for judges. The first provider that has the trace wins.
- `result_upload_provider` - sends judged runs somewhere, like the evals platform. Every provider gets every run.

Each entry needs a `path` to its code and a `runtime`, and its `config` is passed to the provider's constructor. The Python SDK has a base class for each kind, and [PROTOCOL.md](PROTOCOL.md) lists the methods each one answers.

`${VAR}` or `$VAR` in `config` reads saved credentials, then the environment, then the `.env` next to `eac.yml`. `${VAR:-default}` gives a fallback, `$$` is a literal `$` and an empty variable counts as unset. If a variable isn't set, eac turns that provider off for the run and tells you. Every process eac starts also gets the `.env` variables the environment doesn't already set.

### dataset.yml

```yaml
# evals/autofix/rca/dataset.yml
name: autofix_rca                   # lowercase letters, digits and _; unique in the project
agent: autofix                      # optional: the production agent, for traces
runtime: python                     # required; python is the only one so far

offline:
  runner: ./offline_runner.py:AutofixRcaEvalRunner   # an OfflineRunner
  cases: ./offline_cases.py:AUTOFIX_RCA_SCENARIOS    # a sequence of Cases
  shard_config: {cases_per_shard: 12, max_shards: 10}
  concurrency: 4                    # optional: cases run at once (default 1)
  comparisons:
    - name: coding_agents
      judges: [AutofixRcaLlmEvaluator]   # optional: score every case with these instead
      arms:
        - name: seer
        - name: claude_code
          args: {agent: claude_code}
  agent_trace_provider:             # optional: replaces eac.yml's, for this dataset
    - path: ./traces.py:Traces      # runs in the dataset's runtime
  result_upload_provider:           # seed_cache_provider can be replaced the same way
    - path: ./upload.py:TeamUpload
      config: {team: autofix}
  seed_cache_provider: []           # an empty list turns that kind off for this dataset

online:
  runner: ./online_runner.py:AutofixE2EOnlineRunner  # an OnlineRunner
  judges:
    - {name: focused_diff, path: "./judges/focused_diff_judge.py:FocusedDiffJudge"}
  # and optional concurrency, agent_trace_provider and result_upload_provider, as in offline
```

- eac finds every `dataset.yml` under the project root, so adding a dataset never touches `eac.yml`. It skips hidden folders, dependencies (`node_modules`, virtualenvs), build output, the artifacts directory and anything in `exclude`.
- A dataset needs an `offline` section, an `online` section, or both.
- Code references are `module.path:attr` (from the project root) or `./file.py:attr` (relative to the `dataset.yml`, and the file must exist). A file inside a package is imported under its module name, so it's the same module the rest of your code imports.
- A runner, judge or provider reference can be a configured instance or a class, which eac builds with no arguments (or a provider's `config`).
- Online judges are named. `--judge` and `--judge-args` use the YAML name, while scores keep the judge's own name. A dataset's judges replace any of `eac.yml`'s `online.judges` with the same name.
- `concurrency` is how many cases run, and then judge, at once. eac starts up to that many workers, each importing your code separately and handling one case at a time. Seeding and provider calls still happen one at a time.
- Providers in a section replace `eac.yml`'s of the same kind, for that dataset only. When a run covers several datasets, each result upload provider only gets the datasets that use it.

### Run directory

```
.eac/seed-cache.json            cached seeds, shared across runs
.eac/credentials/saved.json     values from credential logins, owner-only and git-ignored
.eac/runs/<id>/
  manifest.json                 what was selected, the args, the source (git or CI), the variant
  seeds.json                    handles of every seed the run used
  outputs/<ds>/<case>.json
  traces/<ds>/<case>.json
  scores/<ds>/<case>.json
  results/<ds>.json             seer's RunResult shape, sent to result upload providers
  summary.json
```

## Not built yet

Cost and token tracking, result caching, CI sharding and upload, and packaged binaries.
