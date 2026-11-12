"""A stand-in provider host for eac's integration tests.

eac starts it as `python -m eac.plugin` for each provider entry. It declares
the entry's kind, or whatever its config's "declare" lists, and needs the
stand-in credentials for the variables its config's "needs" lists. It logs
every call to plugin-log.jsonl in the project root. Its seed cache is
store.json.
"""

import json
import os

KIND = os.environ["EAC_PROVIDER"]
PATH = os.environ["EAC_PROVIDER_PATH"]
CONFIG = json.loads(os.environ["EAC_PROVIDER_CONFIG"])
STORE = "store.json"


def log(method, params):
    with open("plugin-log.jsonl", "a") as f:
        f.write(json.dumps({"kind": KIND, "path": PATH, "method": method, "params": params, "config": CONFIG}) + "\n")


def store():
    if not os.path.exists(STORE):
        return {}
    with open(STORE) as f:
        return json.load(f)


def save(data):
    with open(STORE, "w") as f:
        json.dump(data, f)


def handle(method, p):
    log(method, p)
    if method.startswith("seed_cache."):
        data = store()
        if method == "seed_cache.list":
            return {"seeds": list(data.values())}
        key = f'{p["dataset"]}/{p["seed"]["key"]}'
        if method == "seed_cache.get":
            return {"handle": (data.get(key) or {}).get("handle")}
        if method == "seed_cache.put":
            data[key] = {"dataset": p["dataset"], "seed": p["seed"], "handle": p["handle"]}
        else:
            data.pop(key, None)
        save(data)
        return {}
    if method == "agent_trace.fetch":
        if CONFIG.get("none") or p["conversation_id"].startswith("conv-1"):
            return {"trace": None}
        trace = {"conversation_id": p["conversation_id"], "spans": 3, "from": PATH}
        return {"trace": trace, "metrics": {"total_tokens": 99, "cost_usd": 0.5, "llm_calls": 2}}
    if method == "result_upload.upload":
        return {"url": f"https://evals.example/runs/{p['run_id']}"}
    raise ValueError(f"unknown method {method!r}")


def main():
    out = os.fdopen(4, "w")

    def send(message):
        out.write(json.dumps(message) + "\n")
        out.flush()

    credentials = [
        {"path": "fixture:Token", "fields": {"var": var}, "name": var.lower()} for var in CONFIG.get("needs", [])
    ]
    send({"protocol": 1, "capabilities": CONFIG.get("declare", [KIND]), "credentials": credentials})
    for line in os.fdopen(3):
        request = json.loads(line)
        try:
            send({"id": request["id"], "result": handle(request["method"], request.get("params") or {})})
        except Exception as exc:
            send({"id": request["id"], "error": {"message": f"{type(exc).__name__}: {exc}"}})


if __name__ == "__main__":
    main()
