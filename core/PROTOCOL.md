# eac worker protocol, v1

SDK workers and providers are both processes that speak this protocol. eac
starts each one on first use, in the project root (the directory holding
`eac.yml`), and reuses it for the rest of the command.

The Rust types are in `src/schema/protocol.rs`, and their JSON Schema, which
the SDKs' types are generated from, is in `src/schema/protocol.schema.json`.

## Framing

- eac writes requests to the process's **fd 3** and reads responses from its
  **fd 4**, one JSON object per line.
- stdout and stderr belong to user code, and eac shows them as logs.
- The process's first line on fd 4 is its ready line. After that, each
  response carries the `id` of the request it answers.
- When eac closes fd 3, the process should exit. After 5 seconds eac kills it.

```jsonc
{"protocol": 1, "capabilities": ["agent_trace"]}     // ready line: a provider declares its kind, workers send []
{"id": 1, "method": "discover", "params": {...}}      // request
{"id": 1, "result": {...}}                            // response
{"id": 1, "error": {"message": "...", "traceback": "..."}}
```

eac refuses a process whose `protocol` isn't exactly 1. A missing or null
`result` reads as an empty result.

### Environment

| Variable | Set for | Value |
|---|---|---|
| `EAC_WORKER=1` | workers | Tells the worker the CLI started it |
| `EAC_PROVIDER` | providers | Its kind: `seed_cache`, `agent_trace` or `result_upload` |
| `EAC_PROVIDER_PATH` | providers | Its `path` from `eac.yml`, a reference to its code |
| `EAC_PROVIDER_CONFIG` | providers | Its `config` from `eac.yml`, with `${VAR}`s read, as JSON (`{}` if none) |
| `EAC_ROOT` | both | The project root |
| `EAC_ARTIFACTS` | providers | The artifacts directory |

Both also get `.env`'s variables, from next to `eac.yml`, under the real
environment and the runtime's `env` from `eac.yml`.

## Shared types

```jsonc
// Case
{"name": "get_dsn", "input": {}, "expected_output": {},
 "splits": ["smoke"], "enabled": true,       // disabled cases run only when picked by name or split
 "seeds": [Seed], "judges": ["regex"]}       // judge names are for display; judges run in the worker

// Seed: key is a content hash; seeds sharing one are set up once
{"name": "project", "key": "4d950d98...",
 "cache": true}                              // false: torn down after each run (e.g. the agent mutates it)

// DatasetRef: where a dataset's code is, as its dataset.yml points at it.
// References are "module.path:attr", or "./file.py:attr" relative to the
// project root: eac rewrites a dataset.yml's ./file references to be.
{"name": "chat", "mode": "offline",
 "runner": "evals.chat.runner:Runner",       // an OfflineRunner or OnlineRunner: a class or an instance
 "cases": "evals.chat.cases:CASES",          // offline: a sequence of Cases
 "judges": [{"name": "polite", "path": "evals.chat.judges:Polite"}]}   // online: named judges

// Score: 0..1; null is a diagnostic that doesn't gate pass/fail
{"name": "regex", "score": 1.0, "label": null, "explanation": null, "metadata": {},
 "llm_judge_metrics": Metrics}               // optional: what an LLM judge spent on this score

// Metrics: every field optional, default 0
{"input_tokens": 0, "output_tokens": 0, "total_tokens": 0, "cache_read_tokens": 0,
 "cache_write_tokens": 0, "reasoning_tokens": 0, "llm_duration_seconds": 0,
 "llm_calls": 0, "tool_calls": 0, "cost_usd": 0}

// Record: a production run, for online judging
{"id": "run-123", "conversation_id": "abc", "input": {}, "output": {}}
```

## Worker methods

The `dataset` param is always a DatasetRef, so a worker can import the
dataset in any phase, whichever process it runs in.

### `discover`

Params: `{"dataset"}`. Imports the dataset's code and describes what only the
code knows, with no side effects beyond the import. The dataset.yml says the
rest: the name, agent, comparisons, shard config and online judges.

```jsonc
{"cases": [Case],                          // offline: every case
 "args_schema": {},                        // optional: JSON Schema of the runner's args, for `eac catalog`
 "judge_args_schemas": {"llm_judge": {}}}  // JSON Schema of each judge's args, for judges that take any
```

### `args.validate`

Params: `{"dataset", "mode": "offline"|"online", "args", "judges"?, "judge_args"?}`.
eac calls this before setting anything up, with `--args` and `--judge-args`.
`judges` is an online run's chosen judges, or the judges a comparison scores
every case with; check that those can be built.

- `judge_args` is keyed by judge name, e.g. `{"llm_judge": {"rubric_file": "r.md"}}`.
  Check the entries for this dataset's judges and ignore the rest: one run's
  `--judge-args` cover all its datasets, and eac itself rejects names no
  dataset uses.
- Return an error to reject them.
- Return `{"args": {...}}` with defaults filled in. Those are the args eac
  records and sends to the runner.

### `seed.setup` / `seed.teardown`

- `seed.setup` takes `{"dataset", "seed"}` and returns `{"handle": {...}}`.
  The handle must be JSON: later phases read it back from `seeds.json`.
- `seed.teardown` takes `{"dataset", "seed", "handle"}`.

### `case.execute`

Params: `{"dataset", "case", "seeds": {name: handle}, "args", "conversation_id"}`.

- Tag the agent run with `conversation_id`, so an agent trace provider can find it.
- Return `{"output": {...}, "conversation_id"?, "metrics"?}`. A returned
  `conversation_id` replaces eac's, if the agent used its own.

### `case.judge`

Params: `{"dataset", "case", "judges"?, "output", "error"?, "seeds": {name: handle}, "conversation"?, "judge_args"?}`.
`judges`, when given, names the judges to score with instead of the case's
own, like a comparison's: build each from the class of the case judges with
that name. `conversation` is the agent trace from an agent trace provider,
when there is one. `judge_args` is `--judge-args`, keyed by judge name.
Returns `{"scores": [Score]}`.

### `online.fetch`

Params: `{"dataset", "since", "until", "limit", "args"}`. `since` and `until`
are RFC 3339 times. Return at most `limit` records from that window:
`{"records": [Record]}`.

### `online.judge`

Params: `{"dataset", "record", "judges", "judge_args"?, "conversation"?}`.
Score the record with the online judges named, by their names in the
DatasetRef, configured by `judge_args` (keyed by those names). Returns
`{"scores": [Score]}`.

## Provider methods

eac starts a process for each provider entry; the Python SDK's
`python -m eac.plugin` imports it from `$EAC_PROVIDER_PATH`. The process
declares its kind as its one capability, which eac checks before a run
starts, and answers that kind's methods.

| Capability | `eac.yml` | Methods |
|---|---|---|
| `seed_cache` | `offline.seed_cache_provider`, in `eac.yml` or a `dataset.yml` | `seed_cache.get {dataset, seed}` → `{"handle": {...} or null}`, `seed_cache.put {dataset, seed, handle}`, `seed_cache.delete {dataset, seed}`, `seed_cache.list {}` → `{"seeds": [{dataset, seed, handle}]}`. `dataset` is the dataset's name |
| `agent_trace` | `agent_trace_provider`, under `offline` or `online`, in `eac.yml` or a `dataset.yml` | `agent_trace.fetch {conversation_id, dataset, agent?, case, started_at?, ended_at?}` → `{"trace": any or null, "metrics"?}` |
| `result_upload` | `result_upload_provider`, under `offline` or `online`, in `eac.yml` or a `dataset.yml` | `result_upload.upload {run_id, run_dir, manifest, summary, results}` → `{"url"?}` |

- **Seed lifecycle:**
  - A cached seed (`cache: true`, the default) is looked up in
    `<artifacts>/seed-cache.json` first, then in each seed cache provider in
    order. Only if none has it is the seed set up; the handle then goes into
    the local cache and every provider.
  - Cached seeds outlive runs. `eac offline prune` tears down the ones no
    case in any `dataset.yml` uses anymore, from the local cache and the
    providers' lists, and deletes them from every provider; `--all` tears
    down every one.
  - Uncached seeds are set up for each run and torn down after it.
- **Traces** are fetched during the judge phase, once per case, from each
  agent trace provider in order until one has it, and saved under `traces/`
  in the run so a re-judge doesn't fetch them again. A null trace means that
  provider has none. The trace's metrics replace the runner's in the results.
- **Upload** happens after every judge phase unless `--no-upload` is passed;
  `eac upload` sends a judged run again. Each result upload provider the
  run's datasets use gets the run with just those datasets: `manifest`,
  `summary` and `results` are cut down to them. `results` holds one entry per
  dataset in seer's `RunResult` shape. eac prints each returned `url`.
- **Off:** a provider whose `config` needs a `${VAR}` that isn't set isn't
  started, and eac says so once per command.
