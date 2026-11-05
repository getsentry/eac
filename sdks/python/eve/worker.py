"""The eve Python worker.

The CLI spawns this and sends newline-delimited JSON requests on fd 3; responses
go back on fd 4. See core/PROTOCOL.md. stdout and stderr are left to user code,
and the CLI shows them as logs. The worker exits when fd 3 closes.
"""

from __future__ import annotations

import asyncio
import importlib.util
import inspect
import json
import os
import sys
import traceback

from pathlib import Path
from datetime import datetime
from typing import Any, BinaryIO, Sequence

from eve import protocol as wire
from eve.models import Case, Context, Dataset, Judge, Record, Seed

REQUEST_FD, RESPONSE_FD = 3, 4

# Outputs and handles can be large; the 64 KiB default would truncate them.
STREAM_LIMIT = 64 * 1024 * 1024


class WorkerError(Exception):
    """Reported to the CLI rather than crashed on."""


async def _maybe_await(value: Any) -> Any:
    if inspect.isawaitable(value):
        return await value
    return value


class Worker:
    def __init__(self, reader: asyncio.StreamReader, out: BinaryIO):
        self._reader = reader
        self._out = out
        self._datasets: dict[str, Dataset] = {}

    def _send(self, message: wire.Ready | wire.Response) -> None:
        # A blocking write with no await, so concurrent responses can't interleave.
        self._out.write(json.dumps(message, default=str).encode() + b"\n")
        self._out.flush()

    async def serve(self) -> None:
        self._send({"protocol": wire.PROTOCOL_VERSION, "capabilities": []})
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
        match method:
            case "discover":
                return self._discover(params["path"])
            case "args.validate":
                return self._validate_args(params["dataset"])
            case "seed.setup":
                return await self._seed_setup(params["dataset"], params["seed"])
            case "seed.teardown":
                return await self._seed_teardown(
                    params["dataset"], params["seed"], params.get("handle") or {}
                )
            case "case.execute":
                ctx = Context(
                    seeds=params.get("seeds") or {},
                    args=params.get("args") or {},
                    conversation_id=params.get("conversation_id"),
                )
                return await self._execute(params["dataset"], params["case"], ctx)
            case "case.judge":
                return await self._judge(params["dataset"], params["case"], params.get("output"))
            case "online.fetch":
                return await self._online_fetch(
                    params["dataset"], params["since"], params["until"], params["limit"]
                )
            case "online.judge":
                return await self._online_judge(
                    params["dataset"], params["record"], params["judges"]
                )
            case _:
                raise WorkerError(f"unknown method {method!r}")

    def _load(self, path: str) -> Dataset:
        if path in self._datasets:
            return self._datasets[path]

        file = Path(path).resolve()
        if not file.exists():
            raise WorkerError(f"no such dataset file: {path}")

        # So a dataset can import its own helpers by relative name.
        parent = str(file.parent)
        if parent not in sys.path:
            sys.path.insert(0, parent)

        module_name = f"eva_dataset_{abs(hash(str(file)))}"
        spec = importlib.util.spec_from_file_location(module_name, file)
        if spec is None or spec.loader is None:
            raise WorkerError(f"cannot import {path}")
        module = importlib.util.module_from_spec(spec)
        sys.modules[module_name] = module
        spec.loader.exec_module(module)

        found = [v for v in vars(module).values() if isinstance(v, Dataset)]
        if not found:
            raise WorkerError(
                f"{path} defines no Dataset. Assign one to a module-level name, "
                f"e.g. `dataset = Dataset(name=..., offline=YourRunner(cases=[...]))`."
            )
        if len(found) > 1:
            names = ", ".join(sorted(d.name for d in found))
            raise WorkerError(f"{path} defines more than one Dataset ({names}); keep one per file")

        self._datasets[path] = found[0]
        return found[0]

    def _offline(self, dataset_path: str):
        dataset = self._load(dataset_path)
        if dataset.offline is None:
            raise WorkerError(f"dataset {dataset.name!r} has no offline runner")
        return dataset, dataset.offline

    def _online(self, dataset_path: str):
        dataset = self._load(dataset_path)
        if dataset.online is None:
            raise WorkerError(
                f"dataset {dataset.name!r} has no online runner; "
                f"add `online=YourOnlineRunner()` to use 'eve online judge'"
            )
        return dataset, dataset.online

    def _case(self, dataset_path: str, name: str) -> tuple[Dataset, Case]:
        dataset, runner = self._offline(dataset_path)
        for case in runner.cases:
            if case.name == name:
                return dataset, case
        raise WorkerError(f"dataset {dataset.name!r} has no case {name!r}")

    def _seed(self, dataset_path: str, name: str, key: str) -> Seed:
        dataset, runner = self._offline(dataset_path)
        for case in runner.cases:
            for seed in case.seeds:
                if seed.name == name and seed.key() == key:
                    return seed
        raise WorkerError(
            f"dataset {dataset.name!r} has no seed {name!r} with key {key}. "
            f"If the dataset changed since 'eve offline seed', re-seed the run."
        )

    def _discover(self, path: str) -> wire.DiscoverResult:
        dataset = self._load(path)
        result: wire.DiscoverResult = {"name": dataset.name}
        if dataset.offline is not None:
            result["offline"] = {
                "cases": [
                    {
                        "name": c.name,
                        "input": c.input,
                        "expected_output": c.expected_output,
                        "splits": list(c.splits),
                        "enabled": c.enabled,
                        "seeds": [
                            {"name": seed.name, "key": seed.key(), "cache": seed.cache}
                            for seed in c.seeds
                        ],
                        "judges": [judge.name for judge in c.judges],
                    }
                    for c in dataset.offline.cases
                ]
            }
        if dataset.online is not None:
            result["online"] = {"judges": [judge.name for judge in dataset.online_judges]}
        return result

    def _validate_args(self, dataset_path: str) -> wire.ArgsValidateResult:
        # Runners don't declare their args yet, so any are accepted as sent
        # and reach the runner through ctx.args.
        self._load(dataset_path)
        return {}

    async def _seed_setup(self, dataset_path: str, seed_ref: wire.Seed) -> wire.SeedSetupResult:
        seed = self._seed(dataset_path, seed_ref["name"], seed_ref["key"])
        handle = await _maybe_await(seed.setup())
        if handle is None:
            handle = {}
        if not isinstance(handle, dict):
            raise WorkerError(
                f"{type(seed).__name__}.setup() must return a dict, got {type(handle).__name__}. "
                f"The handle is written to seeds.json and read back by a later phase."
            )
        _require_serializable(handle, f"{type(seed).__name__}.setup()")
        return {"handle": handle}

    async def _seed_teardown(
        self, dataset_path: str, seed_ref: wire.Seed, handle: wire.Handle
    ) -> wire.SeedTeardownResult:
        seed = self._seed(dataset_path, seed_ref["name"], seed_ref["key"])
        await _maybe_await(seed.teardown(handle))
        return {}

    async def _execute(
        self, dataset_path: str, case_ref: wire.Case, ctx: Context
    ) -> wire.CaseExecuteResult:
        dataset, case = self._case(dataset_path, case_ref["name"])
        runner = dataset.offline
        assert runner is not None
        output = await _maybe_await(runner.execute(case, ctx))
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
        self, dataset_path: str, case_ref: wire.Case, output: dict[str, Any] | None
    ) -> wire.CaseJudgeResult:
        _, case = self._case(dataset_path, case_ref["name"])
        return {"scores": await self._score(case.judges, case, output)}

    async def _online_fetch(
        self, dataset_path: str, since: str, until: str, limit: int
    ) -> wire.OnlineFetchResult:
        _, runner = self._online(dataset_path)
        window = (datetime.fromisoformat(since), datetime.fromisoformat(until))
        records = await _maybe_await(runner.fetch(*window, limit))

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
        self, dataset_path: str, record: wire.Record, judge_names: list[str]
    ) -> wire.OnlineJudgeResult:
        dataset, _ = self._online(dataset_path)
        available = {judge.name: judge for judge in dataset.online_judges}
        unknown = [name for name in judge_names if name not in available]
        if unknown:
            raise WorkerError(
                f"dataset {dataset.name!r} has no online judge {', '.join(unknown)}; "
                f"available: {', '.join(available)}"
            )
        # Wrapped in a case so judges cannot tell online from offline.
        case = Case(name=record["id"], input=record.get("input") or {})
        judges = [available[name] for name in judge_names]
        return {"scores": await self._score(judges, case, record.get("output"))}

    async def _score(
        self, judges: Sequence[Judge], case: Case, output: dict[str, Any] | None
    ) -> list[wire.Score]:
        return [
            await self._score_one(judge, case, output)
            for judge in judges
            if output is not None or judge.run_on_error
        ]

    async def _score_one(
        self, judge: Judge, case: Case, output: dict[str, Any] | None
    ) -> wire.Score:
        try:
            score = await _maybe_await(judge.judge(case=case, output=output))
        except Exception as exc:
            return {
                "name": getattr(judge, "name", type(judge).__name__),
                "score": 0.0,
                "label": "judge error",
                "explanation": f"{type(exc).__name__}: {exc}",
            }
        return {
            "name": score.name,
            "score": score.score,
            "label": score.label,
            "explanation": score.explanation,
            "metadata": score.metadata,
        }


def _require_serializable(value: Any, what: str) -> None:
    try:
        json.dumps(value)
    except (TypeError, ValueError) as exc:
        raise WorkerError(
            f"{what} returned something that is not JSON-serializable: {exc}. "
            f"Values cross a phase boundary, so return ids and plain data, not live objects."
        ) from None


async def _main() -> None:
    if os.environ.get("EVE_WORKER") != "1":
        print("eve.worker must be started by the eve CLI", file=sys.stderr)
        raise SystemExit(2)

    reader = asyncio.StreamReader(limit=STREAM_LIMIT)
    loop = asyncio.get_running_loop()
    await loop.connect_read_pipe(
        lambda: asyncio.StreamReaderProtocol(reader), os.fdopen(REQUEST_FD, "rb", buffering=0)
    )
    with os.fdopen(RESPONSE_FD, "wb") as out:
        await Worker(reader, out).serve()


def main() -> None:
    try:
        asyncio.run(_main())
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
