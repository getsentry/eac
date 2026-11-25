"""The integration tests' dataset: an "agent" that echoes the case's reply.

Every call is logged with the worker's pid to worker-log.jsonl in the worker's
cwd, the project root, so tests can check what eac sent and to which worker.

A needs.json in the project root lists the variables of the stand-in
credentials that the seeds, runner and judges need, e.g. {"seed": ["TOKEN_A"]}.
Those whose names end in MANUAL can only be set up by hand.

A shared-seeds.json maps seed keys to the results the seeds' own cache has, and
a `traces` file lets the judges fetch traces, which every conversation but
conv-1 has. A `broken-judge` file adds a judge named flaky that raises on every
case.
"""

import copy
import json
import os
import time

# The cases as discover() reports them. eac.yml configures the rest.
CASES = [
    {
        "name": "greets",
        "input": {"reply": "hello"},
        "expected_output": {"reply": "hello"},
        "splits": ["smoke"],
        "seeds": [{"name": "project", "key": "project-1"}],
        "judges": ["matches"],
    },
    {
        "name": "wrong",
        "input": {"reply": "nope"},
        "expected_output": {"reply": "yes"},
        "splits": ["hard"],
        "seeds": [
            {"name": "project", "key": "project-1"},
            {"name": "scratch", "key": "scratch-1", "cache": False},
        ],
        "judges": ["matches"],
    },
    {
        "name": "slow",
        "input": {"reply": "zzz"},
        "expected_output": {"reply": "zzz"},
        "splits": ["smoke"],
        "enabled": False,
        "judges": ["matches"],
    },
]


def discover(dataset):
    log("discover", dataset=dataset)
    if dataset["mode"] == "offline":
        cases = copy.deepcopy(CASES)
        for seed in (seed for case in cases for seed in case.get("seeds", [])):
            if credentials := needs("seed"):
                seed["credentials"] = credentials
        return {"cases": cases}
    return {}


def needs(part):
    """The stand-in credentials needs.json lists for part: seed, runner or judge."""
    try:
        with open("needs.json") as f:
            names = json.load(f).get(part, [])
    except FileNotFoundError:
        return []
    return [
        {
            "path": "fixture:Token",
            "fields": {"var": var},
            "name": var.lower(),
            "manual": var.endswith("MANUAL"),
        }
        for var in names
    ]


def credentials(mode, judges):
    """What args.validate reports the runner and the run's judges need."""
    judge = needs("judge")
    return {
        "runner_credentials": needs("runner"),
        "judge_credentials": {name: judge for name in judges or ["matches"]} if judge else {},
    }


def log(event, **fields):
    with open("worker-log.jsonl", "a") as f:
        f.write(json.dumps({"event": event, "pid": os.getpid(), **fields}) + "\n")


def together(event, name):
    """If a `rendezvous` file holds N, wait up to 5s for N calls for this event
    to be in flight at once and return whether they were. Returns None without
    the file."""
    try:
        with open("rendezvous") as f:
            want = int(f.read())
    except FileNotFoundError:
        return None
    arrived = os.path.join("arrived", event)
    os.makedirs(arrived, exist_ok=True)
    open(os.path.join(arrived, name), "w").close()
    deadline = time.monotonic() + 5
    while time.monotonic() < deadline:
        if len(os.listdir(arrived)) >= want:
            return True
        time.sleep(0.01)
    return False


def validate_args(mode, args, judges, judge_args):
    allowed = {"offline": {"model"}, "online": {"region"}}[mode]
    unknown = set(args) - allowed
    if unknown:
        raise ValueError(f"unknown args: {', '.join(sorted(unknown))}")
    if any(set(values) - {"strict"} for values in judge_args.values()):
        raise ValueError("unknown judge args")
    log("validate", mode=mode, args=args, judges=judges, judge_args=judge_args)


def seed_setup(seed):
    try:
        with open("shared-seeds.json") as f:
            shared = json.load(f)
    except FileNotFoundError:
        shared = {}
    if seed.get("cache", True) and seed["key"] in shared:
        log("seed_load", name=seed["name"])
        return {"seed_results": shared[seed["key"]], "from_cache": True}
    log("seed_setup", name=seed["name"])
    return {"seed_results": {"id": seed["key"]}}


def seed_teardown(seed, seed_results):
    log("seed_teardown", name=seed["name"], key=seed["key"], cache=seed.get("cache", True), seed_results=seed_results)


def fetch_trace(conversation_id):
    """The judges' get_agent_trace(), with a `traces` file."""
    if not os.path.exists("traces") or not conversation_id or conversation_id.startswith("conv-1"):
        return None
    log("fetch_trace", conversation_id=conversation_id)
    return {
        "trace": {"conversation_id": conversation_id, "spans": 3},
        "trace_metrics": {"total_tokens": 99, "cost_usd": 0.5, "llm_calls": 2},
    }


def run_case(case, seed_results, args, conversation_id):
    log(
        "run",
        case=case["name"],
        seed_results=sorted(seed_results),
        args=args,
        conversation_id=conversation_id,
        together=together("run", case["name"]),
    )
    run_results = {"reply": case["input"]["reply"], "model": args.get("model"), "attributes": {"turns": 1}}
    return {"run_results": run_results, "metrics": {"total_tokens": 10, "cost_usd": 0.001, "llm_calls": 1}}


def judge(case, run_results, judges, seed_results, trace, run):
    fetched = fetch_trace(run.get("conversation_id")) if trace is None and run_results is not None else None
    if fetched:
        trace = fetched["trace"]
    log(
        "judge",
        case=case["name"],
        judges=judges,
        seed_results=sorted(seed_results),
        trace=trace,
        conversation_id=run.get("conversation_id"),
        timed="started_at" in run and "ended_at" in run,
        together=together("judge", case["name"]),
    )
    ok = run_results is not None and run_results["reply"] == case["expected_output"]["reply"]
    judge_results = [
        {
            "name": name,
            "score": 1.0 if ok else 0.0,
            "explanation": None if ok else f"replied {run_results['reply']!r}",
            "metadata": {"saw_trace": trace is not None, "seed_results": sorted(seed_results)},
        }
        for name in judges or ["matches"]
    ]
    if os.path.exists("broken-judge"):
        judge_results.append({"name": "flaky", "error": "TimeoutError: the LLM timed out"})
    return {"judge_results": judge_results, **(fetched or {})}


def collect(since, until, limit, sample_rate, args):
    log("collect", since=since, until=until, limit=limit, sample_rate=sample_rate, args=args)
    cases = [
        {"name": "trace_0", "conversation_id": "conv-0", "input": {"q": "hi"}, "run_results": {"reply": "thanks!"}},
        {"name": "trace_1", "conversation_id": "conv-1", "input": {"q": "hey"}, "run_results": {"reply": ""}},
    ]
    return cases[:limit]


def online_judge(case, judges, judge_args, trace):
    fetched = fetch_trace(case.get("conversation_id")) if trace is None else None
    log(
        "online_judge",
        case=case["name"],
        judges=judges,
        judge_args=judge_args,
        together=together("online_judge", case["name"]),
    )
    reply = (case.get("run_results") or {}).get("reply", "")
    checks = {"nonempty": bool(reply), "polite": "thanks" in reply}
    return {"judge_results": [{"name": j, "score": 1.0 if checks[j] else 0.0} for j in judges], **(fetched or {})}
