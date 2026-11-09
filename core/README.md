# core

The `eac` CLI. Datasets are defined in code, in Python, the only runtime so far.
`eac.yml` marks the project root and configures runtimes and plugins. The CLI
never runs eval code itself: it spawns a worker for each dataset's language
and tells it what to do over the protocol in [PROTOCOL.md](PROTOCOL.md).

```sh
cargo build --release            # -> target/release/eac
cargo test                       # unit tests, plus end-to-end tests against a stand-in worker and plugin
npm run generate                 # from the repo root, after changing src/schema/protocol.rs
```

## eac.yml

eac looks for `eac.yml` in the current directory (or `-C dir`), then its
parents. Paths in it are relative to the file. Every key but `datasets` is
optional.

```yaml
artifacts: .eac

offline:
  seed_cache_provider:
    - 
  agent_trace_provider:
    - 
  datasets:
    - name: chat
      path: evals/chat/dataset.py
      agent_trace_provider:
        - path: 
    - name: search
      path: search/dataset.eval.ts

online:
  datasets:
    - name: chat
      path: evals/chat/dataset.py
      

runtimes:
  python:
    command: [uv, run, python]     # interpreter; eac appends: -u -m eac.worker
    env: {PYTHONPATH: sdks/python}

plugins:
  sentry:
    command: [python, -m, eac_sentry]
    config: {org: sentry}          # the plugin gets this as EAC_PLUGIN_CONFIG


upload: sentry                     # one plugin or a list
traces: sentry
seed_store: sentry
```

- **`datasets`** defines every dataset by name, runtime and file. `--dataset`
  picks them by name (or path), and each file must define a dataset of the
  name given here. `runtime` is required and says which SDK's worker runs
  the dataset; `python` is the only one so far.
- **Running from a subdirectory:** with no `--dataset`, eac picks only the
  datasets below the directory it was run in (or the `-C` directory).
- **Python, with nothing configured:** eac tries `$EAC_PYTHON`, then the
  active virtualenv, then the nearest `.venv` up to the repo root, then
  `uv run python` if there's a `uv.lock`, then `python3`.

## Commands

```
eac list                    datasets and cases (--case/--split show what a run would pick)
eac catalog                 every dataset's cases, splits, comparisons and args schemas as JSON

eac offline seed            create a run and set up its seeds   -> seeds.json
eac offline run             run the system                      -> outputs/
eac offline judge           score the outputs, then upload      -> scores/ traces/ results/ summary.json
eac offline execute         all three, then tear down uncached seeds
eac offline compare <name>  run each arm of a dataset's comparison and print them side by side
eac offline shards          how many shards CI should fan out to
eac offline prune           tear down cached seeds no case uses anymore (--all: every one)

eac online judge --judge <name> [--judge-args JSON] [--since 1h] [--window-end TIME] [--limit 500]
eac upload [--run ID]       upload a judged run again
```

### Flags

| Flags | What they do |
|---|---|
| `-C dir` | Where to look for `eac.yml` |
| `--dataset` | Limit to a dataset (repeatable) |
| `--case`, `--split` | Pick cases; the two intersect. A bare run skips disabled cases; naming a case or one of its splits opts it in |
| `--shard-index N` (`--shard-count M`) | Round-robin sharding, planned from each dataset's `sharding`. An explicit `--case` list is never split |
| `--args JSON` | Runner args. The dataset's SDK checks them before anything is set up, and the run records them with defaults filled in |
| `--judge-args JSON` | Judge args, keyed by judge name, e.g. `{"llm_judge": {"rubric_file": "r.md"}}`. Always optional: a judge left out uses its defaults. Checked before anything is set up, and recorded so a re-judge uses the same ones |
| `--variant`, `--meta key=value` | Recorded on the run and in results and uploads |
| `--run ID` | Operate on an existing run (`latest` by default) |
| `--keep-seeds` | Leave uncached seeds in place after the run |
| `--no-upload` | Don't upload the judged run |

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
  results/<ds>.json         seer's RunResult shape: what upload plugins get
  summary.json
```

Each phase reads the previous phase's files, so a run can be re-judged
without re-running it.

## Plugins

A plugin is any executable that speaks the worker protocol and declares
capabilities in its ready line:

- **`seeds`:** sets up seeds that a dataset marks with `plugin`, e.g. a
  Sentry project written once and used from any SDK.
- **`seed_store`:** shares cached seeds between machines.
- **`traces`:** fetches agent traces (from Sentry or any OTel backend) for
  judges, along with their cost and token metrics.
- **`upload`:** sends judged runs somewhere, such as the evals platform.

See [PROTOCOL.md](PROTOCOL.md) for the methods. `tests/fixtures/project/plugins/recorder.py`
is a working example of a plugin in about 80 lines.

## Layout

```
src/main.rs           flags (clap) and dispatch
src/commands.rs       the commands
src/eval/config.rs    eac.yml, dataset definitions, worker and plugin commands
src/eval/engine.rs    the phases: discover, seed, execute, fetch, judge, upload
src/eval/select.rs    --case / --split / sharding
src/eval/run.rs       run files and the seed cache
src/eval/results.rs   RunResult for uploads
src/eval/source/      where a run came from: git, or a GitHub Actions job
src/worker/           spawns workers and plugins
src/schema/           the protocol types, and protocol.schema.json generated from them
```
