"""A stand-in SDK worker for eac's integration tests.

It speaks protocol v1 over fd 3 / fd 4 and hands each method to a function of
the same purpose in the module the dataset's runner reference names, so the
tests control behavior from there.
"""

import importlib
import importlib.util
import json
import os

modules = {}


def load(dataset):
    specifier, _ = dataset["runner"].rsplit(":", 1)
    if specifier not in modules:
        if specifier.startswith("./"):
            spec = importlib.util.spec_from_file_location(f"dataset_{len(modules)}", specifier)
            module = importlib.util.module_from_spec(spec)
            spec.loader.exec_module(module)
        else:
            module = importlib.import_module(specifier)
        modules[specifier] = module
    return modules[specifier]


def handle(method, p):
    ds = load(p["dataset"])
    if method == "discover":
        return ds.discover(p["dataset"])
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
        scores = ds.judge(
            p["case"], p.get("output"), p.get("judges", []), p.get("seeds", {}), p.get("conversation")
        )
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
