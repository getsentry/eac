# eac protocol, v1

The `eac` CLI never runs eval code itself. It starts SDK worker processes and sends them work over the small JSON protocol described here. If you're writing an SDK for a new language, this is everything your workers need to speak. If you just want to write evals, see the [SDK's README](../sdks/python/README.md) instead.

The protocol is defined by the Rust types in [`src/schema/`](src/schema). `make generate` writes their JSON Schema to `src/schema/protocol.schema.json`, and each SDK's types are generated from that file.

## How it works

Workers (`python -m eac.worker`) import the user's datasets and do the real work: setting up seeds, running cases and judging outputs. Connections to outside services, like a seed cache shared between machines or where agent traces are fetched from, live in the user's seeds and runners, so the worker calls them too.

eac starts each worker the first time it's needed, in the project root, and reuses it for the rest of the command.

**One request at a time.** 

eac only sends a process its next request once it has answered the last one, so neither the SDK nor the user's code ever handles concurrent calls. To run a dataset's cases in parallel, eac starts several workers for the runtime instead. Workers share no state, and each one imports the dataset's code itself.

**Pipes.** 

eac writes requests to the process's **fd 3** and reads responses from its **fd 4**, one JSON object per line. That leaves stdout and stderr to user code, and eac prints them as logs.

**Ready line.** 

The first line a process writes to fd 4 is its ready line, which says which protocol version it speaks. It can also give the SDK's language and version, so eac can say when a newer release is out. After that, every line is the response to the request eac just sent, carrying that request's `id`. eac stops with an error on any other line.

```jsonc
{"protocol": 1, "sdk": {"language": "Python", "version": "0.0.1"}}   // ready line
{"id": 1, "method": "discover", "params": {...}}                  // request
{"id": 1, "result": {...}}                                        // response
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

Workers also get the variables in the `.env` in the project root, unless the real environment, saved credentials or the runtime's `env` in `eac.yml` already set them.

## What each command sends

Each phase sends its own methods, so a worker only needs to answer the ones for the phases it's used in:

```
offline seed       discover → args.validate → seed.setup
offline execute    case.run
offline judge      case.judge
offline run        all three phases, then seed.teardown for uncached seeds (compare does the same for each arm)
offline prune      discover → seed.teardown
online execute     discover → args.validate → online.execute
online judge       args.validate → online.judge
list               discover
```

Before each phase, eac also sends `credentials.check` for what the phase needs, and `credentials.login` if the user agrees to log in. The [credentials](#credentialscheck--credentialslogin) section covers both.

## Shared types

These types show up in the params and results of many methods:

```jsonc
// Case: an offline case, or a production run collected for online judging
{"name": "get_dsn", "input": {}, "expected_output": {},
 "run_results": {}, "conversation_id": "abc", // what the system produced: set by online.execute, and by eac when judging
 "splits": ["smoke"], "enabled": true,       // disabled cases run only when picked by name or split
 "seeds": [Seed], "judges": ["regex"]}       // judge names are for display; judges run in the worker

// Seed: key is a content hash, and seeds with the same key are set up once
{"name": "project", "key": "4d950d98...",
 "cache": true,                              // false: torn down after each run (e.g. the agent mutates it)
 "credentials": [Credential]}                // optional: what setting it up and tearing it down need

// Credential: a token, CLI login and so on that something needs. The SDK
// rebuilds it from path and fields, and the same path and fields are the
// same credential.
{"path": "evals.auth:GitHub", "fields": {"repo": "getsentry/sentry"},
 "name": "github",                           // for status lines and prompts
 "manual": false}                            // true: it can only be set up by hand, so eac doesn't offer to log in

// DatasetRef: where a dataset's code is. References are "module.path:attr"
// or "./file.py:attr" relative to the project root. eac rewrites a
// dataset.yml's ./file references to be relative to the root.
{"name": "chat", "mode": "offline",
 "runner": "evals.chat.runner:Runner",       // an OfflineRunner or OnlineRunner: a class or an instance
 "cases": "evals.chat.cases:CASES",          // offline: a sequence of Cases
 "judges": [{"name": "polite", "path": "evals.chat.judges:Polite"}]}   // online: named judges

// Score: 0..1; null is a diagnostic that doesn't gate pass/fail
{"name": "regex", "score": 1.0, "explanation": null, "metadata": {},
 "llm_judge_metrics": Metrics,               // optional: what an LLM judge spent on this score
 "error": "TimeoutError: ..."}               // optional: why the judge raised instead of scoring, which errors the case

// Metrics: every field optional, default 0
{"input_tokens": 0, "output_tokens": 0, "total_tokens": 0, "cache_read_tokens": 0,
 "cache_write_tokens": 0, "reasoning_tokens": 0, "llm_duration_seconds": 0,
 "llm_calls": 0, "tool_calls": 0, "cost_usd": 0}

// Window: the production runs to collect, from since up to until (RFC 3339)
{"since": "2026-11-19T11:00:00Z", "until": "2026-11-19T12:00:00Z", "limit": 500, "sample_rate": 0.1}

```

## Worker methods

The `dataset` param is always a DatasetRef. Every method that needs a dataset gets one, so any worker can import the dataset in any phase, even if a different process handled the phase before.

### `discover`

Params: `{"dataset"}`.

Imports the dataset's code and returns what only the code knows. It shouldn't have side effects beyond the import. Everything else, like the name, comparisons and online judges, comes from the `dataset.yml`.

```jsonc
{"cases": [Case]}                          // offline: every case; online: nothing
```

### `args.validate`

Params: `{"dataset", "mode": "offline"|"online", "args", "judges"?, "judge_args"?}`.

eac calls this before setting anything up. `judges` is an online run's chosen judges, or the judges a comparison scores every case with. Check that those can be built.

- Return `"runner_credentials": [Credential]`, what the runner needs, and `"judge_credentials": {name: [Credential]}`, what each of the run's judges needs. eac records both so later phases can check them.
- `args` is `--args` and `judge_args` is `--judge-args`, keyed by judge name, e.g. `{"llm_judge": {"rubric_file": "r.md"}}`. eac records them as given and sends them on to the runner and judges, and rejects judge names that no dataset uses. An SDK may return an error to reject them, but doesn't have to check them.

### `seed.setup` / `seed.teardown`

- `seed.setup` takes `{"dataset", "seed"}` and returns `{"seed_results": {...}}`, whatever the seed's setup returned. It must be JSON, since later phases read it back from `seeds.json`.
- `seed.teardown` takes `{"dataset", "seed", "seed_results"}`.

eac keeps cached seeds (`cache: true`) in `<artifacts>/seed-cache.json` and only sends `seed.setup` for one it doesn't have there. A seed can also have a cache of its own, shared between machines, like a bucket:

- In `seed.setup` for a cached seed, look the seed's `key` up in its own cache first. If it's there, return `{"seed_results": {...}, "from_cache": true}` without setting anything up. Otherwise set it up and save its results to its cache. A cache that fails to load or save should only warn.
- In `seed.teardown` for a cached seed, remove `key` from its own cache before tearing the seed down, and fail without tearing it down if that fails, so no machine loads a fixture that's gone. `key` is the one the seed was set up with, which may not be the seed's current key, as when pruning.

`eac offline prune` tears down the seeds in eac's local seed cache that no case uses. Seeds in a seed's own cache that no machine has locally are the seed's to clean up.

### `case.run`

Params: `{"dataset", "case", "seed_results": {name: seed_results}, "args", "conversation_id"}`.

Runs the system under test on one case.

- Tag the agent run with `conversation_id`.
- Return `{"run_results": {...}, "trace": AgentTrace, "conversation_id"?}`. If the agent used its own conversation id, return it and it replaces eac's.

**Agent traces.** Every case has the agent's trace, which `case.run` and `online.execute` return with its run results. It's the run's OpenTelemetry spans, with the attributes of the [GenAI semantic conventions](https://github.com/open-telemetry/semantic-conventions-genai/tree/v0.1.0):

```jsonc
{"spans": [
  {"span_id": "a1", "name": "invoke_agent triage",
   "attributes": {"gen_ai.operation.name": "invoke_agent", "gen_ai.agent.name": "triage"}},
  {"span_id": "b2", "parent_span_id": "a1", "name": "chat gpt-6",
   "start_time": "2026-12-01T10:00:00Z", "end_time": "2026-12-01T10:00:02Z",   // RFC 3339, optional
   "attributes": {"gen_ai.operation.name": "chat",
                  "gen_ai.input.messages": "[...]", "gen_ai.output.messages": "[...]",   // JSON strings, as OpenTelemetry records them
                  "gen_ai.usage.input_tokens": 1200, "gen_ai.usage.output_tokens": 40}},
  {"span_id": "c3", "parent_span_id": "a1", "name": "execute_tool search_issues",
   "attributes": {"gen_ai.operation.name": "execute_tool", "gen_ai.tool.name": "search_issues"}}
]}
```

A span whose operation failed has Otel's status, `"status": {"code": "error", "message": "timed out"}`.

eac checks each span has a `span_id` and `name`, that times are RFC 3339, that a status has one of those codes, and that the GenAI attributes of agent, model call and tool call spans have the types the [registry](https://github.com/open-telemetry/semantic-conventions-genai/blob/main/docs/gen-ai/registry/README.md#attributes) gives them, and saves the trace with the case's output. A case whose trace isn't valid errors, saying where, and isn't judged. Token counts may be numbers or numeric strings. Other fields and attributes are kept.

The case's `llm_metrics` are the LLM usage its model call spans record, those whose `gen_ai.operation.name` is `chat`, `generate_content` or `text_completion`:

- `gen_ai.usage.input_tokens`, `output_tokens`, `cache_read.input_tokens`, `cache_write.input_tokens` and `reasoning.output_tokens`.
- Cost from Sentry's `gen_ai.cost.total_tokens`, in USD, since OpenTelemetry records none.
- `llm_calls` counts them, and `llm_duration_seconds` adds up their durations.
- `tool_calls` counts `execute_tool` spans.

Other spans, like `invoke_agent`, often total their children's usage, so they aren't counted.

### `case.judge`

Params: `{"dataset", "case", "judges"?, "seed_results": {name: seed_results}, "judge_args"?, "trace"}`.

Scores one case's run results and returns `{"judge_results": [Score]}`.

- A judge that raises gets a Score with its `error` and no `score`.
- `case` carries its `run_results` and `conversation_id`. A case whose runner failed isn't judged.
- `judges`, when given, names judges to score with instead of the case's own, as in a comparison. Build each one from the class of the case's judge with that name.
- `judge_args` is `--judge-args`, keyed by judge name.
- `trace` is the case's agent trace, from `case.run`. Give it to every judge.

### `online.execute`

Params: `{"dataset", "window", "args"}`.

Returns `{"cases": [Case]}`, at most `limit` of the window's runs. Each case has its `run_results`, its `trace`, and its `conversation_id` if it has one.

Return only sampled runs: those whose id's SHA-256 has its first 8 bytes, as a big-endian integer, below `sample_rate × 2^64`. SDKs should give runners a helper for this, so every SDK picks the same runs.

### `online.judge`

Params: `{"dataset", "case", "judges", "judge_args"?, "trace"}`.

Scores a collected case, with its `run_results` and `conversation_id`, with the named online judges and returns `{"judge_results": [Score]}`. The names are the ones in the DatasetRef, and `judge_args` is keyed by them. Judge errors and traces work as in `case.judge`.

### `credentials.check` / `credentials.login`

These are the only methods that don't take a `dataset`.

**Checking.** 

Before each phase, eac sends `credentials.check {"credentials": [Credential]}` with every distinct credential the phase needs. Return `{"authenticated": [bool]}` in the same order. Check them all at once, and report any that fail to check as not set up. eac skips this when `$CI` is set.

**Logging in.** 

For each credential that isn't set up, eac may send `credentials.login {"credential"}`, when the user agrees to log in on a terminal. eac starts a separate worker for this with the terminal as its stdin and stderr, and its stdout going to eac's stderr, so login can prompt or run a command like `gh auth login`.

Return `{"env": {...}}` with any variables the credential needs, or an error saying why login failed.

After its logins, eac restarts the running workers so they get the new variables, which win over the real environment, then checks those credentials again. The variables of the ones that pass are saved to `<artifacts>/credentials/saved.json`, and every later command loads them ahead of the real environment and `.env`.
