# eve

Define evals in Python or TypeScript and run them through one CLI.

## Build

The CLI, `eve`, is a Rust binary in `core/`. Building it needs Rust 1.87 or
newer (install with [rustup](https://rustup.rs)), and it runs on macOS and Linux.

```sh
npm run build                # cargo build --release -> core/target/release/eve
cargo install --path core    # or install eve into ~/.cargo/bin, on your PATH
npm install                  # installs and builds the TypeScript SDK, for TypeScript datasets
```

When working on the CLI itself, `cargo run` builds and runs it in one step:

```sh
cargo run --manifest-path core/Cargo.toml -- list -C examples/basic-example-python
npm test                     # cargo test
```

## Run

Run eve inside a project (the directory with its [config](#config) file, or
below it), or point it at one with `-C`:

```sh
eve --help
eve list -C examples/basic-example-python               # datasets and cases eve can see
eve offline execute -C examples/basic-example-python    # seed, run and judge, then print a summary
```

eve runs each dataset in a worker for its language, so that language's SDK
has to be installed where the worker runs:

- **Python:** the interpreter is `$EVE_PYTHON`, else `runtimes.python.command`
  from the config, else the active virtualenv, the nearest `.venv`,
  `uv run python` (if there's a `uv.lock`) or `python3`. Install the SDK there
  (`pip install -e sdks/python`), or point `PYTHONPATH` at `sdks/python`, as
  the Python example's `eve.yml` does.
- **TypeScript:** the runtime is `$EVE_NODE`, else `runtimes.typescript.command`,
  else `node`. The worker imports `@eve/sdk` from the project, which
  `npm install` at the repo root provides for the examples.

## Datasets

```python
dataset = Dataset(
    name="chat",
    offline=ChatRunner(cases=[...]),  # OfflineRunner: runs the system on your cases
    online=ProdChats(),               # OnlineRunner: fetches records from production
    online_judges=[CitesSource()],    # judges `eve online judge` can pick from
)
```

Either half is optional. Cases carry their own judges. Online judges can't need
`expected_output`, because production records have none.

## Commands

```
eve list                  datasets and cases

eve offline seed          set up fixtures          -> seeds.json
eve offline run           run the system           -> outputs/
eve offline judge         score recorded outputs   -> scores/, summary.json
eve offline execute       all three

eve online judge --judge <name> [--since 1h] [--limit 500]
```

Common flags: `-C dir`, `--dataset`, `--case`, `--split`, `--run <id|latest>`.

Each phase reads the previous phase's files, so you can re-judge a run without
re-running it. That means runner output and seed handles must be
JSON-serializable.

## Config

`eve.yml` is found in the current directory (or `-C dir`) or a parent. Paths
are relative to it. It defines each dataset by name and file, and the file must
define a dataset of that name:

```yaml
artifacts: .eve
datasets:
  - name: chat
    path: chat/dataset.py
  - name: search
    path: search/dataset.eval.ts
```

[`core/README.md`](core/README.md#eveyml) covers the rest of its keys.

TypeScript datasets load through Vite, so your `vite.config.ts` applies.

## Results

```
.eve/runs/<id>/
  manifest.json   seeds.json   summary.json
  outputs/<dataset>/<case>.json
  scores/<dataset>/<case>.json
```

- **Scores** are 0 to 1. A `None` score is recorded but doesn't affect pass/fail.
- **PASS** means every score is 1.0. **FAIL** means it ran and scored lower.
  **ERR** means it didn't run or a judge broke.
- **Online runs** report the mean score per judge and never fail.
- **Exit codes:** `0` all passed, `1` failures or errors, `2` eve itself failed.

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
