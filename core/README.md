# core

The `eve` CLI. Datasets are defined in code, in Python or TypeScript.
`eve.yml` marks the project root and configures runtimes and plugins. The CLI
never runs eval code itself: it spawns a worker for each dataset's language
and tells it what to do over the protocol in [PROTOCOL.md](PROTOCOL.md).

```sh
cargo build --release            # -> target/release/eve
cargo test                       # unit tests, plus end-to-end tests against a stand-in worker and plugin
npm run generate                 # from the repo root, after changing src/schema/protocol.rs
```

## eve.yml

eve looks for `eve.yml` in the current directory (or `-C dir`), then its
parents. Paths in it are relative to the file. Every key but `datasets` is
optional.

```yaml
artifacts: .eve
datasets:
  - name: chat
    path: evals/chat/dataset.py
  - name: search
    path: search/dataset.eval.ts
runtimes:
  python:
    command: [uv, run, python]     # interpreter; eve appends: -u -m eve.worker
    env: {PYTHONPATH: sdks/python}
plugins:
  sentry:
    command: [python, -m, eve_sentry]
    config: {org: sentry}          # the plugin gets this as EVE_PLUGIN_CONFIG
upload: sentry                     # one plugin or a list
traces: sentry
seed_store: sentry
```

- **`datasets`** defines every dataset by name and file. `--dataset` picks
  them by name (or path), and each file must define a dataset of the name
  given here. The extension picks the runtime: `.py` for Python, `.ts`,
  `.mts`, `.js` or `.mjs` for TypeScript.
- **Running from a subdirectory:** with no `--dataset`, eve picks only the
  datasets below the directory it was run in (or the `-C` directory).
- **Python, with nothing configured:** eve tries `$EVE_PYTHON`, then the
  active virtualenv, then the nearest `.venv` up to the repo root, then
  `uv run python` if there's a `uv.lock`, then `python3`.
- **TypeScript:** `$EVE_NODE`, then `runtimes.typescript.command`, then `node`.

## Commands

```
eve list                    datasets and cases (--case/--split show what a run would pick)
eve catalog                 every dataset's cases, splits, comparisons and args schemas as JSON

eve offline seed            create a run and set up its seeds   -> seeds.json
eve offline run             run the system                      -> outputs/
eve offline judge           score the outputs, then upload      -> scores/ traces/ results/ summary.json
eve offline execute         all three, then tear down uncached seeds
eve offline compare <name>  run each arm of a dataset's comparison and print them side by side
eve offline shards          how many shards CI should fan out to
eve offline prune           tear down every cached seed

eve online judge --judge <name> [--judge-args JSON] [--since 1h] [--window-end TIME] [--limit 500]
eve upload [--run ID]       upload a judged run again
```

### Flags

| Flags | What they do |
|---|---|
| `-C dir` | Where to look for `eve.yml` |
| `--dataset` | Limit to a dataset (repeatable) |
| `--case`, `--split` | Pick cases; the two intersect. A bare run skips disabled cases; naming a case or one of its splits opts it in |
| `--shard-index N` (`--shard-count M`) | Round-robin sharding, planned from each dataset's `sharding`. An explicit `--case` list is never split |
| `--args JSON` | Runner args. The dataset's SDK checks them before anything is set up, and the run records them with defaults filled in |
| `--variant`, `--meta key=value` | Recorded on the run and in results and uploads |
| `--run ID` | Operate on an existing run (`latest` by default) |
| `--keep-seeds` | Leave uncached seeds in place after the run |
| `--no-upload` | Don't upload the judged run |

### Exit codes

`0` all passed, `1` failures or errors, `2` eve itself failed. Online runs and
comparisons report rather than gate, so they exit `0`.

## Run files

```
.eve/seed-cache.json        cached seeds, shared across runs
.eve/runs/<id>/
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
src/eval/config.rs    eve.yml, dataset definitions, worker and plugin commands
src/eval/engine.rs    the phases: discover, seed, execute, fetch, judge, upload
src/eval/select.rs    --case / --split / sharding
src/eval/run.rs       run files and the seed cache
src/eval/results.rs   RunResult for uploads
src/eval/source/      where a run came from: git, or a GitHub Actions job
src/worker/           spawns workers and plugins
src/schema/           the protocol types, and protocol.schema.json generated from them
```
