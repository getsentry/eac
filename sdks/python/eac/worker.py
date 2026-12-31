"""The eac Python worker.

CLI sends JSON requests on fd 3, reads responses on fd 4, leaving stdout and stderr to user code. 

See core/PROTOCOL.md for full details.
"""

from __future__ import annotations

import copy
import dataclasses
import importlib
import importlib.util
import inspect
import json
import os
import sys
import traceback
from collections.abc import Callable, Iterable, Sequence
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime
from pathlib import Path
from types import ModuleType
from typing import Any, BinaryIO, cast

from atif.v2 import AtifTrajectoriesDocument

from eac import protocol as wire
from eac._version import __version__
from eac.credential import Credential
from eac.judge import Judge
from eac.models import Case, LLMMetrics, Score, Window, stable_hash
from eac.runner import OfflineRunner, OnlineRunner, Runner
from eac.fixture.fixture import Fixture

REQUEST_FD, RESPONSE_FD = 3, 4


class WorkerError(Exception):
    """Reported to the CLI rather than crashed on."""


class Worker:
    """Answers the CLI's requests, one at a time. The CLI runs several workers
    to run cases in parallel."""

    def __init__(self, requests: BinaryIO, out: BinaryIO):
        self._requests = requests
        self._out = out
        #: Each imported dataset, by its DatasetRef.
        self._datasets: dict[str, LoadedDataset] = {}

    def serve(self) -> None:
        self._send({"protocol": wire.PROTOCOL_VERSION, "sdk": {"language": "Python", "version": __version__}})
        for line in self._requests:
            self._respond(line)

    def _send(self, message: wire.Ready | wire.Response) -> None:
        self._out.write(json.dumps(message, default=str).encode() + b"\n")
        self._out.flush()

    def _respond(self, line: bytes) -> None:
        try:
            request = json.loads(line)
        except json.JSONDecodeError:
            return
        request_id = request.get("id")
        try:
            result = self._dispatch(request.get("method", ""), request.get("params") or {})
            self._send({"id": request_id, "result": result})
        except Exception as exc:
            error: wire.Error = {"message": f"{type(exc).__name__}: {exc}", "traceback": traceback.format_exc()}
            self._send({"id": request_id, "error": error})

    def _dispatch(self, method: str, params: Any) -> Any:
        dataset = self._load(params["dataset"])
        match method:
            case "credentials.check":
                return dataset.check_credentials(params)
            case "credentials.login":
                return _log_in(dataset.credential(params["id"]))
            case "discover":
                return dataset.discover()
            case "args.validate":
                return dataset.validate_args(params.get("judges") or [])
            case "fixture.setup":
                return dataset.fixture_setup(params["fixture"])
            case "fixture.teardown":
                return dataset.fixture_teardown(params["fixture"], params.get("fixture_results") or {})
            case "case.run":
                return dataset.run_case(params)
            case "online.execute":
                return dataset.collect_cases(params)
            case "case.judge":
                return dataset.judge(params)
            case _:
                raise WorkerError(f"unknown method {method!r}")

    def _load(self, ref: wire.DatasetRef) -> LoadedDataset:
        key = json.dumps(ref, sort_keys=True)
        if key not in self._datasets:
            self._datasets[key] = LoadedDataset(ref)
        return self._datasets[key]


class LoadedDataset:
    """A dataset's code, imported from its dataset.yml references, and the
    methods that use it."""

    def __init__(self, ref: wire.DatasetRef):
        self.name = ref["name"]
        self.offline = ref["mode"] == "offline"
        self.cases: list[Case] = []
        #: Online judges by their dataset.yml names, for --judge to pick from.
        self.judges: dict[str, Judge] = {}
        if self.offline:
            self.runner: Any = _build(ref["runner"], OfflineRunner)
            if not (cases := ref.get("cases")):
                raise WorkerError(f"offline dataset {self.name!r} has no cases")
            self.cases = _import_cases(cases)
        else:
            self.runner = _build(ref["runner"], OnlineRunner)
            self.judges = {entry["name"]: _build(entry["path"], Judge) for entry in ref.get("judges") or []}
        #: Offline, the judge judges_named() built for each name.
        self._named: dict[str, Judge] = {}
        #: Copies of the runner and judges, by the object and its args' JSON.
        self._with_args: dict[tuple[int, str], Runner | Judge] = {}
        #: Each case's top-level fixture by (name, key). Built when first needed,
        #: since key() hashes source files.
        self._fixtures: dict[tuple[str, str], Fixture] | None = None

    def case(self, name: str) -> Case:
        for case in self.cases:
            if case.name == name:
                return case
        raise WorkerError(f"dataset {self.name!r} has no case {name!r}")

    def judges_named(self, names: Sequence[str]) -> list[tuple[str, Judge]]:
        """Online, look the judges up by name. Offline, build one instance of
        each named judge's class to score every case."""
        if self.judges:
            if unknown := [name for name in names if name not in self.judges]:
                raise WorkerError(
                    f"dataset {self.name!r} has no online judge {', '.join(unknown)}; "
                    f"available: {', '.join(self.judges)}"
                )
            return [(name, self.judges[name]) for name in names]
        for name in names:
            if name in self._named:
                continue
            classes = {type(judge) for case in self.cases for judge in case.judges if judge.name == name}
            if len(classes) != 1:
                found = "no case uses it" if not classes else "more than one class has that name"
                raise WorkerError(f"dataset {self.name!r} can't judge with {name}: {found}")
            try:
                self._named[name] = classes.pop()()
            except TypeError:
                raise WorkerError(
                    f"judge {name} needs a case's arguments to build, so it can't score every case"
                ) from None
        return [(name, self._named[name]) for name in names]

    def with_args(self, target: Any, args: dict[str, Any]) -> Any:
        """A copy of the runner or a judge with `args` as its self.args. Each
        distinct args gets one copy, so state it builds on first use lasts the
        command, while each arm of a comparison gets its own."""
        key = (id(target), json.dumps(args, sort_keys=True))
        if key not in self._with_args:
            self._with_args[key] = copy.copy(target)
            self._with_args[key].args = args
        return self._with_args[key]

    def fixture(self, name: str, key: str, *, cleanup: bool = False) -> Fixture:
        if self._fixtures is None:
            self._fixtures = {
                (fixture.name, _fixture_key(case, fixture)): fixture for case in self.cases for fixture in case.fixtures
            }
        if (name, key) in self._fixtures:
            return self._fixtures[(name, key)]
        # Cleanup only needs the fixture's code and results. A fixture whose key
        # changed since setup, like one `eac offline prune` tears down, is
        # matched by name.
        if cleanup:
            for (fixture_name, _), fixture in self._fixtures.items():
                if fixture_name == name:
                    return fixture
        raise WorkerError(
            f"dataset {self.name!r} has no fixture {name!r} with key {key}. "
            f"If the dataset changed since 'eac offline setup', set the run up again."
        )

    def credential(self, credential_id: str) -> Credential:
        """The credential the runner, a judge or a fixture declared with this id."""
        judges = [*self.judges.values(), *self._named.values(), *(j for c in self.cases for j in c.judges)]
        owners: list[Runner | Judge | Fixture] = [self.runner, *judges, *(s for c in self.cases for s in c.fixtures)]
        for owner in owners:
            for credential in owner.credentials:
                if _credential_id(credential) == credential_id:
                    return credential
        raise WorkerError(
            f"dataset {self.name!r} has no credential with id {credential_id}. "
            f"If the dataset changed since the run was created, start a new run."
        )

    def discover(self) -> wire.DiscoverResult:
        if not self.offline:
            return {}
        return {
            "cases": [
                {
                    "name": c.name,
                    "input": c.input,
                    "expected_output": c.expected_output,
                    "splits": list(c.splits),
                    "enabled": c.enabled,
                    "fixtures": [_protocol_fixture(c, fixture) for fixture in c.fixtures],
                    "judges": [judge.name for judge in c.judges],
                }
                for c in self.cases
            ]
        }

    def validate_args(self, judge_names: list[str]) -> dict[str, Any]:
        """Fail early on judges that can't be built. Args aren't checked, they
        reach the runner and judges as `self.args`."""
        if judge_names:
            self.judges_named(judge_names)
        return {}

    def check_credentials(self, params: wire.CredentialsCheckParams) -> wire.CredentialsCheckResult:
        """Check the credentials the phases need: the cases' fixtures for setup,
        the runner for execute, and the judges for judge."""
        phases = params["phases"]
        cases = [self.case(name) for name in params.get("cases") or []]
        names = params.get("judges") or []
        needed: list[Credential] = []
        if "setup" in phases:
            needed += [c for case in cases for fixture in case.fixtures for c in fixture.credentials]
        if "execute" in phases:
            needed += self.runner.credentials
        if "judge" in phases:
            judges = [j for _, j in self.judges_named(names)] if names else [j for c in cases for j in c.judges]
            needed += [c for judge in judges for c in judge.credentials]
        return {"credentials": _check_credentials(needed)}

    def fixture_setup(self, sent: wire.Fixture) -> wire.FixtureSetupResult:
        """Set the fixture up, or load it from its own cache if it's cached."""
        key = sent["key"]
        fixture = self.fixture(sent["name"], key)
        cached = sent.get("cache", True)
        if cached and (fixture_results := _load_cached(fixture, key)) is not None:
            return {"fixture_results": fixture_results, "from_cache": True}
        fixture_results = _json_dict(_call(fixture.setup), f"{type(fixture).__name__}.setup()")
        if cached:
            try:
                _call(fixture.save_cached, key, fixture_results)
            except Exception as exc:
                _warn(f"saving {fixture.name} to its cache", exc)
        return {"fixture_results": fixture_results}

    def fixture_teardown(self, sent: wire.Fixture, fixture_results: dict[str, Any]) -> dict[str, Any]:
        fixture = self.fixture(sent["name"], sent["key"], cleanup=True)
        # Removed from its shared cache first, so no machine loads a fixture
        # that's gone. If that fails, the fixture stays.
        if sent.get("cache", True):
            _call(fixture.delete_cached, sent["key"])
        _call(fixture.cleanup, fixture_results)
        return {}

    def run_case(self, params: wire.CaseRunParams) -> wire.CaseRunResult:
        fixture_results = params.get("fixture_results") or {}
        case = dataclasses.replace(self.case(params["case"]["name"]), fixture_results=fixture_results)
        runner = self.with_args(self.runner, params.get("args") or {})
        what = f"{type(runner).__name__}.run_case()"
        run_results, atif = _pair(_call(runner.run_case, case), what)
        return {"run_results": _json_dict(run_results, what), "atif": _atif(atif, what)}

    def collect_cases(self, params: wire.OnlineExecuteParams) -> wire.OnlineExecuteResult:
        sent = params["window"]
        window = Window(
            since=datetime.fromisoformat(sent["since"]),
            until=datetime.fromisoformat(sent["until"]),
            limit=sent["limit"],
            sample_rate=sent["sample_rate"],
        )
        runner = self.with_args(self.runner, params.get("args") or {})
        what = f"{type(runner).__name__}.collect_cases()"
        out: list[wire.CollectedCase] = []
        for run in _call(runner.collect_cases, window):
            if len(out) >= window.limit:
                break
            case, atif = _pair(run, what)
            if not isinstance(case, Case):
                raise WorkerError(f"{what} must return (Case, AtifTrajectoriesDocument) pairs, got a {type(case).__name__} first")
            collected: wire.CollectedCase = {
                "name": case.name,
                "input": case.input,
                "run_results": case.run_results,
                "atif": _atif(atif, what),
            }
            if case.conversation_id is not None:
                collected["conversation_id"] = case.conversation_id
            _require_serializable(collected, what)
            out.append(collected)
        return {"cases": out}

    def judge(self, params: wire.CaseJudgeParams) -> wire.CaseJudgeResult:
        """Score the case with the judges named in params, or else its own,
        each given the run's ATIF document, which the CLI has checked."""
        sent = params["case"]
        own = self.case(sent["name"]) if self.offline else Case(name=sent["name"], input=sent.get("input") or {})
        case = dataclasses.replace(
            own,
            run_results=sent.get("run_results") or {},
            conversation_id=sent.get("conversation_id"),
            fixture_results=params.get("fixture_results") or {},
        )
        judge_args = params.get("judge_args") or {}
        names = params.get("judges") or []
        judges = self.judges_named(names) if names else [(judge.name, judge) for judge in case.judges]
        judges = [(name, self.with_args(judge, judge_args.get(name) or {})) for name, judge in judges]

        atif = AtifTrajectoriesDocument.model_validate(params["atif"])
        judge_results = [_score(judge, case, atif) for _, judge in judges]
        return {"judge_results": [score for score in judge_results if score is not None]}


def _score(judge: Judge, case: Case, atif: AtifTrajectoriesDocument) -> wire.Score | None:
    """The judge's score with its conclusion, or None if it doesn't apply. A
    judge that raises gets its error instead of a score, which errors the
    case."""
    try:
        score = _call(judge.judge, case, atif)
        if score is None:
            return None
        if not isinstance(score, Score):
            raise WorkerError(f"returned {type(score).__name__}, not a Score or None")
        threshold = judge.threshold
        if isinstance(threshold, bool) or not isinstance(threshold, (int, float)) or not 0 < threshold <= 1:
            raise WorkerError(f"threshold must be above 0 and up to 1, got {threshold!r}")
        conclusion = _call(judge.conclusion, score)
        if conclusion not in ("passed", "failed", "error", None):
            raise WorkerError(f"conclusion() must return 'passed', 'failed', 'error' or None, got {conclusion!r}")
    except Exception as exc:
        name = getattr(judge, "name", type(judge).__name__)
        return {"name": name, "conclusion": "error", "error": f"{type(exc).__name__}: {exc}\n{traceback.format_exc()}"}
    result: wire.Score = {
        "name": score.name,
        "type": score.type,
        "score": score.score,
        "conclusion": conclusion,
        "explanation": score.explanation,
        "metadata": score.metadata,
    }
    if score.items:
        result["items"] = [{"name": item, "count": float(count)} for item, count in score.items.items()]
    if score.llm_judge_metrics is not None:
        result["llm_judge_metrics"] = _wire_metrics(score.llm_judge_metrics)
    return result


def _wire_metrics(metrics: LLMMetrics) -> wire.Metrics:
    # LLMMetrics has the same fields as the protocol's Metrics.
    return cast("wire.Metrics", dataclasses.asdict(metrics))


# Importing the user's code.


def import_ref(reference: str) -> Any:
    """Resolve `module.path:attr`, or `./file.py:attr` relative to the cwd,
    which is the project root. The CLI rewrites dataset.yml's ./file
    references to be relative to the root."""
    specifier, _, attr = reference.rpartition(":")
    if specifier.startswith(("./", "../")):
        module = _import_file(Path(specifier))
    else:
        module = importlib.import_module(specifier)
    try:
        return getattr(module, attr)
    except AttributeError:
        raise WorkerError(f"{specifier} has no {attr!r}, which is referenced as {reference}") from None


def _import_file(path: Path) -> ModuleType:
    """Import a file by its module name under the deepest sys.path entry that
    contains it, so `./evals/chat/cases.py` and `from evals.chat.cases import
    ...` share one module. Files outside sys.path are loaded by path."""
    file = path.resolve()
    if not file.is_file():
        raise WorkerError(f"no such file: {path}")
    # Credential ids include it, so it has to be the same in every process.
    name = f"eac_file_{stable_hash(str(file))}"
    # Already loaded by path. Its folder is on sys.path now, so importing it
    # by name would load it twice.
    if name in sys.modules:
        return sys.modules[name]
    roots = sorted({Path(entry or ".").resolve() for entry in sys.path}, key=lambda r: len(r.parts), reverse=True)
    for root in roots:
        if not file.is_relative_to(root):
            continue
        parts = file.relative_to(root).with_suffix("").parts
        if not all(part.isidentifier() for part in parts):
            break
        module_name = ".".join(parts)
        module = importlib.import_module(module_name)
        if Path(module.__file__ or "").resolve() != file:
            raise WorkerError(f"{path} imports as {module_name}, but that name is {module.__file__}, which shadows it")
        return module

    # So the file can import its neighbors by name.
    if str(file.parent) not in sys.path:
        sys.path.insert(0, str(file.parent))
    spec = importlib.util.spec_from_file_location(name, file)
    if spec is None or spec.loader is None:
        raise WorkerError(f"cannot import {path}")
    module = importlib.util.module_from_spec(spec)
    sys.modules[name] = module
    spec.loader.exec_module(module)
    return module


def _build(reference: str, base: type) -> Any:
    """Build the referenced `base` subclass with no arguments, or return the
    referenced instance."""
    target = import_ref(reference)
    if isinstance(target, type) and issubclass(target, base):
        if abstract := sorted(getattr(target, "__abstractmethods__", ())):
            missing = ", ".join(f"{name}()" for name in abstract)
            raise WorkerError(f"{reference} doesn't implement {missing}")
        try:
            return target()
        except TypeError as exc:
            raise WorkerError(f"can't build {reference}: {exc}; reference a configured instance instead") from None
    if isinstance(target, base):
        return target
    raise WorkerError(f"{reference} isn't a {base.__name__} subclass or instance")


def _import_cases(reference: str) -> list[Case]:
    cases = import_ref(reference)
    if isinstance(cases, (str, bytes)) or not isinstance(cases, Sequence):
        raise WorkerError(f"{reference} isn't a sequence of Cases")
    if bad := [c for c in cases if not isinstance(c, Case)]:
        raise WorkerError(f"{reference} has a {type(bad[0]).__name__}, not a Case")
    names = [case.name for case in cases]
    if duplicates := sorted({name for name in names if names.count(name) > 1}):
        raise WorkerError(f"{reference} has more than one case named {', '.join(duplicates)}")
    return list(cases)


# Fixtures.


def _fixture_key(case: Case, fixture: Fixture) -> str:
    """The fixture's key, made per-case for a case that doesn't share its fixtures."""
    key = fixture.key()
    return key if case.cache else stable_hash({"key": key, "case": case.name})


def _protocol_fixture(case: Case, fixture: Fixture) -> wire.Fixture:
    """A case's fixture as the CLI sees it."""
    return {"name": fixture.name, "key": _fixture_key(case, fixture), "cache": case.cache}


def _load_cached(fixture: Fixture, key: str) -> dict[str, Any] | None:
    """The results the fixture's own cache has, or None. A cache that fails only
    warns, so the fixture is set up instead."""
    try:
        fixture_results = _call(fixture.load_cached, key)
    except Exception as exc:
        _warn(f"loading {fixture.name} from its cache", exc)
        return None
    return None if fixture_results is None else _json_dict(fixture_results, f"{type(fixture).__name__}.load_cached()")


# Credentials.


def _check_credentials(credentials: Iterable[Credential]) -> list[wire.Credential]:
    """Check each distinct credential in parallel, since checks can wait on
    HTTP calls. One that raises counts as not set up."""
    distinct: dict[str, Credential] = {}
    for credential in credentials:
        if not isinstance(credential, Credential):
            raise WorkerError(f"{credential!r} isn't a Credential")
        if not isinstance(getattr(credential, "name", None), str):
            raise WorkerError(f"{type(credential).__qualname__} needs a name")
        distinct.setdefault(_credential_id(credential), credential)
    env = dict(os.environ)

    def check(credential: Credential) -> bool:
        try:
            return bool(_call(credential.is_authenticated, env))
        except Exception as exc:
            _warn(f"checking {credential.name}", exc)
            return False

    with ThreadPoolExecutor() as pool:
        authenticated = list(pool.map(check, distinct.values()))
    return [
        {
            "id": credential_id,
            "name": credential.name,
            "manual": type(credential).authenticate is Credential.authenticate,
            "authenticated": ok,
        }
        for (credential_id, credential), ok in zip(distinct.items(), authenticated)
    ]


def _credential_id(credential: Credential) -> str:
    """Same class and attributes means the same id, in every process. Equal
    credentials are checked once, and a login can find them again."""
    cls = type(credential)
    attributes = json.dumps(
        getattr(credential, "__dict__", {}), sort_keys=True, default=lambda value: type(value).__qualname__
    )
    return stable_hash([cls.__module__, cls.__qualname__, attributes])


def _log_in(credential: Credential) -> wire.CredentialsLoginResult:
    env = _call(credential.authenticate) or {}
    if not isinstance(env, dict) or not all(isinstance(k, str) and isinstance(v, str) for k, v in env.items()):
        raise WorkerError(f"{type(credential).__qualname__}.authenticate() must return a dict of strings")
    return {"env": env}


# Helpers.


def _call(fn: Callable[..., Any], *args: Any, **kwargs: Any) -> Any:
    """Call user code, which must be a def."""
    if inspect.iscoroutinefunction(fn):
        raise WorkerError(f"{fn.__qualname__} must be a def, not an async def")
    return fn(*args, **kwargs)


def _pair(value: Any, what: str) -> tuple[Any, Any]:
    """A runner's run results, or collected case, and its ATIF document."""
    if not isinstance(value, tuple) or len(value) != 2:
        raise WorkerError(f"{what} must return a pair with the ATIF document second, got {type(value).__name__}")
    return value[0], value[1]


def _atif(value: Any, what: str) -> dict[str, Any]:
    """A runner's ATIF document, as JSON for the CLI to check."""
    if not isinstance(value, AtifTrajectoriesDocument):
        hint = ", which AtifTrajectoriesDocument.model_validate() reads" if isinstance(value, dict) else ""
        raise WorkerError(
            f"{what} must return the run's ATIF document as an AtifTrajectoriesDocument, got a {type(value).__name__}{hint}"
        )
    return value.model_dump(mode="json", exclude_none=True)


def _json_dict(value: Any, what: str) -> dict[str, Any]:
    """What user code returned, as a dict that can be saved for a later
    phase. None reads as an empty dict."""
    if value is None:
        return {}
    if not isinstance(value, dict):
        raise WorkerError(f"{what} must return a dict, got {type(value).__name__}")
    _require_serializable(value, what)
    return value


def _require_serializable(value: Any, what: str) -> None:
    try:
        json.dumps(value)
    except (TypeError, ValueError) as exc:
        raise WorkerError(
            f"{what} returned something that is not JSON-serializable: {exc}. "
            f"Values cross a phase boundary, so return ids and plain data, not live objects."
        ) from None


def _warn(doing: str, exc: Exception) -> None:
    print(f"{doing}: {type(exc).__name__}: {exc}", file=sys.stderr)


def run() -> None:
    """Serve the CLI on fd 3 and fd 4 until it closes fd 3."""
    with os.fdopen(REQUEST_FD, "rb") as requests, os.fdopen(RESPONSE_FD, "wb") as out:
        Worker(requests, out).serve()


def main() -> None:
    if os.environ.get("EAC_WORKER") != "1":
        print("eac.worker must be started by the eac CLI", file=sys.stderr)
        raise SystemExit(2)
    try:
        run()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
