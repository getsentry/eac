"""Hosts a provider named in eac.yml.

The CLI runs `python -m eac.plugin` for each provider entry, passing its kind,
reference and JSON config in $EAC_PROVIDER, $EAC_PROVIDER_PATH and
$EAC_PROVIDER_CONFIG.
"""

from __future__ import annotations

import asyncio
import json
import os
import sys

from dataclasses import asdict
from datetime import datetime
from pathlib import Path
from typing import Any, BinaryIO

from eac import protocol as wire
from eac.seed.provider import SeedCacheProvider, SeedRef
from eac.trace.provider import AgentTrace, AgentTraceProvider
from eac.upload.provider import ResultUploadProvider
from eac.worker import Server, WorkerError, _build, _call, _credentials, run

#: Provider base classes by the capability they declare.
KINDS: dict[str, type] = {
    "seed_cache": SeedCacheProvider,
    "agent_trace": AgentTraceProvider,
    "result_upload": ResultUploadProvider,
}


class Plugin(Server):
    def __init__(self, reader: asyncio.StreamReader, out: BinaryIO, *, kind: str, provider: Any):
        super().__init__(reader, out)
        self._kind = kind
        self._provider = provider
        self.capabilities = [kind]
        self.credentials = _credentials(provider.credentials)

    async def _dispatch(self, method: str, params: dict[str, Any]) -> Any:
        prefix, _, name = method.partition(".")
        if prefix != self._kind:
            raise WorkerError(f"unknown method {method!r} for a {self._kind} provider")
        provider = self._provider
        match method:
            case "seed_cache.get":
                return {"handle": await _call(provider.get, _ref(params))}
            case "seed_cache.put":
                await _call(provider.put, _ref(params), params["handle"])
                return {}
            case "seed_cache.delete":
                await _call(provider.delete, _ref(params))
                return {}
            case "seed_cache.list":
                seeds = await _call(provider.list)
                return {"seeds": [_cached(s.ref, s.handle) for s in seeds]}
            case "agent_trace.fetch":
                found = await _call(
                    provider.fetch,
                    conversation_id=params["conversation_id"],
                    dataset=params["dataset"],
                    agent=params.get("agent"),
                    case=params["case"],
                    started_at=_time(params.get("started_at")),
                    ended_at=_time(params.get("ended_at")),
                )
                if isinstance(found, AgentTrace):
                    result: wire.AgentTraceFetchResult = {"trace": found.trace}
                    if found.metrics is not None:
                        result["metrics"] = asdict(found.metrics)
                    return result
                return {"trace": found}
            case "result_upload.upload":
                url = await _call(
                    provider.upload,
                    run_id=params["run_id"],
                    run_dir=Path(params["run_dir"]),
                    manifest=params["manifest"],
                    summary=params["summary"],
                    results=params["results"],
                )
                return {"url": url}
        raise WorkerError(f"unknown method {method!r}")


def _ref(params: dict[str, Any]) -> SeedRef:
    return SeedRef(dataset=params["dataset"], name=params["seed"]["name"], key=params["seed"]["key"])


def _cached(ref: SeedRef, handle: dict[str, Any]) -> wire.CachedSeed:
    return {"dataset": ref.dataset, "seed": {"name": ref.name, "key": ref.key}, "handle": handle}


def _time(value: str | None) -> datetime | None:
    return datetime.fromisoformat(value) if value else None


def main() -> None:
    kind = os.environ.get("EAC_PROVIDER", "")
    if kind not in KINDS:
        print("eac.plugin must be started by the eac CLI", file=sys.stderr)
        raise SystemExit(2)
    reference = os.environ["EAC_PROVIDER_PATH"]
    config = json.loads(os.environ.get("EAC_PROVIDER_CONFIG") or "{}")
    provider = _build(reference, KINDS[kind], **config)
    try:
        asyncio.run(run(lambda reader, out: Plugin(reader, out, kind=kind, provider=provider)))
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
