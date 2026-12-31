"""The integration tests' dataset: an "agent" that echoes the case's reply.

Every call is logged with the worker's pid to worker-log.jsonl in the worker's
cwd, the project root, so tests can check what eac sent and to which worker.

A needs.json in the project root lists the variables of the stand-in
credentials that the fixtures, runner and judges need, e.g. {"fixture": ["TOKEN_A"]}.
Those whose names end in MANUAL can only be set up by hand.

A shared-fixtures.json maps fixture keys to the results the fixtures' own cache has.
Every run returns an ATIF document, unless a `no-atif` file makes the runner
raise or a `bad-atif` file makes it invalid. A `broken-judge` file adds a judge
named flaky that raises on every case, and a `metric-judge` file adds a metric
named reply to every case's scores, online too. A `failing-metric` file makes
that metric fail cases that don't say thanks.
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
        "fixtures": [{"name": "project", "key": "project-1"}],
        "judges": ["matches"],
    },
    {
        "name": "wrong",
        "input": {"reply": "nope"},
        "expected_output": {"reply": "yes"},
        "splits": ["hard"],
        "fixtures": [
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
        return {"cases": copy.deepcopy(CASES)}
    return {}


def needs(part):
    """The variables needs.json lists for part: fixture, runner or judge."""
    try:
        with open("needs.json") as f:
            names = json.load(f).get(part, [])
    except FileNotFoundError:
        return []
    return names


def check_credentials(phases, cases, judges):
    """Checks what the phases need, once each: the picked cases' fixtures, the
    runner and the judges."""
    picked = [c for c in CASES if c["name"] in cases]
    needed = []
    if "setup" in phases and any(c.get("fixtures") for c in picked):
        needed += needs("fixture")
    if "execute" in phases:
        needed += needs("runner")
    if "judge" in phases and (picked or judges):
        needed += needs("judge")
    needed = list(dict.fromkeys(needed))
    checked = [os.environ.get(var) == "good" for var in needed]
    log("credentials_check", names=[var.lower() for var in needed], checked=checked)
    return {
        "credentials": [
            {"id": var, "name": var.lower(), "manual": var.endswith("MANUAL"), "authenticated": ok}
            for var, ok in zip(needed, checked)
        ]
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


def fixture_setup(fixture):
    try:
        with open("shared-fixtures.json") as f:
            shared = json.load(f)
    except FileNotFoundError:
        shared = {}
    if fixture.get("cache", True) and fixture["key"] in shared:
        log("fixture_load", name=fixture["name"])
        return {"fixture_results": shared[fixture["key"]], "from_cache": True}
    log("fixture_setup", name=fixture["name"])
    return {"fixture_results": {"id": fixture["key"]}}


def fixture_teardown(fixture, fixture_results):
    log("fixture_teardown", name=fixture["name"], key=fixture["key"], cache=fixture.get("cache", True), fixture_results=fixture_results)


def atif_document(reply, conversation_id):
    """The run as an ATIF document, with a field of its own, which eac keeps:
    one model call that called a tool, then replied."""
    if os.path.exists("no-atif"):
        raise LookupError(f"no ATIF of {conversation_id}")
    started = "yesterday" if os.path.exists("bad-atif") else "2026-12-01T10:00:00Z"
    return {
        "meta": {"schema_version": "ATIF-v2.0", "document_type": "trajectories"},
        "trajectories": [
            {
                "session_id": conversation_id,
                "trajectory_id": conversation_id,
                "trajectory": {"agent": {"name": "echo", "model": {"name": "echo-1"}}},
                "steps": [
                    {
                        "step_id": 1,
                        "source": "agent",
                        "start_time": started,
                        "content": [{"type": "action", "action_id": "c1"}, {"type": "text", "text": reply}],
                        "actions": [{"action_id": "c1", "name": "echo", "arguments": {"text": reply}}],
                        "stop_reason": "completed",
                        "metrics": {"input_tokens": 60, "output_tokens": 39, "cost_usd": 0.5, "duration_ms": 2000},
                    },
                ],
            },
        ],
        "custom": "kept",
    }


def run_case(case, fixture_results, args):
    log(
        "run",
        case=case["name"],
        fixture_results=sorted(fixture_results),
        args=args,
        together=together("run", case["name"]),
    )
    run_results = {"reply": case["input"]["reply"], "model": args.get("model"), "attributes": {"turns": 1}}
    return {"run_results": run_results, "atif": atif_document(run_results["reply"], f"conv-{case['name']}")}


def judge(case, run_results, judges, fixture_results, atif):
    log(
        "judge",
        case=case["name"],
        judges=judges,
        fixture_results=sorted(fixture_results),
        atif=atif,
        together=together("judge", case["name"]),
    )
    ok = run_results["reply"] == case["expected_output"]["reply"]
    judge_results = [
        with_conclusion(
            {
                "name": name,
                "score": 1.0 if ok else 0.0,
                "explanation": None if ok else f"replied {run_results['reply']!r}",
                "metadata": {"fixture_results": sorted(fixture_results)},
            }
        )
        for name in judges or ["matches"]
    ]
    if os.path.exists("broken-judge"):
        judge_results.append({"name": "flaky", "conclusion": "error", "error": "TimeoutError: the LLM timed out"})
    if os.path.exists("metric-judge"):
        judge_results.append(reply_metric(run_results["reply"]))
    return {"judge_results": judge_results}


def with_conclusion(score):
    """The score with the conclusion SDKs reach by default: passed at 1,
    failed below, and none without a score."""
    value = score["score"]
    return {**score, "conclusion": None if value is None else "passed" if value >= 1 else "failed"}


def reply_metric(reply):
    thanked = "thanks" in reply
    metric = {
        "name": "reply",
        "type": "metric",
        "score": None,
        "conclusion": None,
        "items": [{"name": "thanked", "count": int(thanked)}, {"name": "characters", "count": len(reply)}],
    }
    if os.path.exists("failing-metric"):
        metric["conclusion"] = "passed" if thanked else "failed"
        metric["explanation"] = None if thanked else "didn't say thanks"
    return metric


def collect(since, until, limit, sample_rate, args):
    log("collect", since=since, until=until, limit=limit, sample_rate=sample_rate, args=args)
    cases = [
        {"name": "run_0", "conversation_id": "conv-0", "input": {"q": "hi"}, "run_results": {"reply": "thanks!"}},
        {"name": "run_1", "conversation_id": "conv-1", "input": {"q": "hey"}, "run_results": {"reply": ""}},
    ]
    return [{**c, "atif": atif_document(c["run_results"]["reply"], c["conversation_id"])} for c in cases[:limit]]


def online_judge(case, judges, judge_args, atif):
    log(
        "online_judge",
        case=case["name"],
        judges=judges,
        judge_args=judge_args,
        atif=atif,
        together=together("online_judge", case["name"]),
    )
    reply = (case.get("run_results") or {}).get("reply", "")
    checks = {"nonempty": bool(reply), "polite": "thanks" in reply}
    judge_results = [with_conclusion({"name": j, "score": 1.0 if checks[j] else 0.0}) for j in judges]
    if os.path.exists("metric-judge"):
        judge_results.append(reply_metric(reply))
    return {"judge_results": judge_results}
