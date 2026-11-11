# core

The `eac` CLI. Datasets are written in Python, the only runtime so far. Each
one is declared in a `dataset.yml` next to its code. `eac.yml` marks the
project root and holds the runtimes, providers and judges that datasets share.
The CLI never runs eval code itself. It starts a worker for each dataset's
runtime and drives it over the protocol in [PROTOCOL.md](PROTOCOL.md).

## Build

Building the CLI needs Rust 1.87 or newer, which you can install with
[rustup](https://rustup.rs). It runs on macOS and Linux. The `Makefile` at the
repo root wraps the commands, and `make` alone lists its targets:

```sh
make build             # cargo build --release -> core/target/release/eac
make install           # cargo install --path core, into ~/.cargo/bin
make test              # unit tests, plus end-to-end tests against a stand-in worker and provider host
make lint              # clippy, failing on any warning
make generate          # after changing the protocol types in src/schema/
make generate-check    # fails if a generated file is stale
```

`make generate` runs `scripts/generate.py`, which needs Python 3.9 or newer.
It writes the protocol's JSON Schema to `src/schema/protocol.schema.json` and
generates the Python SDK's `protocol` module from it.

When working on the CLI, `cargo run` builds and runs it in one step:

```sh
cargo run --manifest-path core/Cargo.toml -- list -C examples/basic-example-python
```

## eac.yml

eac looks for `eac.yml` in the current directory, or the `-C` directory, and
then in its parents. Paths in it are relative to the file, and workers run in
its directory. Every key is optional, so an empty file is fine.

```yaml
artifacts: .eac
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
  # and agent_trace_provider and result_upload_provider, like offline's

runtimes:
  python:
    command: [uv, run, python]                  # interpreter; eac appends: -u -m eac.worker
    env: {PYTHONPATH: sdks/python}
```

Providers are code that eac runs in a separate process, one per entry:

- `seed_cache_provider` shares cached seeds between machines. eac looks a seed
  up in `<artifacts>/seed-cache.json`, then asks each provider in order until
  one has it. A seed that had to be set up is saved to every provider.
- `agent_trace_provider` fetches agent traces for judges, with their cost and
  token metrics. eac asks each in order until one has the trace.
- `result_upload_provider` sends judged runs somewhere, such as the evals
  platform. Every one gets the run.

Each entry needs a `runtime`, and `config` goes to the provider's constructor.
These are defaults for every dataset, and a `dataset.yml` can replace any of
them.

`${VAR}` in a provider's `config` reads the environment, then the `.env` next
to `eac.yml`. `${VAR:-default}` has a fallback. A provider whose variable isn't
set is off for the run, and eac says so. Every process eac starts also gets
the `.env` variables that the real environment doesn't set.

`exclude` lists folders and files that eac doesn't search for `dataset.yml`,
such as another tool's datasets that use the same file name. Each must exist.

eac picks the Python interpreter in this order: `$EAC_PYTHON`,
`runtimes.python.command`, the active virtualenv, the nearest `.venv` up to
the repo root, `uv run python` if there's a `uv.lock`, and `python3`.

## dataset.yml

Each dataset is a `dataset.yml` in the folder with its code. eac finds every
one under the project root, so adding a dataset doesn't touch `eac.yml`. It
skips hidden directories, dependencies such as `node_modules` and
virtualenvs, build output, the artifacts directory and whatever `exclude`
lists.

```yaml
# evals/autofix/rca/dataset.yml
name: autofix_rca                   # lowercase letters, digits and _; unique in the project
agent: autofix                      # optional: the production agent, for traces
runtime: python                     # required; python is the only one so far

offline:
  runner: ./offline_runner.py:AutofixRcaEvalRunner   # an OfflineRunner
  cases: ./offline_cases.py:AUTOFIX_RCA_SCENARIOS    # a sequence of Cases
  shard_config: {cases_per_shard: 12, max_shards: 10}
  concurrency: 4                    # optional: cases run at once, each on its own worker (default 1)
  comparisons:
    - name: coding_agents
      judges: [AutofixRcaLlmEvaluator]   # optional: score every case with these instead
      arms:
        - name: seer
        - name: claude_code
          args: {agent: claude_code}
  agent_trace_provider:             # optional: replaces eac.yml's, for this dataset
    - path: ./traces.py:Traces      # runs in the dataset's runtime
  result_upload_provider:           # so can result_upload_provider and seed_cache_provider
    - path: ./upload.py:TeamUpload
      config: {team: autofix}
  seed_cache_provider: []           # an empty list turns that kind off for this dataset

online:
  runner: ./online_runner.py:AutofixE2EOnlineRunner  # an OnlineRunner
  judges:                           # first, replacing eac.yml's online.judges of the same name
    - {name: focused_diff, path: "./judges/focused_diff_judge.py:FocusedDiffJudge"}
  # and optional concurrency, agent_trace_provider and result_upload_provider, like offline's
```

- A dataset needs an `offline` section, an `online` section, or both.
  `eac offline …` runs the datasets with an `offline` section, and
  `eac online …` the ones with an `online` section. `--dataset` picks them by
  name.
- A reference to code is either `module.path:attr`, which the runtime resolves
  from the project root, or `./file.py:attr`, relative to the `dataset.yml`.
  The file must exist. A file inside a package is imported under its module
  name, so it's the same module your own code imports.
- A runner, judge or provider reference can name a configured instance or a
  class. eac builds a class with no arguments, or a provider with its
  `config`.
- Online judges are named. `--judge` and `--judge-args` use the name in the
  YAML, and the judge's scores keep the judge's own name.
- `concurrency` is how many cases eac runs at once, and then how many it
  judges at once. eac starts that many workers for the dataset's runtime, at
  most one per case, and sends each worker one case at a time. Runners and
  judges don't need to be async or thread-safe. Each worker imports your code
  separately. Seeding and provider calls still happen one at a time.
  `--concurrency` overrides it for every dataset in a run.
- Providers in a section replace `eac.yml`'s of the same kind for this
  dataset. Kinds the section doesn't name come from `eac.yml`. In a run of
  several datasets, each result upload provider gets the run with only the
  datasets that use it.
- With no `--dataset`, eac picks only the datasets whose `dataset.yml` is
  below the directory it was run in, or below the `-C` directory.

## Commands

```
eac list                    datasets and cases (--case/--split show what a run would pick)
eac catalog                 every dataset's cases, splits, comparisons and args schemas as JSON

eac offline seed            create a run and set up its seeds   -> seeds.json
eac offline collect         run the system on each case         -> outputs/
eac offline judge           score the outputs, then upload      -> scores/ traces/ results/ summary.json
eac offline run             all three, then tear down uncached seeds
eac offline compare <name>  run each arm of a dataset's comparison and print them side by side
eac offline shards          how many shards CI should fan out to
eac offline prune           tear down cached seeds no case uses anymore (--all: every one)

eac online collect          fetch production records            -> outputs/ (--since 1h, --window-end, --limit 500)
eac online judge            score with --judge, then upload     -> scores/ traces/ results/ summary.json
eac online run              both; takes --judge and the window flags
eac upload [--run ID]       upload a judged run again
```

### Flags

| Flags | What they do |
|---|---|
| `-C dir` | Where to look for `eac.yml` |
| `--dataset` | Limit to a dataset (repeatable) |
| `--case`, `--split` | Pick cases. Given both, a case must match both. A run skips disabled cases unless it names the case or one of its splits |
| `--shard-index N` (`--shard-count M`) | Round-robin sharding, planned from each dataset's `shard_config`. An explicit `--case` list is never split |
| `--concurrency N` | Run and judge N cases at once, each on its own worker, instead of each dataset's `concurrency` |
| `--args JSON` | Runner args. The dataset's SDK checks them before anything is set up, and the run records them with defaults filled in |
| `--judge-args JSON` | Judge args keyed by judge name, e.g. `{"llm_judge": {"rubric_file": "r.md"}}`. Online judges go by their name in the YAML. A judge left out uses its defaults. Checked before anything is set up, and recorded so a re-judge uses the same ones |
| `--variant`, `--meta key=value` | Recorded on the run and in results and uploads |
| `--run ID` | Operate on an existing run (`latest` by default) |
| `--keep-seeds` | Leave uncached seeds in place after the run |
| `--no-upload` | Don't send the judged run to the result upload providers |

### Exit codes

`0` all passed, `1` failures or errors, `2` eac itself failed. Online runs and
comparisons report rather than gate, so they exit `0`.

## Run files

```
.eac/seed-cache.json        cached seeds, shared across runs
.eac/runs/<id>/
  manifest.json             selection, args, source (git/CI), variant
  seeds.json                handles of every seed the run used
  outputs/<ds>/<case>.json
  traces/<ds>/<case>.json
  scores/<ds>/<case>.json
  results/<ds>.json         seer's RunResult shape, sent to result upload providers
  summary.json
```

Each phase reads the previous phase's files, so a run can be re-judged
without re-running it.

## Providers

eac starts each provider entry as `python -m eac.plugin` in its runtime's
environment. That imports the entry's `path` and builds it with its `config`.
The Python SDK has a base class for each kind: `eac.SeedCacheProvider`,
`eac.AgentTraceProvider` and `eac.ResultUploadProvider`.
[PROTOCOL.md](PROTOCOL.md) lists the methods, and
`tests/fixtures/project/eac/plugin.py` is a stand-in provider host that
answers all of them.

## Layout

Each `mod.rs` only declares its folder's files and re-exports what the rest
of the crate uses.

```
src/main.rs                 parses the command line, dispatches it, sets the exit code
src/cli/                    the command line
  args.rs                   the commands and their flags (clap)
  flags.rs                  flag groups commands share, and what they open
  parse.rs                  flag values: JSON objects, KEY=VALUE, counts, durations
  dispatch.rs               runs the command typed
src/commands/               what each command does
  list.rs  catalog.rs       eac list, eac catalog
  offline.rs                eac offline seed / collect / judge / run / shards / prune
  compare.rs                eac offline compare
  online.rs                 eac online collect / judge / run
  upload.rs  schema.rs      eac upload, eac schema
  runs.rs                   steps they share: start, seed, judge, tear down, exit code
src/eac/                    everything short of the command line
  engine.rs                 Engine: the config, each runtime's SDK workers, the providers
  phases/                   what the engine runs, each adding methods to Engine
    discover.rs             import datasets' code, check --args
    seed.rs                 set up, reuse, tear down and prune seeds
    collect.rs              run cases offline, fetch records online
    judge.rs                score outputs, then upload
  config/                   eac.yml and dataset.yml, read and checked into Config
    project.rs              Config::load, and picking datasets by name or directory
    loader.rs               reading the files, and the Loader that checks them
    eac_yml.rs              eac.yml as written
    dataset_yml.rs          dataset.yml: finding them, the file as written, the datasets it defines
    provider.rs             provider entries, and which ones each dataset uses
    runtime.rs              runtimes, and the commands that start workers and providers
    env.rs                  .env and ${VAR}s
    paths.rs                paths and references to code
  providers/                calling providers
    processes.rs            Providers: start each, check its kind, call it
    seed_cache.rs           seed_cache.get / put / list / delete
    agent_trace.rs          agent_trace.fetch
    result_upload.rs        result_upload.upload, each provider with its datasets
  run/                      the run directory and its files
    dir.rs                  Run: create or open one, read and write its files
    manifest.rs             manifest.json
    seeds.rs                seeds.json and the seed cache
    cases.rs                each case's output, trace, scores and status
    summary.rs              summary.json
    results.rs              results/<ds>.json, seer's RunResult, for uploads
  select.rs                 --case / --split / sharding
  report/                   what eac prints: lines, tables, colors, number formats
  source/                   where a run came from: git, or a GitHub Actions job
src/worker/                 runs a process that speaks the protocol
  process.rs                Worker: spawn, wait until ready, call, close
  pool.rs                   calling several workers at once, one thread each
  pipes.rs                  the request and response pipes, as the child's fds 3 and 4
  responses.rs              reading responses while watching for Ctrl-C
  logs.rs                   forwarding the process's stdout and stderr
  interrupted.rs            the error a call returns on Ctrl-C
src/schema/                 the protocol types, and protocol.schema.json generated from them
  framing.rs                the ready line, requests and responses
  types.rs                  types methods share: Case, Seed, Score, DatasetRef, ...
  worker_methods.rs         params and results of the SDK worker methods
  provider_methods.rs       params and results of the provider methods
  fields.rs                 serde helpers for their fields
  document.rs               the JSON Schema document
```

## Not built yet

Cost and token tracking, result caching, CI sharding and upload, and packaged
binaries.
