# core

This folder holds the `eac` CLI and eval orchestration framework. The core framework reads a project's config, works out which cases to run, starts the processes that run
them, and saves every run so you can inspect it or judge it again later.

The CLI never runs eval code itself. Users write runners, cases, judges and fixtures using an SDK (see [`sdks`](../sdks)).

The CLI runs that code in separate processes and talks to them over a small JSON protocol, described in [PROTOCOL.md](PROTOCOL.md). Because of this split, the CLI doesn't depend on any one language and supporting a new one just involves writing a new SDK.

If you want to write evals rather than work on the CLI, see the relevant [SDK's](../sdks) README instead.

## How it works

The CLI drives every run, but your code runs in separate SDK processes. The CLI reads the config, sends each phase's work to those processes as JSON requests, and saves the results to the run's directory.

```
   eac.yml + dataset.yml
             │
             ▼
┌─────────────────────────┐                ┌──────────────────────────────────┐
│         eac CLI         │ ── requests ─► │ workers   python -m eac.worker   │
│                         │ ◄─ responses ─ │ your runners, judges and fixtures│
│ setup → execute → judge │                └──────────────────────────────────┘
└────────────┬────────────┘
             │ each phase's results
             ▼
      .eac/runs/<id>/
```

**Projects and datasets.** 

A project's root is the nearest folder with an `eac.yml`, which holds settings that every dataset shares, or else the git repository's root. Each dataset is a `dataset.yml` file that sits next to its code, anywhere under the root.

The CLI finds all of them and checks everything up front into a single `Config`. Each run uses the one dataset it names, like `eac offline run chat`.

**Workers.** 

For each runtime, eac starts a worker process. The worker imports the user's code and does the real work, setting up fixtures, running the system under test on a case, and judges the output.

eac sends requests on the child's file descriptor 3 and reads responses on fd 4. That leaves stdout and stderr to user code, and eac prints them as logs.

**Outside services.** 

Connections to outside services are methods on the user's own code, so workers run them too:
- A fixture's `load_cached`, `save_cached` and `delete_cached` share it between machines, e.g. in a bucket, so it's only set up once.
- A runner returns the agent's run as an ATIF trajectories document with each case's run results. Every judge reads it, and the case's LLM usage comes from it.

eac doesn't send results anywhere itself. Each run's results stay in its directory for your own scripts to store or upload.

**Concurrency.** 

A worker handles one request at a time, so neither the SDK nor the user's code has to handle concurrent calls. 

To run a dataset's cases in parallel, eac starts several workers and drives each one from its own thread.

## The flow of a run

A run moves through phases, each phase is its own command. Every phase writes its results to the run's directory and the next phase reads them from there. 

The separate commands for each phase allows them to run separately, even in separate CI jobs and you can judge a run again without running its cases again.

### Offline

Offline evals run evals on cases you wrote, in three phases:

```
eac offline setup      pick the cases, create a run, set up its fixtures              -> fixtures.json
eac offline execute    run the system under test on each case & save its output       -> outputs/
eac offline judge      score each output                                              -> results/
```

**Setup**

Picks the cases, creates the run and sets up each case's fixtures (like a project or a database). Cases that share a fixture share one setup, and cached fixtures are reused from earlier runs, or loaded from the fixture's own cache. The run id is printed to stdout so CI can pass it to the later phases.

**Execute**

Sends each case to a worker along with its fixtures and a conversation id for tagging the agent's run. The worker calls the dataset's runner, and eac checks the ATIF document it returns and saves it with the run results as the case's output.

**Judge**

Runs the case's judges on its output and ATIF document, and saves the scores, results and a summary. The run id is printed to stdout so a script can pick up the results. Exits with `1` if any judge failed or errored, or a runner threw.

`eac offline run` runs all three phases in one go, then tears down any fixtures that weren't cached.

### Online

Online evals judge what your system already did in production. There are no fixtures, so there are only two phases:

```
eac online execute     collect production runs from a time window as cases            -> outputs/
eac online judge       score each case with the picked judges                         -> results/
```

**Execute**

Asks the dataset's online runner for the production runs in a time window (`--since`, `--window-end`, `--limit`), sampled at `--sample-rate`, as cases with their outputs and ATIF documents, and saves each output.

**Judge**

Works like offline judging, except you pick the judges with `--judge`. Online runs report each judge's mean score and never fail.

`eac online run` runs both phases in one go.

### Credentials

Fixtures, runners and judges can declare the credentials they need, like a GitHub token or a gcloud login. Before the first phase, eac checks every credential the command will need and stops before setting anything up if one is missing.

On a terminal, eac offers to log in first. Whatever a login returns is saved to `<artifacts>/credentials/saved.json` (owner-only, git-ignored and never your `.env`), and later commands use it ahead of `.env` and your shell. If a saved value goes stale, its check fails and logging in again replaces it.

Checks are skipped when `$CI` is set, since CI sets up its own credentials.

`eac --help` lists every other command (`list`, `compare`, ...) and flag.

## Build

Building needs Rust 1.87 or newer ([rustup](https://rustup.rs)) on macOS or Linux. Run these from the repo root, and `make` on its own lists every target:

```sh
# CLI
make cli-build              # release build -> core/target/release/eac
make cli-install            # install this build as eac-dev in ~/.local/bin
make cli-test               # unit and end-to-end tests, snapshots included
make cli-format-update      # rewrite the snapshots after changing what the CLI prints
make cli-lint               # rustfmt check and clippy, failing on any warning
make cli-fmt                # format the code

# SDKs
make sdk-typecheck          # type-check the SDKs

# Schemas
make schema-generate        # regenerate the JSON schemas and SDK models
make schema-check           # fail if a generated file is out of date

# Version
make version-sync           # copy the version in VERSION into the CLI and SDKs
make version-check          # fail if the CLI or an SDK doesn't match VERSION
```

`cargo run` builds and runs the CLI in one step, and the example project makes a handy target:

```sh
cargo run --manifest-path core/Cargo.toml -- list -C examples/sentry-assistant-python
```

### Tests

Unit tests sit next to the code they test. The end-to-end tests in `tests/cli.rs` run the real binary against `tests/fixtures/project`, which uses a stand-in `eac` package (`worker.py`) instead of the real SDK. It logs every call it gets, so tests can check exactly what the CLI sent, and only needs `python3` on your PATH.

What eac prints, like its results tables, is checked against [insta](https://insta.rs) snapshots: the unit tests in `src/report/tables.rs` write to `src/report/snapshots/`, and the `results_table` tests in `tests/cli.rs` to `tests/snapshots/`. `make cli-test` runs them with everything else. After changing the output, run `make cli-format-update` to rewrite the snapshots, check the diff, and commit the `.snap` files with the change. CI never writes snapshots, so a stale one fails the build.

## Making common changes

- **New flag or command** - define it in `src/cli/args.rs` (groups of flags several commands share go in `flags.rs`), route it in `dispatch` in `src/cli/mod.rs` and implement it in `src/commands/`.
- **New config key** - add it to `EacYml` in `src/eac/config/mod.rs` or `DatasetConfig` in `dataset_yml.rs`, and check it where that file is loaded (`Config::load` or `DatasetConfig::load`), so mistakes fail before anything runs. Then document it below.
- **New version** - change `VERSION` at the repo root and run `make version-sync`, which updates `Cargo.toml`, `Cargo.lock` and each SDK's version. CI's `make version-check` fails if they drift. `eac --version` prints it.
- **Protocol change** - edit the types in `src/schema/` and run `make schema-generate` (needs Python 3.9+ and [uv](https://docs.astral.sh/uv/)), which rewrites `protocol.schema.json` and the Python SDK's `protocol.py` with [datamodel-code-generator](https://github.com/koxudaxi/datamodel-code-generator). Then update [PROTOCOL.md](PROTOCOL.md), the Python SDK and the stand-in worker in `tests/fixtures/project`.
- **New ATIF version** - ATIF documents are checked against ATIF's own JSON Schemas, copied into [`src/schema/atif/`](src/schema/atif), whose README says how to update them.
- **Results change** - edit the types in `src/eac/run/results.rs` and run `make schema-generate`, which rewrites [`schemas/results.schema.json`](../schemas/results.schema.json). Bump `RESULTS_VERSION` for any change a reader could trip over, like a removed or renamed field or a new status. Seer's evals and the evals platform follow this schema, so keep them in step.

## Reference

The full reference for the config files and the run directory. The [Python SDK's README](../sdks/python/README.md) covers the same config from the eval writer's side.

### eac.yml

`eac.yml` is optional. eac looks for it in the current directory (or `-C`), then in each parent, and its folder is the project root. Without one, the root is the git repository's root, or else the current directory. Paths are relative to the root, workers run in it, and every key is optional.

```yaml
artifacts: .eac                                 # where runs and the fixture cache go
exclude: [legacy_evals]                         # not searched for dataset.yml

runtimes:
  python:
    command: [uv, run, python]                  # eac appends: -u -m eac.worker
    env: {PYTHONPATH: sdks/python}
```

- `exclude` - folders and files not searched for `dataset.yml`, like another tool's datasets with the same file name. Each must exist.
- `runtimes` - how each runtime's processes start. Python comes from the first of `$EAC_PYTHON`, `runtimes.python.command`, the active virtualenv, the nearest `.venv` up to the repo root, `uv run python` if there's a `uv.lock`, then `python3`. Every process eac starts also gets the variables in the `.env` in the project root that the environment doesn't already set.

Fixture caches shared between machines and where ATIF documents come from aren't config. They're methods on fixtures and runners, covered in the [Python SDK's README](../sdks/python/README.md).

### dataset.yml

```yaml
# evals/autofix/rca/dataset.yml
name: autofix_rca                   # lowercase letters, digits and _; unique in the project
metadata: {team: seer}              # optional: recorded in its results
runtime: python                     # required; python is the only one so far

offline:
  runner: ./offline_runner.py:AutofixRcaEvalRunner   # an OfflineRunner
  cases: ./offline_cases.py:AUTOFIX_RCA_CASES    # a sequence of Cases
  concurrency: 4                    # optional: cases run at once (default 1)
  comparisons:
    - name: coding_agents
      judges: [AutofixRcaLlmJudge]   # optional: score every case with these instead
      arms:
        - name: seer
        - name: claude_code
          args: {agent: claude_code}

online:
  runner: ./online_runner.py:AutofixE2EOnlineRunner  # an OnlineRunner
  judges:
    - {name: focused_diff, path: "./judges/focused_diff_judge.py:FocusedDiffJudge"}
  # and optional concurrency, as in offline
```

- eac finds every `dataset.yml` under the project root, so adding a dataset never touches `eac.yml`. It skips hidden folders, dependencies (`node_modules`, virtualenvs), build output, the artifacts directory and anything in `exclude`.
- A dataset needs an `offline` section, an `online` section, or both.
- Code references are `module.path:attr` (from the project root) or `./file.py:attr` (relative to the `dataset.yml`, and the file must exist). A file inside a package is imported under its module name, so it's the same module the rest of your code imports.
- A runner or judge reference can be a configured instance or a class, which eac builds with no arguments.
- Online judges are named. `--judge` and `--judge-args` use the YAML name, while scores keep the judge's own name. Each online dataset lists its own judges, which run in its worker. To share a judge, reference the same code from each `dataset.yml`.
- `concurrency` is how many cases run, and then judge, at once. eac starts up to that many workers, each importing your code separately and handling one case at a time. Fixtures are still set up one at a time.

### Run directory

```
.eac/fixture-cache.json         cached fixtures, shared across runs
.eac/credentials/saved.json     values from credential logins, owner-only and git-ignored
.eac/runs/<id>/
  manifest.json                 what was selected, the args, the source (git or CI)
  fixtures.json                 results of every fixture the run used
  outputs/<ds>/<case>.json      each case's run results and ATIF document
  results/<ds>.json             the dataset's results, see schemas/results.schema.json
```

To store or upload results, run your own script on the run's directory after the judge phase. Read only `results/`, whose format [`schemas/results.schema.json`](../schemas/results.schema.json) describes. The other files are eac's own and may change. Every command that judges, `run` included, prints the run's id to stdout, even when judges fail (`compare` prints one per arm). Judging exits with `1` when a judge fails, so run the script whatever eac's exit code is:

```sh
id=$(eac offline run chat); ./upload.py ".eac/runs/$id"
```

## Not built yet

Cost and token tracking, result caching and packaged binaries.
