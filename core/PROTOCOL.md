# eac worker protocol, v1

SDK workers and providers are processes that speak this protocol. eac starts
each one on first use, in the project root next to `eac.yml`, and reuses it
for the rest of the command. A worker gets one request at a time, so it never
has to answer two at once. To run a dataset's cases concurrently, eac starts
several workers for its runtime. Workers share no state, and each imports the
dataset's code itself.

The Rust types are in `src/schema/`. Their JSON Schema is in
`src/schema/protocol.schema.json`, and the SDKs' types are generated from it.

## Framing

- eac writes requests to the process's **fd 3** and reads responses from its
  **fd 4**, one JSON object per line.
- stdout and stderr belong to user code, and eac shows them as logs.
- The process's first line on fd 4 is its ready line. After that, each
  response carries the `id` of the request it answers.
- When eac closes fd 3, the process should exit. After 5 seconds eac kills it.

```jsonc
{"protocol": 1, "capabilities": ["agent_trace"],     // ready line: a provider declares its kind, workers send []
 "credentials": [Credential]}                         // optional: what a provider needs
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

Both also get the variables in the `.env` next to `eac.yml`, unless the real
environment or the runtime's `env` in `eac.yml` sets them.

## Shared types

```jsonc
// Case
{"name": "get_dsn", "input": {}, "expected_output": {},
 "splits": ["smoke"], "enabled": true,       // disabled cases run only when picked by name or split
 "seeds": [Seed], "judges": ["regex"]}       // judge names are for display; judges run in the worker

// Seed: key is a content hash, and seeds with the same key are set up once
{"name": "project", "key": "4d950d98...",
 "cache": true,                              // false: torn down after each run (e.g. the agent mutates it)
 "credentials": [Credential]}                // optional: what setting it up and tearing it down need, children's included

// Credential: a token, CLI login and so on that something needs. The SDK
// rebuilds it from path and fields, and the same path and fields are the
// same credential.
{"path": "evals.auth:GitHub", "fields": {"repo": "getsentry/sentry"},
 "name": "github",                           // for status lines and prompts
 "setup_instructions": "Set GITHUB_TOKEN...",  // optional: shown when it isn't set up
 "manual": false}                            // true: it can only be set up by hand, so eac doesn't offer to log in

// DatasetRef: where a dataset's code is. References are "module.path:attr"
// or "./file.py:attr" relative to the project root. eac rewrites a
// dataset.yml's ./file references to be relative to the root.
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

Params: `{"dataset"}`. Imports the dataset's code and returns what only the
code knows. It should have no side effects beyond the import. The name, agent,
comparisons, shard config and online judges come from the dataset.yml.

```jsonc
{"cases": [Case],                          // offline: every case
 "args_schema": {},                        // optional: JSON Schema of the runner's args, for `eac catalog`
 "judge_args_schemas": {"llm_judge": {}}}  // JSON Schema of each judge's args, for judges that take any
```

### `args.validate`

Params: `{"dataset", "mode": "offline"|"online", "args", "judges"?, "judge_args"?}`.
eac calls this before setting anything up, with `--args` and `--judge-args`.
`judges` is an online run's chosen judges, or the judges a comparison scores
every case with. Check that those can be built.

- `judge_args` is keyed by judge name, e.g. `{"llm_judge": {"rubric_file": "r.md"}}`.
  Check the entries for this dataset's judges and ignore the rest. One run's
  `--judge-args` cover all its datasets, and eac rejects names that no
  dataset uses.
- Return an error to reject them.
- Return `{"args": {...}}` with defaults filled in. Those are the args eac
  records and sends to the runner.
- Also return `"runner_credentials": [Credential]`, what the runner needs with
  these args, and `"judge_credentials": {name: [Credential]}`, what each of
  the run's judges needs. eac records both so later phases can check them.

### `seed.setup` / `seed.teardown`

- `seed.setup` takes `{"dataset", "seed"}` and returns `{"handle": {...}}`.
  The handle must be JSON, since later phases read it back from `seeds.json`.
- `seed.teardown` takes `{"dataset", "seed", "handle"}`.

### `case.execute`

Params: `{"dataset", "case", "seeds": {name: handle}, "args", "conversation_id"}`.

- Tag the agent run with `conversation_id`, so an agent trace provider can find it.
- Return `{"output": {...}, "conversation_id"?, "metrics"?}`. A returned
  `conversation_id` replaces eac's, if the agent used its own.

### `case.judge`

Params: `{"dataset", "case", "judges"?, "output", "error"?, "seeds": {name: handle}, "conversation"?, "judge_args"?}`.
`judges`, when given, names judges to score with instead of the case's own,
as in a comparison. Build each one from the class of the case's judge with
that name. `conversation` is the agent trace from an agent trace provider,
when there is one. `judge_args` is `--judge-args`, keyed by judge name.
Returns `{"scores": [Score]}`.

### `online.fetch`

Params: `{"dataset", "since", "until", "limit", "args"}`. `since` and `until`
are RFC 3339 times. Returns `{"records": [Record]}`, at most `limit` of them,
from that window.

### `online.judge`

Params: `{"dataset", "record", "judges", "judge_args"?, "conversation"?}`.
Score the record with the named online judges. The names are the ones in the
DatasetRef, and `judge_args` is keyed by them. Returns `{"scores": [Score]}`.

### `credentials.check` / `credentials.login`

These take no `dataset`. Before each phase, eac sends `credentials.check
{"credentials": [Credential]}` with every distinct credential the phase needs,
and the worker returns `{"authenticated": [bool]}` in the same order. Check
them at once, and report one that fails to check as not set up. eac skips
this when `$CI` is set.

For each one that isn't set up, eac may send `credentials.login
{"credential"}`: when it asks on a terminal and the user agrees, or from
`eac auth`. It starts a separate worker for this with the terminal as its
stdin and stderr, and its stdout going to eac's stderr, so login can prompt or
run a command like `gh auth login`. Return `{"env": {...}}` with any
variables the credential needs, or an error saying why login failed. After its
logins, eac restarts the running workers and providers so they get the
variables, which win over the real environment, then checks those credentials
again. It saves the variables of the ones that pass to
`<artifacts>/credentials/saved.json`, which every later command loads ahead of
the real environment and `.env`.

## Provider methods

eac starts a process for each provider entry. The Python SDK's
`python -m eac.plugin` imports the provider from `$EAC_PROVIDER_PATH`. The
process declares its kind as its one capability and answers that kind's
methods. eac checks the kind before a run starts.

A provider whose `config` needs a `${VAR}` that isn't set isn't started, and
eac says so once per command. A provider can list the credentials it needs in
its ready line, and eac checks them before the phases that use it.

Each kind is configured in `eac.yml` or a `dataset.yml`:

| Capability | Key | Methods |
|---|---|---|
| `seed_cache` | `offline.seed_cache_provider` | `seed_cache.get {dataset, seed}` → `{"handle": {...} or null}`, `seed_cache.put {dataset, seed, handle}`, `seed_cache.delete {dataset, seed}`, `seed_cache.list {}` → `{"seeds": [{dataset, seed, handle}]}`. `dataset` is the dataset's name |
| `agent_trace` | `agent_trace_provider`, under `offline` or `online` | `agent_trace.fetch {conversation_id, dataset, agent?, case, started_at?, ended_at?}` → `{"trace": any or null, "metrics"?}` |
| `result_upload` | `result_upload_provider`, under `offline` or `online` | `result_upload.upload {run_id, run_dir, manifest, summary, results}` → `{"url"?}` |

### Seeds

- A cached seed (`cache: true`, the default) is looked up in
  `<artifacts>/seed-cache.json` first, then in each seed cache provider in
  order. Only if none has it is the seed set up. The handle then goes into the
  local cache and every provider.
- Cached seeds outlive runs. `eac offline prune` gathers them from the local
  cache and the providers' lists, tears down the ones no case in any
  `dataset.yml` uses anymore, and deletes them from every provider. `--all`
  tears down every one.
- Uncached seeds are set up for each run and torn down after it.

### Traces

In the judge phase, eac fetches each case's trace once, asking each agent
trace provider in order until one has it. A null trace means that provider
has none. Traces are saved under `traces/` in the run, so a re-judge doesn't
fetch them again. The trace's metrics replace the runner's in the results.

### Uploads

eac uploads after every judge phase unless `--no-upload` is passed, and
`eac upload` sends a judged run again. Each result upload provider gets the
run cut down to the datasets that use it, in `manifest`, `summary` and
`results`. `results` holds one entry per dataset in seer's `RunResult` shape.
eac prints each returned `url`.
