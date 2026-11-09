"""A stand-in SDK worker for eac's integration tests.

It speaks protocol v1 over fd 3 / fd 4 and hands each method to a function of
the same purpose in the dataset file, so the tests control behavior from there.
"""

import importlib.util
import json
import os

datasets = {}


def load(path):
    if path not in datasets:
        spec = importlib.util.spec_from_file_location(f"dataset_{len(datasets)}", path)
        module = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(module)
        datasets[path] = module
    return datasets[path]


def handle(method, p):
    if method == "discover":
        return load(p["path"]).DATASET
    ds = load(p["dataset"])
    if method == "args.validate":
        args = ds.validate_args(p["mode"], p.get("args", {}), p.get("judges", []), p.get("judge_args", {}))
        return {"args": args}
    if method == "seed.setup":
        return {"handle": ds.seed_setup(p["seed"])}
    if method == "seed.teardown":
        ds.seed_teardown(p["seed"], p.get("handle", {}))
        return {}
    if method == "case.execute":
        return ds.execute(p["case"], p.get("seeds", {}), p.get("args", {}), p["conversation_id"])
    if method == "case.judge":
        scores = ds.judge(p["case"], p.get("output"), p.get("error"), p.get("seeds", {}), p.get("conversation"))
        return {"scores": scores}
    if method == "online.fetch":
        return {"records": ds.fetch(p["since"], p["until"], p["limit"], p.get("args", {}))}
    if method == "online.judge":
        scores = ds.online_judge(p["record"], p["judges"], p.get("judge_args", {}), p.get("conversation"))
        return {"scores": scores}
    raise ValueError(f"unknown method {method!r}")


def main():
    out = os.fdopen(4, "w")

    def send(message):
        out.write(json.dumps(message) + "\n")
        out.flush()

    send({"protocol": 1})
    for line in os.fdopen(3):
        request = json.loads(line)
        try:
            send({"id": request["id"], "result": handle(request["method"], request.get("params") or {})})
        except Exception as exc:
            send({"id": request["id"], "error": {"message": f"{type(exc).__name__}: {exc}"}})


if __name__ == "__main__":
    main()
