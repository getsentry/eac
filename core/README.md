# core

This folder holds the `eac` command-line tool, written in Rust. It reads a
project's config, works out which cases to run, starts the processes that run
them, and saves every run to disk so you can inspect it or judge it again
later.

The CLI never runs eval code itself. Users write runners, cases, judges and
providers against an SDK. Python is the only SDK so far, in
[`sdks/python`](../sdks/python). The CLI runs that code in separate processes
and talks to them over a small JSON protocol, described in
[PROTOCOL.md](PROTOCOL.md). Because of this split, the CLI doesn't depend on
any one language: supporting a new one means writing a new SDK, and how runs
work stays the same.

If you want to write evals rather than work on the CLI, start with the
[Python SDK's README](../sdks/python/README.md) instead.

## How it works

```
  eac.yml + dataset.yml files
              │
              ▼
           Config ──► Engine ──┬──► SDK workers   (python -m eac.worker)
                               ├──► providers     (python -m eac.plugin)
                               │
                               ▼
                       .eac/runs/<id>/
```

Most of the code makes sense once you know these four ideas.

**Projects and datasets.** `eac.yml` marks the root of a project and holds
settings that every dataset shares. Each dataset is a `dataset.yml` file that
sits next to its code, anywhere under the root. The CLI finds all of them,
reads and checks everything up front into a single `Config`, and then picks
the datasets the command applies to.

**Workers.** For each runtime, eac starts an SDK worker process. The worker
imports the user's code and does the real work: it lists a dataset's cases,
sets up seeds (fixtures), runs the system under test on a case, and judges the
output. eac sends requests on the child's file descriptor 3 and reads
responses on fd 4. That leaves stdout and stderr to user code, and eac prints
them as logs.

**Providers.** Connections to outside services are also code that users plug
in. There are three kinds: seed caches shared between machines, trace stores
that judges read from, and places to upload results to. Each configured
provider runs in its own process and speaks the same protocol as workers.

**Concurrency.** A worker handles one request at a time, so neither the SDK
nor the user's code has to handle concurrent calls. To run a dataset's cases
in parallel, eac starts several workers and drives each one from its own
thread.

## The flow of a run

A run moves through phases, and each phase is its own command. Every phase
writes its results to the run's directory, and the next phase reads them from
there. This means the phases can run separately, even in separate CI jobs,
and you can judge a run again without running its cases again.

### Offline

Offline evals run your system on cases you wrote, in three phases:

```
eac offline seed       pick the cases, create a run, set up its seeds   -> seeds.json
eac offline collect    run the system under test on each case          -> outputs/
eac offline judge      score each output, then upload the results      -> scores/ traces/ results/ summary.json
```

1. **Seed** picks the cases to run and has each dataset's SDK check the
   `--args`. Then it creates the run directory and records what was picked in
   `manifest.json`. Last, it sets up each case's seeds, which are the
   fixtures a case needs, such as a project or a database. Cases that share a
   seed share one setup, and cached seeds are reused from earlier runs, from
   the local cache or a seed cache provider. eac prints the run id on stdout
   so CI can pass it to the later phases.
2. **Collect** sends each case to a worker, along with its seeds and a
   conversation id for tagging the agent's run. The worker calls the
   dataset's runner, and eac saves whatever it returns as the case's output.
3. **Judge** fetches each case's agent trace from the trace providers, then
   has a worker run the case's judges on the output and its trace. eac saves
   the scores and a summary, prints a results table, and sends the run to the
   result upload providers. It exits with `1` if any case failed or errored.

`eac offline run` runs all three phases in one go, then tears down the seeds
that weren't cached.

### Online

Online evals judge what your system already did in production. There are no
seeds, so there are only two phases:

```
eac online collect     fetch production records from a time window     -> outputs/
eac online judge       score them with the judges picked, then upload  -> scores/ traces/ results/ summary.json
```

1. **Collect** creates a run and asks each dataset's online runner for the
   records in a time window, which `--since`, `--window-end` and `--limit`
   set. Each record is saved as an output.
2. **Judge** works like offline judging, except you pick the judges with
   `--judge` from the ones the datasets offer. Online runs report each judge's
   mean score and never fail.

`eac online run` runs both phases in one go.

### Credentials

Seeds, runners, judges and providers can declare credentials they need, such
as a GitHub token or a gcloud login. Before a command starts its first phase,
eac collects the credentials of every phase it will run, checks each distinct
one once, and stops before setting anything up if one isn't set up. On a
terminal, it first offers to log in. Login runs in a worker attached to the
terminal. Once a credential checks out, eac saves the variables its login
returned to `credentials/saved.json` in the artifacts directory, owner-only and
with a `.gitignore` of its own so they're never committed. eac never edits your
`.env`. Every later command gives the saved values to the processes it starts
and to `${VAR}`s in provider config, ahead of `.env` and your shell. When one
goes stale, its check fails and logging in again replaces it, or delete its
entry to start over. `eac auth` checks every credential the datasets need and
logs in to the missing ones without asking, which is handy on a new machine.

eac skips these checks when `$CI` is set, since CI sets up credentials itself.

`eac --help` lists every other command, such as `list`, `compare` and
`upload`, and every flag.

## Finding your way around

- **`src/cli/`** defines every command and flag (with clap), and maps each
  command to the function that handles it. To follow what a command does,
  start here.
- **`src/commands/`** has one module per command. Each one is short: it loads
  the config, builds an `Engine`, runs the phases in order, and decides the
  exit code. Steps that several commands share live in `runs.rs`.
- **`src/eac/`** holds the core logic. `Engine` owns the config, the workers
  and the providers, and `phases/` adds the methods that discover, check
  credentials, seed, collect and judge. Next to it are config loading (`config/`), the run
  directory (`run/`), calls to providers (`providers/`), case selection and
  sharding (`select.rs`), terminal output (`report/`), and recording which git
  commit or CI job a run came from (`source/`).
- **`src/worker/`** handles the child processes: starting a worker, its pipes,
  waiting for responses while watching for Ctrl-C, and the pool that drives
  several workers at once.
- **`src/schema/`** defines the protocol's types in Rust. These types are the
  source of truth, and the JSON Schema and the Python SDK's protocol types are
  generated from them.

A few conventions run through the code:

- Terminal output goes to stderr through the `info!`, `detail!` and
  `warning!` macros in `report/`. stdout is reserved for output meant to be
  piped, such as the run id that `eac offline seed` prints for CI, or the JSON
  from `eac catalog`.
- Errors use `anyhow`. When evals ran but didn't all pass, a command returns
  `FailedRun` and eac exits with `1`. Any other error exits with `2`.
- A `mod.rs` file only declares its folder's modules and re-exports what the
  rest of the crate uses. The actual code always lives in a named file.
- Ctrl-C sets a global flag, `INTERRUPTED` in `main.rs`. Worker calls that are
  in flight check it and give up.

## Build

Building the CLI needs Rust 1.87 or newer, which you can install with
[rustup](https://rustup.rs). It runs on macOS and Linux. Run these from the
repo root. `make` on its own lists every target.

```sh
make build             # release build -> core/target/release/eac
make install           # install eac into ~/.cargo/bin
make test              # unit and end-to-end tests
make lint              # clippy, failing on any warning
make generate          # regenerate the files derived from src/schema/
make generate-check    # fail if a generated file is out of date
```

While you work on the CLI, `cargo run` builds and runs it in one step. The
example project makes a handy target:

```sh
cargo run --manifest-path core/Cargo.toml -- list -C examples/basic-example-python
```

### Tests

Unit tests sit next to the code they test. The end-to-end tests in
`tests/cli.rs` run the real `eac` binary against a small project in
`tests/fixtures/project`. That project doesn't use the real SDK. Instead it
has a stand-in `eac` package (`worker.py` and `plugin.py`) that answers the
protocol and logs every call it gets, so a test can check exactly what the
CLI sent. The tests only need a `python3` on your PATH, with no packages
installed.

## Making common changes

- **A new flag or command.** Define it in `src/cli/args.rs`. Flags that
  several commands share are grouped in `flags.rs`. Then route the command in
  `dispatch.rs` and implement it in `src/commands/`.
- **A new config key.** Add it to the struct for the file in `src/eac/config/`
  (`eac_yml.rs` or `dataset_yml.rs`). Check its value in that module's
  `impl Loader` block, so a mistake fails before anything runs. Then document
  it in the reference below.
- **A protocol change.** Edit the types in `src/schema/` and run
  `make generate`, which needs Python 3.9 or newer. It rewrites
  `src/schema/protocol.schema.json` and the Python SDK's `eac/protocol.py`.
  Then update [PROTOCOL.md](PROTOCOL.md), the Python SDK, and the stand-in
  worker in `tests/fixtures/project`.

## Reference

This section is the full reference for the config files and the run
directory. The [Python SDK's README](../sdks/python/README.md) covers the
same config from the point of view of someone writing evals.

### eac.yml

eac looks for `eac.yml` in the current directory, or the directory given with
`-C`, and then in each parent directory. Paths in the file are relative to
it, and workers run in its directory. Every key is optional, so an empty file
works.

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

- `exclude` lists folders and files that eac shouldn't search for
  `dataset.yml`, such as another tool's datasets that happen to use the same
  file name. Each one must exist.
- `runtimes` sets how each runtime's processes start. eac picks the Python
  interpreter from the first of these that's set: `$EAC_PYTHON`,
  `runtimes.python.command`, the active virtualenv, the nearest `.venv` up to
  the repo root, `uv run python` if there's a `uv.lock`, and finally
  `python3`.
- `offline` and `online` set the providers every dataset uses unless its
  `dataset.yml` replaces them.

#### Providers

eac starts each provider entry in its own process. There are three kinds:

- `seed_cache_provider` shares cached seeds between machines. To find a seed,
  eac first checks `<artifacts>/seed-cache.json`, then asks each provider in
  order until one has it. When a seed has to be set up from scratch, eac saves
  it to every provider.
- `agent_trace_provider` fetches an agent's trace, with its cost and token
  metrics, for judges to use. eac asks each provider in order until one has
  the trace.
- `result_upload_provider` sends judged runs somewhere, such as the evals
  platform. Every provider gets every run.

Each entry needs a `path` to its code and a `runtime`, and its `config` is
passed to the provider's constructor. The Python SDK has a base class for each
kind: `eac.SeedCacheProvider`, `eac.AgentTraceProvider` and
`eac.ResultUploadProvider`. [PROTOCOL.md](PROTOCOL.md) lists the methods each
kind must answer.

In `config`, eac reads `${VAR}` (or `$VAR`) from the environment, then from
the `.env` file next to `eac.yml`. `${VAR:-default}` gives a fallback, and
`$$` is a literal `$`. An empty variable counts as unset. If a variable isn't
set, eac turns that provider off for the run and tells you. Every
process eac starts also gets the `.env` variables that the real environment
doesn't already set.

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

- eac finds every `dataset.yml` under the project root, so adding a dataset
  never means editing `eac.yml`. The search skips hidden directories,
  dependency folders such as `node_modules` and virtualenvs, build output, the
  artifacts directory, and anything listed in `exclude`.
- A dataset needs an `offline` section, an `online` section, or both.
  `eac offline …` runs the datasets that have an `offline` section, and
  `eac online …` runs the ones with an `online` section.
- A reference to code takes one of two forms. `module.path:attr` is resolved
  from the project root, and `./file.py:attr` is relative to the
  `dataset.yml`. The file must exist. If the file is inside a package, it's
  imported under its module name, so it's the same module the rest of your
  code imports.
- A runner, judge or provider reference can name a class or an instance
  you've already configured. eac builds a class with no arguments, or builds
  a provider with its `config`.
- Online judges have names. `--judge` and `--judge-args` refer to a judge by
  its name in the YAML, but its scores keep the judge's own name. A dataset's
  own judges come first, and replace any of `eac.yml`'s `online.judges` with
  the same name.
- `concurrency` sets how many cases eac runs at once, and then how many it
  judges at once. eac starts that many workers, never more than one per case,
  and gives each worker one case at a time. Each worker imports your code
  separately. Seeding and provider calls still happen one at a time.
- Providers listed in a section replace `eac.yml`'s providers of the same
  kind, for this dataset only. Kinds the section doesn't list still come from
  `eac.yml`. When a run covers several datasets, each result upload provider
  gets only the datasets that use it.

### Run directory

```
.eac/seed-cache.json        cached seeds, shared across runs
.eac/runs/<id>/
  manifest.json             what was selected, the args, the source (git or CI), the variant
  seeds.json                handles of every seed the run used
  outputs/<ds>/<case>.json
  traces/<ds>/<case>.json
  scores/<ds>/<case>.json
  results/<ds>.json         seer's RunResult shape, sent to result upload providers
  summary.json
```

## Not built yet

Cost and token tracking, result caching, CI sharding and upload, and packaged
binaries.
