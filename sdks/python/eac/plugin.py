"""Runs a process as an eac plugin, from providers you implement:

    if __name__ == "__main__":
        serve(seed_store=GCSSeedProvider())

Name the process's command under plugins in eac.yml, and the plugin under
seed_store. The plugin's config from eac.yml is in $EAC_PLUGIN_CONFIG, as JSON.
"""

from __future__ import annotations

import asyncio
import os
import sys

from typing import Any, BinaryIO

from eac import protocol as wire
from eac.seed.provider import SeedProvider, SeedRef
from eac.worker import Server, WorkerError, _maybe_await, run


def serve(*, seed_store: SeedProvider | None = None) -> None:
    """Answers the CLI's calls with the providers given, until it's done."""
    if not os.environ.get("EAC_PLUGIN"):
        print("an eac plugin must be started by the eac CLI", file=sys.stderr)
        raise SystemExit(2)
    try:
        asyncio.run(run(lambda reader, out: Plugin(reader, out, seed_store=seed_store)))
    except KeyboardInterrupt:
        pass


class Plugin(Server):
    def __init__(
        self,
        reader: asyncio.StreamReader,
        out: BinaryIO,
        *,
        seed_store: SeedProvider | None = None,
    ):
        super().__init__(reader, out)
        self._seed_store = seed_store
        self.capabilities = ["seed_store"] if seed_store is not None else []

    async def _dispatch(self, method: str, params: dict[str, Any]) -> Any:
        store = self._seed_store
        if store is not None and method.startswith("seed_store."):
            match method:
                case "seed_store.get":
                    return {"handle": await _maybe_await(store.get(_ref(params)))}
                case "seed_store.put":
                    await _maybe_await(store.put(_ref(params), params["handle"]))
                    return {}
                case "seed_store.delete":
                    await _maybe_await(store.delete(_ref(params)))
                    return {}
                case "seed_store.list":
                    seeds = await _maybe_await(store.list())
                    return {"seeds": [_stored(s.ref, s.handle) for s in seeds]}
        raise WorkerError(f"unknown method {method!r}")


def _ref(params: dict[str, Any]) -> SeedRef:
    return SeedRef(dataset=params["dataset"], name=params["seed"]["name"], key=params["seed"]["key"])


def _stored(ref: SeedRef, handle: dict[str, Any]) -> wire.StoredSeed:
    return {"dataset": ref.dataset, "seed": {"name": ref.name, "key": ref.key}, "handle": handle}
