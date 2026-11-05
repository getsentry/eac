# eve worker protocol, v1

SDK workers and plugins are both processes that speak this protocol. eve
starts each one on first use, in the project root (the directory holding
`eve.yml`), and reuses it for the rest of the command.

The Rust types are in `src/schema/protocol.rs`, and their JSON Schema, which
the SDKs' types are generated from, is in `src/schema/protocol.schema.json`.

## Framing

- eve writes requests to the process's **fd 3** and reads responses from its
  **fd 4**, one JSON object per line.
- stdout and stderr belong to user code, and eve shows them as logs.
- The process's first line on fd 4 is its ready line. After that, each
  response carries the `id` of the request it answers.
- When eve closes fd 3, the process should exit. After 5 seconds eve kills it.

```jsonc
{"protocol": 1, "capabilities": ["seeds", "traces"]}  // ready line: plugins list capabilities, workers send []
{"id": 1, "method": "discover", "params": {...}}      // request
{"id": 1, "result": {...}}                            // response
{"id": 1, "error": {"message": "...", "traceback": "..."}}
```

eve refuses a process whose `protocol` isn't exactly 1. A missing or null
`result` reads as an empty result.

### Environment

| Variable | Set for | Value |
|---|---|---|
| `EVE_WORKER=1` | workers | Tells the worker the CLI started it |
| `EVE_PLUGIN` | plugins | The plugin's name in `eve.yml` |
| `EVE_PLUGIN_CONFIG` | plugins | The plugin's `config` from `eve.yml`, as JSON (`{}` if none) |
| `EVE_ROOT` | both | The project root |
| `EVE_ARTIFACTS` | plugins | The artifacts directory |

## Shared types

```jsonc
// Case
{"name": "get_dsn", "input": {}, "expected_output": {},
 "splits": ["smoke"], "enabled": true,       // disabled cases run only when picked by name or split
 "seeds": [Seed], "judges": ["regex"]}       // judge names are for display; judges run in the worker

// Seed: key is a content hash; seeds sharing one are set up once
{"name": "project", "key": "4d950d98...",
 "cache": true,                              // false: torn down after each run (e.g. the agent mutates it)
 "plugin": "sentry", "params": {}}           // optional: set up by this plugin instead of the worker

// Score: 0..1; null is a diagnostic that doesn't gate pass/fail
{"name": "regex", "score": 1.0, "label": null, "explanation": null, "metadata": {}}

// Metrics: every field optional, default 0
{"input_tokens": 0, "output_tokens": 0, "total_tokens": 0, "cache_read_tokens": 0,
 "cache_write_tokens": 0, "reasoning_tokens": 0, "llm_duration_seconds": 0,
 "llm_calls": 0, "tool_calls": 0, "cost_usd": 0}

// Record: a production run, for online judging
{"id": "run-123", "conversation_id": "abc", "input": {}, "output": {}}
```

## Worker methods

The `dataset` param is always the dataset file's path, relative to the project
root.

### `discover`

Params: `{"path"}`. Imports the dataset file and describes it, with no side
effects beyond the import.

```jsonc
{"name": "chat", "agent": "chat_agent",   // agent: optional, the production agent, for traces
 "offline": {                             // absent if the dataset has no offline runner
   "cases": [Case],
   "comparisons": [{"name": "models", "split": null,
                    "arms": [{"name": "small", "args": {}}, {"name": "big", "args": {"model": "big"}}]}],
   "sharding": {"cases_per_shard": 20, "max_shards": 8},
   "args_schema": {}},                    // JSON Schema of the runner's args, for `eve catalog`
 "online": {"judges": ["polite"], "args_schema": {}}}   // absent if no online runner
```

### `args.validate`

Params: `{"dataset", "mode": "offline"|"online", "args", "judges"?, "judge_args"?}`.
eve calls this before setting anything up, with `--args` (and for online runs,
the chosen judges and `--judge-args`).

- Return an error to reject them.
- Return `{"args": {...}}` with defaults filled in. Those are the args eve
  records and sends to the runner.

### `seed.setup` / `seed.teardown`

- `seed.setup` takes `{"dataset", "seed"}` and returns `{"handle": {...}}`.
  The handle must be JSON: later phases read it back from `seeds.json`.
- `seed.teardown` takes `{"dataset", "seed", "handle"}`.

eve sends these only for seeds without a `plugin`.

### `case.execute`

Params: `{"dataset", "case", "seeds": {name: handle}, "args", "conversation_id"}`.

- Tag the agent run with `conversation_id`, so the traces plugin can find it.
- Return `{"output": {...}, "conversation_id"?, "metrics"?}`. A returned
  `conversation_id` replaces eve's, if the agent used its own.

### `case.judge`

Params: `{"dataset", "case", "output", "error"?, "seeds": {name: handle}, "conversation"?}`.
`conversation` is the agent trace from the traces plugin, when there is one.
Returns `{"scores": [Score]}`.

### `online.fetch`

Params: `{"dataset", "since", "until", "limit", "args"}`. `since` and `until`
are RFC 3339 times. Return at most `limit` records from that window:
`{"records": [Record]}`.

### `online.judge`

Params: `{"dataset", "record", "judges", "judge_args"?, "conversation"?}`.
Score the record with the named online judges. Returns `{"scores": [Score]}`.

## Plugin methods

A plugin declares capabilities in its ready line. eve checks them before a
run starts and only sends methods for capabilities the plugin declared.

| Capability | `eve.yml` | Methods |
|---|---|---|
| `seeds` | used by seeds with `"plugin": "<name>"` | `seed.setup`, `seed.teardown`, with the same params as the worker's |
| `seed_store` | `seed_store: <name>` | `seed_store.get {seed}` → `{"handle": {...} or null}`, `seed_store.put {seed, handle}`, `seed_store.delete {seed}` |
| `traces` | `traces: <name>` | `trace.fetch {conversation_id, dataset, agent?, case, started_at?, ended_at?}` → `{"trace": any or null, "metrics"?}` |
| `upload` | `upload: <name>` or a list | `run.upload {run_id, run_dir, manifest, summary, results}` → `{"url"?}` |

- **Seed lifecycle:**
  - A cached seed (`cache: true`, the default) is looked up in
    `<artifacts>/seed-cache.json` first, then in the seed store. Only if
    neither has it is the seed set up; the handle then goes into both.
  - Cached seeds outlive runs. `eve offline prune` tears them all down and
    deletes them from the store.
  - Uncached seeds are set up for each run and torn down after it.
- **Traces** are fetched during the judge phase, once per case, and saved
  under `traces/` in the run so a re-judge doesn't fetch them again. A null
  trace means none was found. The trace's metrics replace the runner's in the
  results.
- **Upload** happens after every judge phase unless `--no-upload` is passed;
  `eve upload` sends a judged run again. `results` holds one entry per
  dataset in seer's `RunResult` shape. eve prints the returned `url`.
