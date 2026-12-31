"""A stand-in SDK worker for eac's integration tests.

It speaks protocol v2 over fd 3 and fd 4 and forwards each method to a
function in the module named by the dataset's runner reference, so tests
control behavior from there.

Its stand-in credentials are set up when the variable their id names is
"good". Logging in prints a line and returns that, unless the variable's name
ends in REFUSED.

A `bad-response` file in its cwd makes it answer with that file's line
instead, then exit.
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


def log(event, **fields):
    with open("worker-log.jsonl", "a") as f:
        f.write(json.dumps({"event": event, "pid": os.getpid(), **fields}) + "\n")


def handle(method, p):
    if method == "credentials.login":
        var = p["id"]
        log("credentials_login", name=var.lower())
        print(f"logging in to {var}", flush=True)
        if var.endswith("REFUSED"):
            raise RuntimeError("the login was refused")
        return {"env": {var: "good"}}
    ds = load(p["dataset"])
    if method == "credentials.check":
        return ds.check_credentials(p["phases"], p.get("cases", []), p.get("judges", []))
    if method == "discover":
        return ds.discover(p["dataset"])
    if method == "args.validate":
        ds.validate_args(p["mode"], p.get("args", {}), p.get("judges", []), p.get("judge_args", {}))
        return {}
    if method == "fixture.setup":
        return ds.fixture_setup(p["fixture"])
    if method == "fixture.teardown":
        ds.fixture_teardown(p["fixture"], p.get("fixture_results", {}))
        return {}
    if method == "case.run":
        return ds.run_case(p["case"], p.get("fixture_results", {}), p.get("args", {}))
    if method == "case.judge" and p["dataset"]["mode"] == "online":
        return ds.online_judge(p["case"], p["judges"], p.get("judge_args", {}), p["atif"])
    if method == "case.judge":
        case = p["case"]
        return ds.judge(case, case["run_results"], p.get("judges", []), p.get("fixture_results", {}), p["atif"])
    if method == "online.execute":
        w = p["window"]
        return {"cases": ds.collect(w["since"], w["until"], w["limit"], w["sample_rate"], p.get("args", {}))}
    raise ValueError(f"unknown method {method!r}")


def main():
    out = os.fdopen(4, "w")

    def send(message):
        out.write(json.dumps(message) + "\n")
        out.flush()

    send({"protocol": 2})
    for line in os.fdopen(3):
        request = json.loads(line)
        if os.path.exists("bad-response"):
            # Exits after, so a CLI that skipped the line fails the test
            # instead of hanging it.
            with open("bad-response") as f:
                out.write(f.read().strip() + "\n")
            out.flush()
            return
        try:
            send({"id": request["id"], "result": handle(request["method"], request.get("params") or {})})
        except Exception as exc:
            send({"id": request["id"], "error": {"message": f"{type(exc).__name__}: {exc}"}})


if __name__ == "__main__":
    main()
