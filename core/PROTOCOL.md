# eac protocol, v1

The `eac` CLI never runs eval code itself. It starts SDK worker processes and sends them work over the small JSON protocol described here. If you're writing an SDK for a new language, this is everything your workers need to speak. If you just want to write evals, see the [SDK's README](../sdks/python/README.md) instead.

The protocol is defined by the Rust types in [`src/schema/`](src/schema). `make generate` writes their JSON Schema to `src/schema/protocol.schema.json`, and each SDK's types are generated from that file.

## How it works

Workers (`python -m eac.worker`) import the user's datasets and do the real work: setting up seeds, running cases and judging outputs. Connections to outside services, like a seed cache shared between machines or a source of agent traces, are methods on the user's seeds and judges, so the worker calls them too.

eac starts each worker the first time it's needed, in the project root next to `eac.yml`, and reuses it for the rest of the command.

**One request at a time.** 

eac only sends a process its next request once it has answered the last one, so neither the SDK nor the user's code ever handles concurrent calls. To run a dataset's cases in parallel, eac starts several workers for the runtime instead. Workers share no state, and each one imports the dataset's code itself.

**Pipes.** 

eac writes requests to the process's **fd 3** and reads responses from its **fd 4**, one JSON object per line. That leaves stdout and stderr to user code, and eac prints them as logs.

**Ready line.** 

The first line a process writes to fd 4 is its ready line, which says which protocol version it speaks. After that, every response carries the `id` of the request it answers.

```jsonc
{"protocol": 1}                                       // ready line
{"id": 1, "method": "discover", "params": {...}}      // request
{"id": 1, "result": {...}}                            // response
{"id": 1, "error": {"message": "...", "traceback": "..."}}
```

eac refuses a process whose `protocol` isn't exactly 1. A missing or null `result` reads as an empty result.

**Shutting down.** 

When eac is done with a process it closes fd 3, and the process should exit. If it hasn't exited after 5 seconds, eac kills it.

### Environment

eac sets these variables for the workers it starts:

| Variable | Value |
|---|---|
| `EAC_WORKER=1` | Tells the worker the CLI started it |
| `EAC_ROOT` | The project root |

Workers also get the variables in the `.env` next to `eac.yml`, unless the real environment, saved credentials or the runtime's `env` in `eac.yml` already set them.

## What each command sends

Each phase sends its own methods, so a worker only needs to answer the ones for the phases it's used in:

```
offline seed       discover → args.validate → seed.setup
offline collect    case.execute
offline judge      case.judge
offline run        all three phases, then seed.teardown for uncached seeds (compare does the same for each arm)
offline prune      discover → seed.teardown
online collect     discover → args.validate → online.fetch
online judge       args.validate → online.judge
list, catalog      discover
auth               discover → args.validate → credentials.check → credentials.login
```

Before each phase, eac also sends `credentials.check` for what the phase needs, and `credentials.login` if the user agrees to log in. The [credentials](#credentialscheck--credentialslogin) section covers both.

## Shared types

These types show up in the params and results of many methods:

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

The `dataset` param is always a DatasetRef. Every method that needs a dataset gets one, so any worker can import the dataset in any phase, even if a different process handled the phase before.

### `discover`

Params: `{"dataset"}`.

Imports the dataset's code and returns what only the code knows. It shouldn't have side effects beyond the import. Everything else, like the name, agent, comparisons, shard config and online judges, comes from the `dataset.yml`.

```jsonc
{"cases": [Case],                          // offline: every case
 "args_schema": {},                        // optional: JSON Schema of the runner's args, for `eac catalog`
 "judge_args_schemas": {"llm_judge": {}}}  // JSON Schema of each judge's args, for judges that take any
```

### `args.validate`

Params: `{"dataset", "mode": "offline"|"online", "args", "judges"?, "judge_args"?}`.

eac calls this with `--args` and `--judge-args` before setting anything up, so bad args fail early. `judges` is an online run's chosen judges, or the judges a comparison scores every case with. Check that those can be built.

- `judge_args` is keyed by judge name, e.g. `{"llm_judge": {"rubric_file": "r.md"}}`. Check the entries for this dataset's judges and ignore the rest. One run's `--judge-args` cover all its datasets, and eac itself rejects names that no dataset uses.
- Return an error to reject the args.
- Return `{"args": {...}}` with defaults filled in. Those are the args eac records and sends to the runner.
- Also return `"runner_credentials": [Credential]`, what the runner needs with these args, and `"judge_credentials": {name: [Credential]}`, what each of the run's judges needs. eac records both so later phases can check them.

### `seed.setup` / `seed.teardown`

- `seed.setup` takes `{"dataset", "seed"}` and returns `{"handle": {...}}`. The handle must be JSON, since later phases read it back from `seeds.json`.
- `seed.teardown` takes `{"dataset", "seed", "handle"}`.

eac keeps cached seeds (`cache: true`) in `<artifacts>/seed-cache.json` and only sends `seed.setup` for one it doesn't have there. A seed can also have a cache of its own, shared between machines, like a bucket:

- In `seed.setup` for a cached seed, look the seed's `key` up in its own cache first. If it's there, return `{"handle": {...}, "from_cache": true}` without setting anything up. Otherwise set it up and save the handle to its cache. A cache that fails to load or save should only warn.
- In `seed.teardown` for a cached seed, remove `key` from its own cache before tearing the seed down, and fail without tearing it down if that fails, so no machine loads a fixture that's gone. `key` is the one the seed was set up with, which may not be the seed's current key, as when pruning.

`eac offline prune` tears down the seeds in eac's local seed cache that no case uses. Seeds in a seed's own cache that no machine has locally are the seed's to clean up.

### `case.execute`

Params: `{"dataset", "case", "seeds": {name: handle}, "args", "conversation_id"}`.

Runs the system under test on one case.

- Tag the agent run with `conversation_id`, so a judge can fetch its trace later.
- Return `{"output": {...}, "conversation_id"?, "metrics"?}`. If the agent used its own conversation id, return it and it replaces eac's.

### `case.judge`

Params: `{"dataset", "case", "judges"?, "output", "error"?, "seeds": {name: handle}, "judge_args"?, "trace"?, "conversation_id"?, "agent"?, "started_at"?, "ended_at"?}`.

Scores one case's output and returns `{"scores": [Score]}`.

- `judges`, when given, names judges to score with instead of the case's own, as in a comparison. Build each one from the class of the case's judge with that name.
- `judge_args` is `--judge-args`, keyed by judge name.
- `trace` is the case's agent trace, if an earlier judge phase saved one.

**Agent traces.** Without a `trace`, the judges may fetch the agent run's trace, looking it up by `conversation_id`, the dataset's `agent` and when the case ran (`started_at` and `ended_at`, RFC 3339). Give every judge the same trace, and return it as `"trace"`, with the LLM usage it records as `"trace_metrics"` (a Metrics). eac saves it under `traces/` in the run and sends it back as `trace` when the run is judged again. Its metrics replace the ones `case.execute` returned. A failed fetch should only warn, since judges can run without a trace.

### `online.fetch`

Params: `{"dataset", "since", "until", "limit", "args"}`.

Returns `{"records": [Record]}`, the production records from the window between `since` and `until` (both RFC 3339 times), at most `limit` of them.

### `online.judge`

Params: `{"dataset", "record", "judges", "judge_args"?, "trace"?, "agent"?}`.

Scores the record with the named online judges and returns `{"scores": [Score]}`. The names are the ones in the DatasetRef, and `judge_args` is keyed by them. Agent traces work as in `case.judge`, looked up by the record's `conversation_id`, and records have no run times.

### `credentials.check` / `credentials.login`

These are the only methods that don't take a `dataset`.

**Checking.** 

Before each phase, eac sends `credentials.check {"credentials": [Credential]}` with every distinct credential the phase needs. Return `{"authenticated": [bool]}` in the same order. Check them all at once, and report any that fail to check as not set up. eac skips this when `$CI` is set.

**Logging in.** 

For each credential that isn't set up, eac may send `credentials.login {"credential"}`, either when the user agrees to log in on a terminal or from `eac auth`. eac starts a separate worker for this with the terminal as its stdin and stderr, and its stdout going to eac's stderr, so login can prompt or run a command like `gh auth login`.

Return `{"env": {...}}` with any variables the credential needs, or an error saying why login failed.

After its logins, eac restarts the running workers so they get the new variables, which win over the real environment, then checks those credentials again. The variables of the ones that pass are saved to `<artifacts>/credentials/saved.json`, and every later command loads them ahead of the real environment and `.env`.
