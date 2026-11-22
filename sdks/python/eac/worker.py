"""The eac Python worker. The CLI sends it newline-delimited JSON requests on
fd 3 and reads responses on fd 4, leaving stdout and stderr to user code. See
core/PROTOCOL.md.
"""

from __future__ import annotations

import asyncio
import copy
import dataclasses
import importlib
import importlib.util
import inspect
import json
import os
import sys
import traceback
from datetime import datetime
from inspect import Parameter
from pathlib import Path
from types import ModuleType
from typing import Any, BinaryIO, Callable, Iterable, Sequence, cast

from eac import protocol as wire
from eac.credential import Credential
from eac.judge import Judge
from eac.models import AgentRun, AgentTrace, Case, LLMMetrics, Score, Window, stable_hash
from eac.runner import OfflineRunner, OnlineRunner, Runner
from eac.seed.seed import Seed, walk

REQUEST_FD, RESPONSE_FD = 3, 4

# Outputs and handles can exceed asyncio's 64 KiB default line limit.
STREAM_LIMIT = 64 * 1024 * 1024


class WorkerError(Exception):
    """Reported to the CLI rather than crashed on."""


class Worker:
    """Answers the CLI's requests, each in a task of its own."""

    def __init__(self, reader: asyncio.StreamReader, out: BinaryIO):
        self._reader = reader
        self._out = out
        #: Each imported dataset, by its DatasetRef.
        self._datasets: dict[str, LoadedDataset] = {}

    async def serve(self) -> None:
        self._send({"protocol": wire.PROTOCOL_VERSION})
        tasks: set[asyncio.Task[None]] = set()
        while line := await self._reader.readline():
            task = asyncio.create_task(self._respond(line))
            tasks.add(task)
            task.add_done_callback(tasks.discard)
        if tasks:
            await asyncio.gather(*tasks, return_exceptions=True)

    def _send(self, message: wire.Ready | wire.Response) -> None:
        # A blocking write with no await, so concurrent responses can't interleave.
        self._out.write(json.dumps(message, default=str).encode() + b"\n")
        self._out.flush()

    async def _respond(self, line: bytes) -> None:
        try:
            request = json.loads(line)
        except json.JSONDecodeError:
            return
        request_id = request.get("id")
        try:
            result = await self._dispatch(request.get("method", ""), request.get("params") or {})
            self._send({"id": request_id, "result": result})
        except Exception as exc:
            error: wire.Error = {"message": f"{type(exc).__name__}: {exc}", "traceback": traceback.format_exc()}
            self._send({"id": request_id, "error": error})

    async def _dispatch(self, method: str, params: Any) -> Any:
        # params is the request's JSON, unchecked: each method trusts the CLI to
        # send its protocol type.
        match method:
            case "credentials.check":
                return await _check_credentials(params["credentials"])
            case "credentials.login":
                return await _log_in(params["credential"])
        dataset = self._load(params["dataset"])
        match method:
            case "discover":
                return dataset.discover()
            case "args.validate":
                return dataset.validate_args(params.get("judges") or [])
            case "seed.setup":
                return await dataset.seed_setup(params["seed"])
            case "seed.teardown":
                return await dataset.seed_teardown(params["seed"], params.get("handle") or {})
            case "case.run":
                return await dataset.run_case(params)
            case "online.execute":
                return await dataset.collect_cases(params)
            case "case.judge" | "online.judge":
                # online.judge's params are a subset of case.judge's.
                return await dataset.judge(params)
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
        #: Each case's top-level seed by (name, key). Built when first needed,
        #: since key() hashes source files.
        self._seeds: dict[tuple[str, str], Seed] | None = None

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

    def seed(self, name: str, key: str, *, cleanup: bool = False) -> Seed:
        if self._seeds is None:
            self._seeds = {(seed.name, _seed_key(case, seed)): seed for case in self.cases for seed in case.seeds}
        if (name, key) in self._seeds:
            return self._seeds[(name, key)]
        # Cleanup needs only the seed's code and handle, so a seed whose key
        # changed since setup, like one being pruned, is matched by name.
        if cleanup:
            for (seed_name, _), seed in self._seeds.items():
                if seed_name == name:
                    return seed
        raise WorkerError(
            f"dataset {self.name!r} has no seed {name!r} with key {key}. "
            f"If the dataset changed since 'eac offline seed', re-seed the run."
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
                    "seeds": [_protocol_seed(c, seed) for seed in c.seeds],
                    "judges": [judge.name for judge in c.judges],
                }
                for c in self.cases
            ]
        }

    def validate_args(self, judge_names: list[str]) -> wire.ArgsValidateResult:
        """What the run's runner and judges need. Looking the judges up also
        fails early on ones that can't be built. --args and --judge-args aren't
        checked; they reach the runner and judges as self.args."""
        if judge_names:
            judges = self.judges_named(judge_names)
        else:
            judges = [(judge.name, judge) for case in self.cases for judge in case.judges]

        result: wire.ArgsValidateResult = {}
        if runner_credentials := _credentials(self.runner.credentials):
            result["runner_credentials"] = runner_credentials
        by_judge: dict[str, list[Credential]] = {}
        for name, judge in judges:
            by_judge.setdefault(name, []).extend(judge.credentials)
        if judge_credentials := {name: _credentials(c) for name, c in by_judge.items() if c}:
            result["judge_credentials"] = judge_credentials
        return result

    async def seed_setup(self, sent: wire.Seed) -> wire.SeedSetupResult:
        """Set the seed up, or load it from its own cache if it's cached."""
        key = sent["key"]
        seed = self.seed(sent["name"], key)
        cached = sent.get("cache", True)
        if cached and (handle := await _load_cached(seed, key)) is not None:
            return {"handle": handle, "from_cache": True}
        handle = await _set_up(seed)
        if cached:
            try:
                await _call(seed.save_cached, key, handle)
            except Exception as exc:
                _warn(f"saving {seed.name} to its cache", exc)
        return {"handle": handle}

    async def seed_teardown(self, sent: wire.Seed, handle: dict[str, Any]) -> dict[str, Any]:
        seed = self.seed(sent["name"], sent["key"], cleanup=True)
        # Forgotten first, so the cache never points at a fixture that's gone.
        # If forgetting fails, the fixture stays.
        if sent.get("cache", True):
            await _call(seed.delete_cached, sent["key"])
        await _clean_up(seed, handle)
        return {}

    async def run_case(self, params: wire.CaseRunParams) -> wire.CaseRunResult:
        case = self.case(params["case"]["name"])
        runner = self.with_args(self.runner, params.get("args") or {})
        seeds = _seed_handles(case, params.get("seeds") or {})
        output = await _call(runner.run_case, case, seeds=seeds, conversation_id=params["conversation_id"])
        return {"output": _json_dict(output, f"{type(runner).__name__}.run_case()")}

    async def collect_cases(self, params: wire.OnlineExecuteParams) -> wire.OnlineExecuteResult:
        sent = params["window"]
        window = Window(
            since=datetime.fromisoformat(sent["since"]),
            until=datetime.fromisoformat(sent["until"]),
            limit=sent["limit"],
            sample_rate=sent["sample_rate"],
        )
        runner = self.with_args(self.runner, params.get("args") or {})
        what = f"{type(runner).__name__}.collect_cases()"
        cases = await _call(runner.collect_cases, window)
        out: list[wire.Case] = []
        for case in cases:
            if len(out) >= window.limit:
                break
            if not isinstance(case, Case):
                raise WorkerError(f"{what} must return Cases, got {type(case).__name__}")
            collected: wire.Case = {"name": case.name, "input": case.input, "output": case.output}
            if case.conversation_id is not None:
                collected["conversation_id"] = case.conversation_id
            _require_serializable(collected, what)
            out.append(collected)
        return {"cases": out}

    async def judge(self, params: wire.CaseJudgeParams) -> wire.CaseJudgeResult:
        """Score the case with the judges named in params, or else its own.
        Without the trace eac saved, the judges fetch it, and it's returned for
        eac to save."""
        sent = params["case"]
        output = sent.get("output")
        # A case whose runner raised has no output, and gets no scores.
        if output is None:
            return {"scores": []}
        own = self.case(sent["name"]) if self.offline else Case(name=sent["name"], input=sent.get("input") or {})
        case = dataclasses.replace(own, output=output, conversation_id=sent.get("conversation_id"))
        judge_args = params.get("judge_args") or {}
        names = params.get("judges") or []
        judges = self.judges_named(names) if names else [(judge.name, judge) for judge in case.judges]
        judges = [(name, self.with_args(judge, judge_args.get(name) or {})) for name, judge in judges]

        result: wire.CaseJudgeResult = {}
        agent_trace = params.get("trace")
        if agent_trace is None and case.conversation_id:
            run = AgentRun(
                conversation_id=case.conversation_id,
                dataset=self.name,
                case=case.name,
                started_at=_time(params.get("started_at")),
                ended_at=_time(params.get("ended_at")),
            )
            if (fetched := await _fetch_trace(judges, run)) is not None:
                agent_trace = result["trace"] = fetched.trace
                if fetched.metrics is not None:
                    result["trace_metrics"] = _wire_metrics(fetched.metrics)

        seeds = _seed_handles(case, params.get("seeds") or {})
        scores = [await _score(judge, case, seeds, agent_trace) for _, judge in judges]
        result["scores"] = [score for score in scores if score is not None]
        return result


async def _score(judge: Judge, case: Case, seeds: dict[str, dict[str, Any]], agent_trace: Any) -> wire.Score | None:
    """The judge's score, or None if it doesn't apply. A judge that raises
    scores 0."""
    try:
        score = await _call(judge.judge, case, seeds=seeds, agent_trace=agent_trace)
        if score is None:
            return None
        if not isinstance(score, Score):
            raise WorkerError(f"returned {type(score).__name__}, not a Score or None")
    except Exception as exc:
        name = getattr(judge, "name", type(judge).__name__)
        return {"name": name, "score": 0.0, "explanation": f"judge error: {type(exc).__name__}: {exc}"}
    result: wire.Score = {
        "name": score.name,
        "score": score.score,
        "explanation": score.explanation,
        "metadata": score.metadata,
    }
    if score.llm_judge_metrics is not None:
        result["llm_judge_metrics"] = _wire_metrics(score.llm_judge_metrics)
    return result


def _wire_metrics(metrics: LLMMetrics) -> wire.Metrics:
    # LLMMetrics has the same fields as the protocol's Metrics.
    return cast("wire.Metrics", dataclasses.asdict(metrics))


async def _fetch_trace(judges: Sequence[tuple[str, Judge]], run: AgentRun) -> AgentTrace | None:
    """The first trace the judges' get_agent_trace() finds, asking each
    class's implementation once. A judge that fails to fetch only warns."""
    asked = set()
    for name, judge in judges:
        get = type(judge).get_agent_trace
        if get is Judge.get_agent_trace or get in asked:
            continue
        asked.add(get)
        what = f"{type(judge).__name__}.get_agent_trace()"
        try:
            found = await _call(judge.get_agent_trace, run)
        except Exception as exc:
            _warn(f"fetching the trace of {run.case} for {name}", exc)
            continue
        if found is None:
            continue
        if not isinstance(found, AgentTrace):
            raise WorkerError(f"{what} must return an AgentTrace or None, got {type(found).__name__}")
        _require_serializable(found.trace, what)
        return found
    return None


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
    roots = sorted({Path(entry or ".").resolve() for entry in sys.path}, key=lambda r: len(r.parts), reverse=True)
    for root in roots:
        if not file.is_relative_to(root):
            continue
        parts = file.relative_to(root).with_suffix("").parts
        if not all(part.isidentifier() for part in parts):
            break
        name = ".".join(parts)
        module = importlib.import_module(name)
        if Path(module.__file__ or "").resolve() != file:
            raise WorkerError(f"{path} imports as {name}, but that name is {module.__file__}, which shadows it")
        return module

    # So the file can import its neighbors by name.
    if str(file.parent) not in sys.path:
        sys.path.insert(0, str(file.parent))
    name = f"eac_file_{abs(hash(str(file)))}"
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


# Seeds.


def _seed_key(case: Case, seed: Seed) -> str:
    """The seed's key, made per-case for a case that doesn't share its seeds."""
    key = seed.key()
    return key if case.cache else stable_hash({"key": key, "case": case.name})


def _protocol_seed(case: Case, seed: Seed) -> wire.Seed:
    """A case's top-level seed as the CLI sees it, children included."""
    cache = case.cache and all(s.cacheable for s in walk([seed]))
    out: wire.Seed = {"name": seed.name, "key": _seed_key(case, seed), "cache": cache}
    if credentials := _credentials(c for s in walk([seed]) for c in s.credentials):
        out["credentials"] = credentials
    return out


async def _load_cached(seed: Seed, key: str) -> dict[str, Any] | None:
    """The handle the seed's own cache has, or None. A cache that fails only
    warns, so the seed is set up instead."""
    try:
        handle = await _call(seed.load_cached, key)
    except Exception as exc:
        _warn(f"loading {seed.name} from its cache", exc)
        return None
    return None if handle is None else _json_dict(handle, f"{type(seed).__name__}.load_cached()")


async def _set_up(seed: Seed) -> dict[str, Any]:
    """Set up the seed, then its children. A seed with children gets the
    handle {"handle": its own, "children": {name: child's handle}}. If a child
    fails, what was already set up is cleaned up before raising."""
    handle = _json_dict(await _call(seed.setup), f"{type(seed).__name__}.setup()")
    if not seed.children:
        return handle

    tree: dict[str, Any] = {"handle": handle, "children": {}}
    try:
        shared = seed.share(handle)
        for child in seed.children:
            child.parent = shared
            tree["children"][child.name] = await _set_up(child)
    except BaseException:
        try:
            await _clean_up(seed, tree)
        except Exception as exc:
            _warn(f"cleaning up {seed.name} after its setup failed", exc)
        raise
    return tree


async def _clean_up(seed: Seed, handle: dict[str, Any]) -> None:
    """Clean up the seed's children in reverse order, then the seed."""
    if seed.children:
        tree, handle = handle, handle["handle"]
        children = tree["children"]
        if unknown := set(children) - {child.name for child in seed.children}:
            raise WorkerError(
                f"can't clean up {seed.name}: it no longer has the children "
                f"{', '.join(sorted(unknown))} that it was set up with"
            )
        if children:
            shared = seed.share(handle)
            for child in reversed(seed.children):
                if child.name in children:
                    child.parent = shared
                    await _clean_up(child, children[child.name])
    await _call(seed.cleanup, handle)


def _seed_handles(case: Case, handles: dict[str, dict[str, Any]]) -> dict[str, dict[str, Any]]:
    """Flatten the handle trees into one handle per seed name."""
    out: dict[str, dict[str, Any]] = {}

    def add(seed: Seed, handle: dict[str, Any]) -> None:
        if not seed.children:
            out[seed.name] = handle
            return
        out[seed.name] = handle["handle"]
        for child in seed.children:
            if child.name in handle["children"]:
                add(child, handle["children"][child.name])

    for seed in case.seeds:
        if seed.name in handles:
            add(seed, handles[seed.name])
    return out


# Credentials.


def _credentials(credentials: Iterable[Credential]) -> list[wire.Credential]:
    """Each distinct credential as the CLI sees it, for the SDK to rebuild
    from its class and fields."""
    out: dict[str, wire.Credential] = {}
    for credential in credentials:
        if not isinstance(credential, Credential):
            raise WorkerError(f"{credential!r} isn't a Credential")
        cls = type(credential)
        if "<locals>" in cls.__qualname__:
            raise WorkerError(f"{cls.__qualname__} must be defined at the top level of a module")
        fields = _built_with(credential)
        name = getattr(credential, "name", None)
        if not isinstance(name, str):
            raise WorkerError(f"{cls.__qualname__} needs a name")
        sent: wire.Credential = {"path": _class_ref(cls), "name": name}
        if fields:
            sent["fields"] = fields
        if credential.setup_instructions:
            sent["setup_instructions"] = credential.setup_instructions
        if cls.authenticate is Credential.authenticate:
            sent["manual"] = True
        out.setdefault(json.dumps([sent["path"], fields], sort_keys=True), sent)
    return list(out.values())


def _built_with(credential: Credential) -> dict[str, Any]:
    """What _credential() rebuilds the credential from."""
    cls = type(credential)
    if dataclasses.is_dataclass(credential):
        fields = {f.name: getattr(credential, f.name) for f in dataclasses.fields(credential) if f.init}
    else:
        args, kwargs = getattr(credential, "_eac_built_with", ((), {}))
        fields = _keyword_arguments(cls, args, kwargs)
    if bad := [name for name, value in fields.items() if not _is_json(value)]:
        raise WorkerError(f"{cls.__qualname__}'s {bad[0]} must be JSON, since eac rebuilds credentials from their arguments")
    return fields


def _keyword_arguments(cls: type[Any], args: tuple[Any, ...], kwargs: dict[str, Any]) -> dict[str, Any]:
    """The arguments as keywords, with JSON defaults filled in."""
    init = inspect.signature(cls.__init__)
    try:
        bound = init.bind(None, *args, **kwargs)  # None for self
    except TypeError as exc:
        raise WorkerError(f"can't rebuild {cls.__qualname__}: {exc}") from None
    given = set(bound.arguments)
    bound.apply_defaults()
    arguments = bound.arguments
    self_param = next(iter(init.parameters.values()))
    if self_param.kind is Parameter.VAR_POSITIONAL:
        arguments[self_param.name] = arguments[self_param.name][1:]
    else:
        del arguments[self_param.name]

    out: dict[str, Any] = {}
    for name, value in arguments.items():
        kind = init.parameters[name].kind
        if kind is Parameter.VAR_KEYWORD:
            out.update(value)
        elif kind in (Parameter.POSITIONAL_ONLY, Parameter.VAR_POSITIONAL):
            if name in given and (kind is Parameter.POSITIONAL_ONLY or value):
                raise WorkerError(f"build {cls.__qualname__} with keyword arguments, so eac can rebuild it")
        elif name in given or _is_json(value):
            out[name] = value
    return out


def _is_json(value: Any) -> bool:
    try:
        json.dumps(value)
    except (TypeError, ValueError):
        return False
    return True


def _class_ref(cls: type) -> str:
    """A reference import_ref resolves to cls. A file loaded by path has no
    module name to import, so it's referenced by path."""
    module = sys.modules[cls.__module__]
    if cls.__module__.startswith("eac_file_"):
        return f"./{os.path.relpath(module.__file__ or '')}:{cls.__qualname__}"
    return f"{cls.__module__}:{cls.__qualname__}"


def _credential(sent: wire.Credential) -> Credential:
    """Rebuild a credential the CLI sent. Lists become tuples, which frozen
    dataclasses hold instead."""
    specifier, _, qualname = sent["path"].rpartition(":")
    top, *nested = qualname.split(".")
    cls = import_ref(f"{specifier}:{top}")
    for name in nested:
        cls = getattr(cls, name)
    if not (isinstance(cls, type) and issubclass(cls, Credential)):
        raise WorkerError(f"{sent['path']} isn't a Credential subclass")
    fields = {k: tuple(v) if isinstance(v, list) else v for k, v in (sent.get("fields") or {}).items()}
    try:
        return cls(**fields)
    except TypeError as exc:
        raise WorkerError(f"can't build {sent['path']}: {exc}") from None


async def _check_credentials(sent: list[wire.Credential]) -> wire.CredentialsCheckResult:
    """Check every credential at once. One that fails to check isn't set up."""
    env = dict(os.environ)

    async def check(credential: wire.Credential) -> bool:
        try:
            return bool(await _call(_credential(credential).is_authenticated, env))
        except Exception as exc:
            _warn(f"checking {credential['name']}", exc)
            return False

    return {"authenticated": list(await asyncio.gather(*(check(c) for c in sent)))}


async def _log_in(sent: wire.Credential) -> wire.CredentialsLoginResult:
    credential = _credential(sent)
    env = await _call(credential.authenticate) or {}
    if not isinstance(env, dict) or not all(isinstance(k, str) and isinstance(v, str) for k, v in env.items()):
        raise WorkerError(f"{type(credential).__qualname__}.authenticate() must return a dict of strings")
    return {"env": env}


# Helpers.


async def _call(fn: Callable[..., Any], *args: Any, **kwargs: Any) -> Any:
    """Run user code in a thread, so it can block without holding up the
    worker's other requests."""
    # An async def would return a coroutine that never runs, silently skipping
    # cleanups and passing credential checks.
    if inspect.iscoroutinefunction(fn):
        raise WorkerError(f"{fn.__qualname__} must be a def, not an async def")
    return await asyncio.to_thread(fn, *args, **kwargs)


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


def _time(value: str | None) -> datetime | None:
    return datetime.fromisoformat(value) if value else None


def _warn(doing: str, exc: Exception) -> None:
    print(f"{doing}: {type(exc).__name__}: {exc}", file=sys.stderr)


async def run() -> None:
    """Serve the CLI on fd 3 and fd 4 until it closes fd 3."""
    reader = asyncio.StreamReader(limit=STREAM_LIMIT)
    loop = asyncio.get_running_loop()
    requests = os.fdopen(REQUEST_FD, "rb", buffering=0)
    await loop.connect_read_pipe(lambda: asyncio.StreamReaderProtocol(reader), requests)
    with os.fdopen(RESPONSE_FD, "wb") as out:
        await Worker(reader, out).serve()


def main() -> None:
    if os.environ.get("EAC_WORKER") != "1":
        print("eac.worker must be started by the eac CLI", file=sys.stderr)
        raise SystemExit(2)
    try:
        asyncio.run(run())
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
