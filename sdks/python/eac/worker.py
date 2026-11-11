"""The eac Python worker.

The CLI spawns this and sends newline-delimited JSON requests on fd 3; responses
go back on fd 4. See core/PROTOCOL.md. stdout and stderr are left to user code,
and the CLI shows them as logs. The worker exits when fd 3 closes.

User code's async methods run on the worker's event loop, and its sync ones in
a thread, so they can run event loops of their own.
"""

from __future__ import annotations

import asyncio
import copy
import importlib
import importlib.util
import inspect
import json
import os
import sys
import traceback

from dataclasses import asdict
from pathlib import Path
from datetime import datetime
from types import ModuleType
from typing import Any, BinaryIO, Callable, Sequence

from eac import protocol as wire
from eac.judge.judge import Judge
from eac.models import Case, Context, OfflineRunner, OnlineRunner, Record, Score, stable_hash
from eac.seed.seed import Seed, walk

REQUEST_FD, RESPONSE_FD = 3, 4

# Outputs and handles can be large; the 64 KiB default would truncate them.
STREAM_LIMIT = 64 * 1024 * 1024


class WorkerError(Exception):
    """Reported to the CLI rather than crashed on."""


async def _maybe_await(value: Any) -> Any:
    if inspect.isawaitable(value):
        return await value
    return value


async def _call(fn: Callable[..., Any], *args: Any, **kwargs: Any) -> Any:
    """Calls user code: a coroutine function on the event loop, anything else
    in a thread, so sync code can block or run its own loop, as asyncio.run()
    does, without tripping over the worker's."""
    if inspect.iscoroutinefunction(fn):
        return await fn(*args, **kwargs)
    return await _maybe_await(await asyncio.to_thread(fn, *args, **kwargs))


class Server:
    """Answers the CLI's requests: an SDK worker, or a plugin."""

    #: What a plugin provides, for its ready line. Workers provide nothing.
    capabilities: Sequence[str] = ()

    def __init__(self, reader: asyncio.StreamReader, out: BinaryIO):
        self._reader = reader
        self._out = out

    def _send(self, message: wire.Ready | wire.Response) -> None:
        # A blocking write with no await, so concurrent responses can't interleave.
        self._out.write(json.dumps(message, default=str).encode() + b"\n")
        self._out.flush()

    async def serve(self) -> None:
        self._send({"protocol": wire.PROTOCOL_VERSION, "capabilities": list(self.capabilities)})
        tasks: set[asyncio.Task[None]] = set()
        while True:
            line = await self._reader.readline()
            if not line:
                break
            # One task per request, so the CLI can start sending them
            # concurrently without a worker change.
            task = asyncio.create_task(self._respond(line))
            tasks.add(task)
            task.add_done_callback(tasks.discard)
        if tasks:
            await asyncio.gather(*tasks, return_exceptions=True)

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
            self._send(
                {
                    "id": request_id,
                    "error": {
                        "message": f"{type(exc).__name__}: {exc}",
                        "traceback": traceback.format_exc(),
                    },
                }
            )

    async def _dispatch(self, method: str, params: dict[str, Any]) -> Any:
        raise NotImplementedError


def import_ref(reference: str) -> Any:
    """The object a reference names: module.path:attr, or ./file.py:attr
    relative to the project root, which is the cwd. The CLI has already made a
    dataset.yml's ./file references relative to the root."""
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
    """Imports a file by the module name it has under the deepest sys.path
    entry holding it, so `./evals/chat/cases.py` and `from evals.chat.cases
    import ...` share one module. A file outside them is loaded by path."""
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


def _build(reference: str, base: type, **config: Any) -> Any:
    """A reference to a base subclass, built with config, or to an instance."""
    target = import_ref(reference)
    if isinstance(target, type) and issubclass(target, base):
        try:
            return target(**config)
        except TypeError as exc:
            hint = "check its config" if config else "reference a configured instance instead"
            raise WorkerError(f"can't build {reference}: {exc}; {hint}") from None
    if isinstance(target, base):
        if config:
            raise WorkerError(f"{reference} is an instance, so it can't take config")
        return target
    raise WorkerError(f"{reference} isn't a {base.__name__} subclass or instance")


class LoadedDataset:
    """A dataset's code, imported from the references its dataset.yml gives it."""

    def __init__(self, ref: wire.DatasetRef):
        self.name = ref["name"]
        self.cases: list[Case] = []
        #: Online: the judges --judge picks from, by the names their YAML gives them.
        self.judges: dict[str, Judge] = {}
        if ref["mode"] == "offline":
            self.runner: Any = _build(ref["runner"], OfflineRunner)
            cases = import_ref(ref["cases"])
            if isinstance(cases, (str, bytes)) or not isinstance(cases, Sequence):
                raise WorkerError(f"{ref['cases']} isn't a sequence of Cases")
            if bad := [c for c in cases if not isinstance(c, Case)]:
                raise WorkerError(f"{ref['cases']} has a {type(bad[0]).__name__}, not a Case")
            self.cases = list(cases)
            names = [case.name for case in self.cases]
            if duplicates := sorted({name for name in names if names.count(name) > 1}):
                raise WorkerError(f"{ref['cases']} has more than one case named {', '.join(duplicates)}")
        else:
            self.runner = _build(ref["runner"], OnlineRunner)
            for entry in ref.get("judges") or []:
                self.judges[entry["name"]] = _build(entry["path"], Judge)
        # --judge-args are keyed by judge name and always optional.
        args_models: dict[str, Any] = {}
        for name, judge in self.all_judges():
            if judge.args_model is None:
                continue
            if args_models.setdefault(name, judge.args_model) is not judge.args_model:
                raise WorkerError(
                    f"dataset {self.name!r} has judges named {name!r} with different args models, "
                    f"which --judge-args can't tell apart"
                )
            try:
                judge.args_model.model_validate({})
            except Exception as exc:
                raise WorkerError(
                    f"dataset {self.name!r}: judge {name!r} needs args, but --judge-args are "
                    f"optional, so give every field of its args_model a default ({exc})"
                ) from None
        # Judges built by name to score every case, built once each.
        self._named: dict[str, Judge] = {}

    def all_judges(self) -> list[tuple[str, Judge]]:
        """Every judge, under the name --judge-args key it by."""
        return [*self.judges.items(), *((judge.name, judge) for case in self.cases for judge in case.judges)]

    def case(self, name: str) -> Case:
        for case in self.cases:
            if case.name == name:
                return case
        raise WorkerError(f"dataset {self.name!r} has no case {name!r}")

    def judges_named(self, names: Sequence[str]) -> list[tuple[str, Judge]]:
        """Online: the judges picked. Offline: judges built from the classes
        of the cases' judges of these names, to score every case."""
        if self.judges:
            if unknown := [name for name in names if name not in self.judges]:
                raise WorkerError(
                    f"dataset {self.name!r} has no online judge {', '.join(unknown)}; "
                    f"available: {', '.join(self.judges)}"
                )
            return [(name, self.judges[name]) for name in names]
        out = []
        for name in names:
            if name not in self._named:
                classes = {type(judge) for case in self.cases for judge in case.judges if judge.name == name}
                if len(classes) != 1:
                    found = "no case uses it" if not classes else "more than one class has that name"
                    raise WorkerError(f"dataset {self.name!r} can't judge with {name}: {found}")
                [cls] = classes
                try:
                    self._named[name] = cls()
                except TypeError:
                    raise WorkerError(
                        f"judge {name} needs a case's arguments to build, so it can't score every case"
                    ) from None
            out.append((name, self._named[name]))
        return out


class Worker(Server):
    def __init__(self, reader: asyncio.StreamReader, out: BinaryIO):
        super().__init__(reader, out)
        self._datasets: dict[str, LoadedDataset] = {}
        # Each dataset's top-level seeds by (name, key), built on first use:
        # keys hash source files, so they're worth computing once.
        self._seeds: dict[str, dict[tuple[str, str], Seed]] = {}

    async def _dispatch(self, method: str, params: dict[str, Any]) -> Any:
        ref: wire.DatasetRef = params["dataset"]
        match method:
            case "discover":
                return self._discover(ref)
            case "args.validate":
                return self._validate_args(
                    ref,
                    params["mode"],
                    params.get("judges") or [],
                    params.get("judge_args") or {},
                )
            case "seed.setup":
                return await self._seed_setup(ref, params["seed"])
            case "seed.teardown":
                return await self._seed_cleanup(ref, params["seed"], params.get("handle") or {})
            case "case.execute":
                ctx = Context(
                    seeds=params.get("seeds") or {},
                    args=params.get("args") or {},
                    conversation_id=params.get("conversation_id"),
                )
                return await self._execute(ref, params["case"], ctx)
            case "case.judge":
                return await self._judge(
                    ref,
                    params["case"],
                    params.get("judges") or [],
                    params.get("output"),
                    params.get("seeds") or {},
                    params.get("conversation"),
                    params.get("judge_args") or {},
                )
            case "online.fetch":
                return await self._online_fetch(ref, params["since"], params["until"], params["limit"])
            case "online.judge":
                return await self._online_judge(
                    ref,
                    params["record"],
                    params["judges"],
                    params.get("judge_args") or {},
                    params.get("conversation"),
                )
            case _:
                raise WorkerError(f"unknown method {method!r}")

    def _load(self, ref: wire.DatasetRef) -> LoadedDataset:
        key = json.dumps(ref, sort_keys=True)
        if key not in self._datasets:
            self._datasets[key] = LoadedDataset(ref)
        return self._datasets[key]

    def _seed(self, ref: wire.DatasetRef, name: str, key: str, *, cleanup: bool = False) -> Seed:
        dataset = self._load(ref)
        dataset_key = json.dumps(ref, sort_keys=True)
        if dataset_key not in self._seeds:
            self._seeds[dataset_key] = {
                (seed.name, _protocol_seed(case, seed)["key"]): seed
                for case in dataset.cases
                for seed in case.seeds
            }
        seeds = self._seeds[dataset_key]
        if (name, key) in seeds:
            return seeds[(name, key)]
        # Cleaning up needs only the seed's code and its handle, so a seed
        # whose key changed since it was set up, like one being pruned, can
        # still be cleaned up by name.
        if cleanup:
            for (seed_name, _), seed in seeds.items():
                if seed_name == name:
                    return seed
        raise WorkerError(
            f"dataset {dataset.name!r} has no seed {name!r} with key {key}. "
            f"If the dataset changed since 'eac offline seed', re-seed the run."
        )

    def _discover(self, ref: wire.DatasetRef) -> wire.DiscoverResult:
        dataset = self._load(ref)
        result: wire.DiscoverResult = {}
        if ref["mode"] == "offline":
            result["cases"] = [
                {
                    "name": c.name,
                    "input": c.input,
                    "expected_output": c.expected_output,
                    "splits": list(c.splits),
                    "enabled": c.enabled,
                    "seeds": [_protocol_seed(c, seed) for seed in c.seeds],
                    "judges": [judge.name for judge in c.judges],
                }
                for c in dataset.cases
            ]
        schemas = {
            name: judge.args_model.model_json_schema()
            for name, judge in dataset.all_judges()
            if judge.args_model is not None
        }
        if schemas:
            result["judge_args_schemas"] = schemas
        return result

    def _validate_args(
        self, ref: wire.DatasetRef, mode: str, judge_names: list[str], judge_args: dict[str, Any]
    ) -> wire.ArgsValidateResult:
        # Runners don't declare their args yet, so any are accepted as sent
        # and reach the runner through ctx.args.
        dataset = self._load(ref)
        # Checked now, so bad judges or judge args fail before anything is set
        # up or fetched. Args for judges this dataset doesn't use are left to
        # the CLI, since one run's --judge-args cover all its datasets.
        if judge_names:
            judges = dataset.judges_named(judge_names)
        else:
            judges = [(judge.name, judge) for case in dataset.cases for judge in case.judges]
        for name, judge in dict(judges).items():
            if name not in judge_args:
                continue
            if judge.args_model is None:
                raise WorkerError(f"judge {name!r} takes no --judge-args")
            judge.args_model.model_validate(judge_args[name])
        return {}

    async def _seed_setup(self, ref: wire.DatasetRef, seed_ref: wire.Seed) -> wire.SeedSetupResult:
        seed = self._seed(ref, seed_ref["name"], seed_ref["key"])
        return {"handle": await _set_up(seed)}

    async def _seed_cleanup(
        self, ref: wire.DatasetRef, seed_ref: wire.Seed, handle: wire.Handle
    ) -> dict[str, Any]:
        seed = self._seed(ref, seed_ref["name"], seed_ref["key"], cleanup=True)
        await _clean_up(seed, handle)
        return {}

    async def _execute(
        self, ref: wire.DatasetRef, case_ref: wire.Case, ctx: Context
    ) -> wire.CaseExecuteResult:
        dataset = self._load(ref)
        case = dataset.case(case_ref["name"])
        runner = dataset.runner
        ctx.seeds = _seed_handles(case, ctx.seeds)
        output = await _call(runner.execute, case, ctx)
        if output is None:
            output = {}
        if not isinstance(output, dict):
            raise WorkerError(
                f"{type(runner).__name__}.execute() must return a dict, "
                f"got {type(output).__name__}."
            )
        _require_serializable(output, f"{type(runner).__name__}.execute()")
        return {"output": output}

    async def _judge(
        self,
        ref: wire.DatasetRef,
        case_ref: wire.Case,
        judge_names: list[str],
        output: dict[str, Any] | None,
        seed_results: dict[str, wire.Handle],
        agent_trace: Any,
        judge_args: dict[str, Any],
    ) -> wire.CaseJudgeResult:
        dataset = self._load(ref)
        case = dataset.case(case_ref["name"])
        if judge_names:
            judges = dataset.judges_named(judge_names)
        else:
            judges = [(judge.name, judge) for judge in case.judges]
        seed_results = _seed_handles(case, seed_results)
        scores = await self._score(judges, case, output, seed_results, agent_trace, judge_args)
        return {"scores": scores}

    async def _online_fetch(
        self, ref: wire.DatasetRef, since: str, until: str, limit: int
    ) -> wire.OnlineFetchResult:
        runner = self._load(ref).runner
        window = (datetime.fromisoformat(since), datetime.fromisoformat(until))
        records = await _call(runner.fetch, *window, limit)

        out: list[wire.Record] = []
        for record in records:
            if isinstance(record, Record):
                row: wire.Record = {"id": record.id, "input": record.input, "output": record.output}
                if record.conversation_id is not None:
                    row["conversation_id"] = record.conversation_id
            elif isinstance(record, dict):
                row = {"id": record["id"], "input": record.get("input") or {}, "output": record.get("output") or {}}
                if record.get("conversation_id") is not None:
                    row["conversation_id"] = record["conversation_id"]
            else:
                raise WorkerError(f"{type(runner).__name__}.fetch() must yield Record, got {type(record).__name__}")
            _require_serializable(row, f"{type(runner).__name__}.fetch()")
            out.append(row)
            if len(out) >= limit:
                break
        return {"records": out}

    async def _online_judge(
        self,
        ref: wire.DatasetRef,
        record: wire.Record,
        judge_names: list[str],
        judge_args: dict[str, Any],
        conversation: Any,
    ) -> wire.CaseJudgeResult:
        judges = self._load(ref).judges_named(judge_names)
        # Wrapped in a case so judges cannot tell online from offline.
        case = Case(name=record["id"], input=record.get("input") or {})
        scores = await self._score(judges, case, record.get("output"), {}, conversation, judge_args)
        return {"scores": scores}

    async def _score(
        self,
        judges: Sequence[tuple[str, Judge]],
        case: Case,
        output: dict[str, Any] | None,
        seed_results: dict[str, wire.Handle],
        agent_trace: Any,
        judge_args: dict[str, Any],
    ) -> list[wire.Score]:
        """Each judge's score, with the --judge-args under its name."""
        # A case whose execution raised has no output, and gets no scores.
        if output is None:
            return []
        scores: list[wire.Score] = []
        for name, judge in judges:
            if judge.args_model is not None:
                judge = copy.copy(judge)
                judge.args = judge.args_model.model_validate(judge_args.get(name) or {})
            score = await self._score_one(
                judge,
                case_output=output,
                case=case,
                seed_results=seed_results,
                agent_trace=agent_trace,
            )
            if score is not None:
                scores.append(score)
        return scores

    async def _score_one(self, judge: Judge, **inputs: Any) -> wire.Score | None:
        """The judge's score; None if it doesn't apply."""
        try:
            score = await _call(judge.judge, **inputs)
            if score is None:
                return None
            if not isinstance(score, Score):
                raise WorkerError(f"returned {type(score).__name__}, not a Score or None")
        except Exception as exc:
            return {
                "name": getattr(judge, "name", type(judge).__name__),
                "score": 0.0,
                "label": "judge error",
                "explanation": f"{type(exc).__name__}: {exc}",
            }
        result: wire.Score = {
            "name": score.name,
            "score": score.score,
            "label": score.label,
            "explanation": score.explanation,
            "metadata": score.metadata,
        }
        if score.llm_judge_metrics is not None:
            result["llm_judge_metrics"] = asdict(score.llm_judge_metrics)
        return result


def _protocol_seed(case: Case, seed: Seed) -> wire.Seed:
    """A case's top-level seed as the CLI sees it: one seed, children and all."""
    key = seed.key()
    if not case.cache:
        # Set up fresh for this case alone, never sharing a cached seed.
        key = stable_hash({"key": key, "case": case.name})
    cache = case.cache and all(s.cacheable for s in walk([seed]))
    return {"name": seed.name, "key": key, "cache": cache}


async def _set_up(seed: Seed) -> wire.Handle:
    """Sets the seed up, then its children inside it. A seed with children
    gets the handle {"handle": its own, "children": {name: child's handle}}.
    If a child fails, cleans up what was set up before raising."""
    handle = await _call(seed.setup)
    if handle is None:
        handle = {}
    if not isinstance(handle, dict):
        raise WorkerError(
            f"{type(seed).__name__}.setup() must return a dict, got {type(handle).__name__}. "
            f"The handle is written to seeds.json and read back by a later phase."
        )
    _require_serializable(handle, f"{type(seed).__name__}.setup()")
    if not seed.children:
        return handle

    tree: wire.Handle = {"handle": handle, "children": {}}
    try:
        shared = seed.share(handle)
        for child in seed.children:
            child.parent = shared
            tree["children"][child.name] = await _set_up(child)
    except BaseException:
        try:
            await _clean_up(seed, tree)
        except Exception as exc:
            print(f"cleaning up {seed.name} after its setup failed: {exc}", file=sys.stderr)
        raise
    return tree


async def _clean_up(seed: Seed, handle: wire.Handle) -> None:
    """Cleans up the seed's children, last set up first, then the seed."""
    if seed.children:
        tree, handle = handle, handle["handle"]
        children = tree["children"]
        unknown = set(children) - {child.name for child in seed.children}
        if unknown:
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


def _seed_handles(case: Case, handles: dict[str, wire.Handle]) -> dict[str, wire.Handle]:
    """The case's seed handles by name, children included."""
    out: dict[str, wire.Handle] = {}

    def add(seed: Seed, handle: wire.Handle) -> None:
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


def _require_serializable(value: Any, what: str) -> None:
    try:
        json.dumps(value)
    except (TypeError, ValueError) as exc:
        raise WorkerError(
            f"{what} returned something that is not JSON-serializable: {exc}. "
            f"Values cross a phase boundary, so return ids and plain data, not live objects."
        ) from None


async def run(server: Callable[[asyncio.StreamReader, BinaryIO], Server]) -> None:
    """Serves the CLI on fd 3 and fd 4 until it closes fd 3."""
    reader = asyncio.StreamReader(limit=STREAM_LIMIT)
    loop = asyncio.get_running_loop()
    await loop.connect_read_pipe(
        lambda: asyncio.StreamReaderProtocol(reader), os.fdopen(REQUEST_FD, "rb", buffering=0)
    )
    with os.fdopen(RESPONSE_FD, "wb") as out:
        await server(reader, out).serve()


def main() -> None:
    if os.environ.get("EAC_WORKER") != "1":
        print("eac.worker must be started by the eac CLI", file=sys.stderr)
        raise SystemExit(2)
    try:
        asyncio.run(run(Worker))
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
