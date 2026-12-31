# eac protocol, v2

The `eac` CLI never runs eval code itself. It starts SDK worker processes and sends them work over the small JSON protocol described here. If you're writing an SDK for a new language, this is everything your workers need to speak. If you just want to write evals, see the [SDK's README](../sdks/python/README.md) instead.

The protocol is defined by the Rust types in [`src/schema/`](src/schema). `make schema-generate` writes their JSON Schema to `src/schema/protocol.schema.json`, and each SDK's types are generated from that file.

## How it works

Workers (`python -m eac.worker`) import the user's datasets and do the real work: setting up fixtures, running cases and judging outputs. Connections to outside services, like a fixture cache shared between machines or where ATIF documents are fetched from, live in the user's fixtures and runners, so the worker calls them too.

eac starts each worker the first time it's needed, in the project root, and reuses it for the rest of the command.

**One request at a time.** 

eac only sends a process its next request once it has answered the last one, so neither the SDK nor the user's code ever handles concurrent calls. To run a dataset's cases in parallel, eac starts several workers for the runtime instead. Workers share no state, and each one imports the dataset's code itself.

**Pipes.** 

eac writes requests to the process's **fd 3** and reads responses from its **fd 4**, one JSON object per line. That leaves stdout and stderr to user code, and eac prints them as logs.

**Ready line.** 

The first line a process writes to fd 4 is its ready line, which says which protocol version it speaks. It can also give the SDK's language and version, so eac can say when a newer release is out. After that, every line is the response to the request eac just sent, carrying that request's `id`. eac stops with an error on any other line.

```jsonc
{"protocol": 2, "sdk": {"language": "Python", "version": "0.0.1"}}   // ready line
{"id": 1, "method": "discover", "params": {...}}                  // request
{"id": 1, "result": {...}}                                        // response
{"id": 1, "error": {"message": "...", "traceback": "..."}}
```

eac refuses a process whose `protocol` isn't exactly 2. A missing or null `result` reads as an empty result.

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
offline setup      discover → args.validate → fixture.setup
offline execute    case.run
offline judge      case.judge
offline run        all three phases, then fixture.teardown for uncached fixtures (compare does the same for each arm)
offline prune      discover → fixture.teardown
online execute     discover → args.validate → online.execute
online judge       args.validate → case.judge
list               discover
```

Before the first phase, eac also sends `credentials.check` for what the phases need, and `credentials.login` if the user agrees to log in. The [credentials](#credentialscheck--credentialslogin) section covers both.

## Shared types

These types show up in the params and results of many methods:

```jsonc
// Case: an offline case, or a production run collected for online judging
{"name": "get_dsn", "input": {}, "expected_output": {},
 "run_results": {}, "conversation_id": "abc", // what the system produced: set by online.execute, and by eac when judging
 "splits": ["smoke"], "enabled": true,       // disabled cases run only when picked by name or split
 "fixtures": [Fixture], "judges": ["regex"]} // judge names are for display; judges run in the worker

// Fixture: key is a content hash, and fixtures with the same key are set up once
{"name": "project", "key": "4d950d98...",
 "cache": true}                              // false: torn down after each run (e.g. the agent mutates it)

// DatasetRef: where a dataset's code is. References are "module.path:attr"
// or "./file.py:attr" relative to the project root. eac rewrites a
// dataset.yml's ./file references to be relative to the root.
{"name": "chat", "mode": "offline",
 "runner": "evals.chat.runner:Runner",       // an OfflineRunner or OnlineRunner: a class or an instance
 "cases": "evals.chat.cases:CASES",          // offline: a sequence of Cases
 "judges": [{"name": "polite", "path": "evals.chat.judges:Polite"}]}   // online: named judges

// Score: 0..1, or null
{"name": "regex", "type": "standard",        // type: optional, defaults to standard
 "score": 1.0,
 "conclusion": "passed",                     // the judge's: passed, failed or error. null doesn't count toward pass or fail
 "explanation": null, "metadata": {},
 "llm_judge_metrics": Metrics,               // optional: what an LLM judge spent on this score
 "error": "TimeoutError: ..."}               // optional: why the judge raised instead of scoring

// A metric Score counts per item instead. score is null, and items has at least one item,
// with unique names and counts of 0 or more, in display order.
{"name": "tools", "type": "metric", "score": null, "conclusion": null,
 "items": [{"name": "search_issues", "count": 3}, {"name": "read_file", "count": 0}]}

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

eac calls this before setting anything up. `judges` is an online run's chosen judges, or the judges a comparison scores every case with. Check that those can be built, and return nothing.

- `args` is `--args` and `judge_args` is `--judge-args`, keyed by judge name, e.g. `{"llm_judge": {"rubric_file": "r.md"}}`. eac records them as given and sends them on to the runner and judges, and rejects judge names that no dataset uses. An SDK may return an error to reject them, but doesn't have to check them.

### `fixture.setup` / `fixture.teardown`

- `fixture.setup` takes `{"dataset", "fixture"}` and returns `{"fixture_results": {...}}`, whatever the fixture's setup returned. It must be JSON, since later phases read it back from `fixtures.json`.
- `fixture.teardown` takes `{"dataset", "fixture", "fixture_results"}`. eac sends it for uncached fixtures after their run, and for cached ones from `eac offline prune`.

eac keeps cached fixtures (`cache: true`) in `<artifacts>/fixture-cache.json` and only sends `fixture.setup` for one it doesn't have there. A fixture can also have a cache of its own, shared between machines, like a bucket:

- In `fixture.setup` for a cached fixture, look the fixture's `key` up in its own cache first. If it's there, return `{"fixture_results": {...}, "from_cache": true}` without setting anything up. Otherwise set it up and save its results to its cache. A cache that fails to load or save should only warn.
- In `fixture.teardown` for a cached fixture, remove `key` from its own cache before tearing the fixture down, and fail without tearing it down if that fails, so no machine loads a fixture that's gone. `key` is the one the fixture was set up with, which may not be the fixture's current key.

`eac offline prune <dataset>` tears down the dataset's fixtures in eac's local fixture cache that none of its cases use, or all of them with `--all`. Fixtures in a fixture's own cache that no machine has locally are the fixture's to clean up.

### `case.run`

Params: `{"dataset", "case", "fixture_results": {name: fixture_results}, "args"}`.

Runs the system under test on one case and returns `{"run_results": {...}, "atif": AtifTrajectoriesDocument}`. The case's `conversation_id` is the ATIF document's first `session_id`.

**ATIF documents.** Every case has the agent's run as an ATIF document, which `case.run` and `online.execute` return with its run results as `atif`. It's an [ATIF v2.0](https://github.com/harbor-framework/atif/blob/main/spec/v2.0/SPEC.md) trajectories document, in the in-memory shape of the spec's [Appendix B](https://github.com/harbor-framework/atif/blob/main/spec/v2.0/SPEC.md#appendix-b-canonical-in-memory-sdk-model), which ATIF's SDKs load `.atif.jsonl` files into:

```jsonc
{"meta": {"schema_version": "ATIF-v2.0", "document_type": "trajectories"},
 "trajectories": [
   {"session_id": "abc", "trajectory_id": "abc",
    "trajectory": {"agent": {"name": "triage", "model": {"name": "gpt-6"}}},
    "steps": [
      {"step_id": 1, "source": "user", "content": [{"type": "text", "text": "Checkout is failing"}]},
      {"step_id": 2, "source": "agent",
       "content": [{"type": "text", "text": "Searching."}, {"type": "action", "action_id": "c1"}],   // where it called c1
       "actions": [{"action_id": "c1", "name": "search_issues", "arguments": {"query": "is:unresolved"},
                    "output": [{"type": "text", "text": "SHOP-1: KeyError in checkout"}]}],
       "stop_reason": "tools",
       "metrics": {"input_tokens": 1200, "output_tokens": 40, "cost_usd": 0.002, "duration_ms": 1800}}]}]}
```

A step is a user or system message, or one LLM call of the agent's with the actions it took and what they returned. An action that failed has `"errored": true` and an `error`. Subagents, retries and forks are trajectories of their own, with a `parent_trajectory_id`.

eac checks the document against ATIF's own JSON Schemas, copied into [`src/schema/atif/`](src/schema/atif), which `protocol.schema.json` refers to for the document's parts. So it's an `ATIF-v2.0` `trajectories` document, and data ATIF doesn't define goes in the `extensions` its objects have. A later v2 minor version, like `ATIF-v2.1`, adds fields and values those schemas don't have, so eac reads it without them, checking only the parts it reads. eac also checks that each token count includes the counts it breaks down, as ATIF requires but its schemas can't say: `input_tokens` includes `cache_read_tokens` and `cache_write_tokens`, and `output_tokens` includes `reasoning_tokens`. A case whose ATIF document isn't valid errors, saying where, and isn't judged. eac saves the document with the case's output, as it got it. It doesn't consolidate event streams (`.atif-e.jsonl`): ATIF's SDKs do.

SDKs should give runners and judges their language's ATIF types where a package has them, as the Python SDK does with the [`atif`](https://pypi.org/project/atif/) package's models, and send the document as JSON.

The case's `llm_metrics` add up the `metrics` of every trajectory's steps, and of actions that called a model themselves:

- Their `input_tokens`, `output_tokens`, `cache_read_tokens`, `cache_write_tokens`, `reasoning_tokens` and `cost_usd`.
- `llm_duration_seconds` adds up their `duration_ms`.
- `llm_calls` counts what ATIF's `total_llm_calls` does: steps with metrics, agent steps that said something or stopped, and actions with metrics.
- `tool_calls` counts actions whose `type` is `tool` or unset.

A step copied from another trajectory, which has an `original_trajectory_id`, was counted there, and totals like `final_metrics` aren't counted again.

### `case.judge`

Params: `{"dataset", "case", "judges"?, "fixture_results": {name: fixture_results}, "judge_args"?, "atif"}`.

Scores one case's run results and returns `{"judge_results": [Score]}`.

- Each judge decides its Score's `conclusion`. By default, a standard score passes at the judge's threshold or above, 1 unless the judge sets one, and metrics and null scores get no conclusion. SDKs should let a judge decide another way.
- eac gives the case its worst score's conclusion as its status, `error` before `failed` before `passed`, and skips a case where no score has one.
- A judge that raises gets a Score with the conclusion `error`, its `error` and no `score`.
- `case` carries its `run_results` and `conversation_id`. A case whose runner failed isn't judged.
- `judges`, when given, names judges to score with instead of the case's own. Online, they're the run's picked judges, named in the DatasetRef. In a comparison, build each one from the class of the case's judge with that name.
- `judge_args` is `--judge-args`, keyed by judge name.
- `atif` is the case's ATIF document, from `case.run`. Give it to every judge.

### `online.execute`

Params: `{"dataset", "window", "args"}`.

Returns `{"cases": [Case]}`, at most `limit` of the window's runs. Each case has its `run_results`, its `atif`, and its `conversation_id` if it has one.

Return only sampled runs: those whose id's SHA-256 has its first 8 bytes, as a big-endian integer, below `sample_rate × 2^64`. SDKs should give runners a helper for this, so every SDK picks the same runs.

### `credentials.check` / `credentials.login`

**Checking.** 

Before the first phase of a command, eac sends `credentials.check {"dataset", "phases", "cases"?, "judges"?}`. `phases` are the ones about to run, from `setup`, `execute` and `judge`. `cases` are an offline run's picked case names, and `judges` replace the cases' own, as in `case.judge`. eac skips this when `$CI` is set.

Return `{"credentials": [Credential]}`, every distinct credential the phases need, checked: the picked cases' fixtures' for `setup`, the runner's for `execute`, and the judges' for `judge`. Check them all at once, and report any that fail to check as not set up.

```jsonc
// Credential: a token, CLI login and so on. The id is the SDK's, and equal
// credentials share one, so eac checks and logs in to each once.
{"id": "9c1e04b2...",
 "name": "github",                           // for status lines and prompts
 "manual": false,                            // true: it can only be set up by hand, so eac doesn't offer to log in
 "authenticated": true}                      // it's set up and works
```

**Logging in.** 

For each credential that isn't set up, eac may send `credentials.login {"dataset", "id"}`, with the dataset that reported it, when the user agrees to log in on a terminal. eac starts a separate worker for this with the terminal as its stdin and stderr, and its stdout going to eac's stderr, so login can prompt or run a command like `gh auth login`.

Return `{"env": {...}}` with any variables the credential needs, or an error saying why login failed.

After its logins, eac restarts the running workers so they get the new variables, which win over the real environment, then checks those credentials again. The variables of the ones that pass are saved to `<artifacts>/credentials/saved.json`, and every later command loads them ahead of the real environment and `.env`.
