"""A stand-in SDK worker for eac's integration tests.

It speaks protocol v1 over fd 3 and fd 4 and forwards each method to a
function in the module named by the dataset's runner reference, so tests
control behavior from there.

Its stand-in credentials are set up when the variable their fields name is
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
    if method == "credentials.check":
        checked = [os.environ.get(c["fields"]["var"]) == "good" for c in p["credentials"]]
        log("credentials_check", names=[c["name"] for c in p["credentials"]], checked=checked)
        return {"authenticated": checked}
    if method == "credentials.login":
        var = p["credential"]["fields"]["var"]
        log("credentials_login", name=p["credential"]["name"])
        print(f"logging in to {var}", flush=True)
        if var.endswith("REFUSED"):
            raise RuntimeError("the login was refused")
        return {"env": {var: "good"}}
    ds = load(p["dataset"])
    if method == "discover":
        return ds.discover(p["dataset"])
    if method == "args.validate":
        ds.validate_args(p["mode"], p.get("args", {}), p.get("judges", []), p.get("judge_args", {}))
        return ds.credentials(p["mode"], p.get("judges", []))
    if method == "seed.setup":
        return ds.seed_setup(p["seed"])
    if method == "seed.teardown":
        ds.seed_teardown(p["seed"], p.get("seed_results", {}))
        return {}
    if method == "case.run":
        return ds.run_case(p["case"], p.get("seed_results", {}), p.get("args", {}), p["conversation_id"])
    if method == "case.judge":
        case = p["case"]
        run = {k: p[k] for k in ("started_at", "ended_at") if k in p}
        if "conversation_id" in case:
            run["conversation_id"] = case["conversation_id"]
        return ds.judge(case, case.get("run_results"), p.get("judges", []), p.get("seed_results", {}), p.get("trace"), run)
    if method == "online.execute":
        w = p["window"]
        return {"cases": ds.collect(w["since"], w["until"], w["limit"], w["sample_rate"], p.get("args", {}))}
    if method == "online.judge":
        return ds.online_judge(p["case"], p["judges"], p.get("judge_args", {}), p.get("trace"))
    raise ValueError(f"unknown method {method!r}")


def main():
    out = os.fdopen(4, "w")

    def send(message):
        out.write(json.dumps(message) + "\n")
        out.flush()

    send({"protocol": 1})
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
