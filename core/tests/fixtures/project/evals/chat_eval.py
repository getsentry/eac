"""The integration tests' dataset: an "agent" that echoes the case's reply.

Every call is logged to worker-log.jsonl in the project root (the worker's
cwd) so the tests can check what eac sent.
"""

import json

DATASET = {
    "name": "chat",
    "agent": "chat_agent",
    "offline": {
        "cases": [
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
            {
                "name": "remote",
                "input": {"reply": "hi"},
                "expected_output": {"reply": "hi"},
                "splits": ["plugin"],
                "enabled": False,
                "seeds": [
                    {"name": "sentry_project", "key": "sentry-1", "plugin": "recorder", "params": {"slug": "demo"}}
                ],
                "judges": ["matches"],
            },
        ],
        "comparisons": [{"name": "models", "arms": [{"name": "small"}, {"name": "big", "args": {"model": "big"}}]}],
        "sharding": {"cases_per_shard": 1, "max_shards": 4},
        "args_schema": {"type": "object", "properties": {"model": {"type": "string"}}},
    },
    "online": {"judges": ["nonempty", "polite"], "args_schema": {"type": "object"}},
}


def log(event, **fields):
    with open("worker-log.jsonl", "a") as f:
        f.write(json.dumps({"event": event, **fields}) + "\n")


def validate_args(mode, args, judges, judge_args):
    allowed = {"offline": {"model"}, "online": {"region"}}[mode]
    unknown = set(args) - allowed
    if unknown:
        raise ValueError(f"unknown args: {', '.join(sorted(unknown))}")
    if any(set(values) - {"strict"} for values in judge_args.values()):
        raise ValueError("unknown judge args")
    log("validate", mode=mode, args=args, judges=judges, judge_args=judge_args)
    if mode == "offline":
        return {"model": "small", **args}
    return {"region": "us", **args}


def seed_setup(seed):
    log("seed_setup", name=seed["name"])
    return {"id": seed["key"]}


def seed_teardown(seed, handle):
    log("seed_teardown", name=seed["name"], handle=handle)


def execute(case, seeds, args, conversation_id):
    log("execute", case=case["name"], seeds=sorted(seeds), args=args, conversation_id=conversation_id)
    output = {"reply": case["input"]["reply"], "model": args.get("model"), "attributes": {"turns": 1}}
    return {"output": output, "metrics": {"total_tokens": 10, "cost_usd": 0.001, "llm_calls": 1}}


def judge(case, output, error, seeds, conversation):
    log("judge", case=case["name"], seeds=sorted(seeds), conversation=conversation)
    ok = output is not None and output["reply"] == case["expected_output"]["reply"]
    return [
        {
            "name": "matches",
            "score": 1.0 if ok else 0.0,
            "explanation": None if ok else f"replied {output['reply']!r}",
            "metadata": {"saw_trace": conversation is not None, "seeds": sorted(seeds)},
        }
    ]


def fetch(since, until, limit, args):
    log("fetch", since=since, until=until, limit=limit, args=args)
    records = [
        {"id": "trace_0", "conversation_id": "conv-0", "input": {"q": "hi"}, "output": {"reply": "thanks!"}},
        {"id": "trace_1", "conversation_id": "conv-1", "input": {"q": "hey"}, "output": {"reply": ""}},
    ]
    return records[:limit]


def online_judge(record, judges, judge_args, conversation):
    log("online_judge", record=record["id"], judges=judges, judge_args=judge_args)
    reply = (record.get("output") or {}).get("reply", "")
    checks = {"nonempty": bool(reply), "polite": "thanks" in reply}
    return [{"name": j, "score": 1.0 if checks[j] else 0.0} for j in judges]
