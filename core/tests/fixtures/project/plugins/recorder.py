"""A stand-in plugin for eac's integration tests.

It provides every capability (or those listed in its config's
"capabilities") and logs each call to plugin-log.jsonl in the project root.
Its seed store is store.json; uploads land in uploads/<run id>.json.
"""

import json
import os

CONFIG = json.loads(os.environ["EAC_PLUGIN_CONFIG"])
STORE = "store.json"


def log(method, params):
    with open("plugin-log.jsonl", "a") as f:
        f.write(json.dumps({"method": method, "params": params, "config": CONFIG}) + "\n")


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
    if method == "seed.setup":
        return {"handle": {"slug": p["seed"]["params"]["slug"], "remote": True}}
    if method == "seed.teardown":
        return {}
    if method == "seed_store.list":
        return {"seeds": list(store().values())}
    if method.startswith("seed_store."):
        data, key = store(), p["seed"]["key"]
        if method == "seed_store.get":
            return {"handle": data.get(key, {}).get("handle")}
        if method == "seed_store.put":
            data[key] = {"dataset": p["dataset"], "seed": p["seed"], "handle": p["handle"]}
        else:
            data.pop(key, None)
        save(data)
        return {}
    if method == "trace.fetch":
        if p["conversation_id"].startswith("conv-1"):
            return {"trace": None}
        trace = {"conversation_id": p["conversation_id"], "spans": 3}
        return {"trace": trace, "metrics": {"total_tokens": 99, "cost_usd": 0.5, "llm_calls": 2}}
    if method == "run.upload":
        os.makedirs("uploads", exist_ok=True)
        with open(f"uploads/{p['run_id']}.json", "w") as f:
            json.dump(p, f)
        return {"url": f"https://evals.example/runs/{p['run_id']}"}
    raise ValueError(f"unknown method {method!r}")


def main():
    out = os.fdopen(4, "w")

    def send(message):
        out.write(json.dumps(message) + "\n")
        out.flush()

    capabilities = CONFIG.get("capabilities", ["seeds", "seed_store", "traces", "upload"])
    send({"protocol": 1, "capabilities": capabilities})
    for line in os.fdopen(3):
        request = json.loads(line)
        try:
            send({"id": request["id"], "result": handle(request["method"], request.get("params") or {})})
        except Exception as exc:
            send({"id": request["id"], "error": {"message": f"{type(exc).__name__}: {exc}"}})


if __name__ == "__main__":
    main()
