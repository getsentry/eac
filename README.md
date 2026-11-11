# eac (evals-as-code)

Define evals in Python and run them through one CLI.

## Build

The CLI, `eac`, is a Rust binary in `core/`. Building it needs Rust 1.87 or
newer (install with [rustup](https://rustup.rs)), and it runs on macOS and Linux.

```sh
npm run build                # cargo build --release -> core/target/release/eac
cargo install --path core    # or install eac into ~/.cargo/bin, on your PATH
npm install                  # installs and builds the TypeScript SDK, for TypeScript datasets
```

When working on the CLI itself, `cargo run` builds and runs it in one step:

```sh
cargo run --manifest-path core/Cargo.toml -- list -C examples/basic-example-python
npm test                     # cargo test
```

## Run

Run eac inside a project (the directory with its [config](#config) file, or
below it), or point it at one with `-C`:

```sh
eac --help
eac list -C examples/basic-example-python               # datasets and cases eac can see
eac offline execute -C examples/basic-example-python    # seed, run and judge, then print a summary
```

eac runs each dataset in a worker for its language, so that language's SDK
has to be installed where the worker runs:

- **Python:** the interpreter is `$EAC_PYTHON`, else `runtimes.python.command`
  from the config, else the active virtualenv, the nearest `.venv`,
  `uv run python` (if there's a `uv.lock`) or `python3`. Install the SDK there
  (`pip install -e sdks/python`), or point `PYTHONPATH` at `sdks/python`, as
  the Python example's `eac.yml` does.

Each dataset names its runtime in the config. Python is the only one so far.

## Datasets

A dataset is code, which `eac.yml` points at:

```python
class ChatRunner(OfflineRunner):    # runs the system on your cases
    def execute(self, case, ctx): ...

CASES = [Case(name="greets", input={...}, judges=[...])]

class ProdChats(OnlineRunner):      # fetches records from production
    def fetch(self, since, until, limit): ...
```

A dataset can run offline, online or both. Cases carry their own judges;
online judges are named in `eac.yml`, and can't need `expected_output`,
because production records have none.

Runner, judge, seed and provider methods can be sync or async. Async ones run
on the worker's event loop and sync ones in a thread, so sync code can call
`asyncio.run()`.

## Commands

```
eac list                  datasets and cases

eac offline seed          set up fixtures          -> seeds.json
eac offline run           run the system           -> outputs/
eac offline judge         score recorded outputs   -> scores/, summary.json
eac offline execute       all three

eac online judge --judge <name> [--since 1h] [--limit 500]
```

Common flags: `-C dir`, `--dataset`, `--case`, `--split`, `--run <id|latest>`.

Each phase reads the previous phase's files, so you can re-judge a run without
re-running it. That means runner output and seed handles must be
JSON-serializable.

## Config

Each dataset is a `dataset.yml` in the folder with its code, which eac finds
anywhere under the project. It says how the dataset runs in each mode, with
references to its code, `./file.py:attr` relative to the file or
`module.path:attr`:

```yaml
# chat/dataset.yml
name: chat
runtime: python

offline:
  runner: ./dataset.py:ChatRunner
  cases: ./dataset.py:CASES

online:
  runner: ./dataset.py:ProdChats
  judges:
    - {name: cites_source, path: "./judges.py:CitesSource"}
```

`eac.yml` marks the project root, found in the current directory (or
`-C dir`) or a parent, and holds what datasets share: runtimes, the providers
that cache seeds, fetch agent traces and upload results, and judges every
online dataset offers. [`core/README.md`](core/README.md#eacyml) covers both
files.

## Results

```
.eac/runs/<id>/
  manifest.json   seeds.json   summary.json
  outputs/<dataset>/<case>.json
  scores/<dataset>/<case>.json
```

- **Scores** are 0 to 1. A `None` score is recorded but doesn't affect pass/fail.
- **PASS** means every score is 1.0. **FAIL** means it ran and scored lower.
  **ERR** means it didn't run or a judge broke.
- **Online runs** report the mean score per judge and never fail.
- **Exit codes:** `0` all passed, `1` failures or errors, `2` eac itself failed.

## Worker protocol

The CLI talks to each SDK's worker over the protocol in
[`core/PROTOCOL.md`](core/PROTOCOL.md). Its types are defined once, in Rust, in
`core/src/schema/protocol.rs`. `npm run generate` writes their JSON Schema to
`core/src/schema/protocol.schema.json`, then generates the TypeScript and Python
SDKs' `protocol` modules from that schema:

```sh
npm run generate         # after changing the protocol types
npm run generate:check   # fails if a generated file is stale (for CI)
```

## Not built yet

Concurrency, cost and token tracking, result caching, CI sharding and upload,
and packaged binaries.
