from __future__ import annotations

import functools
import inspect
import sys

from abc import ABC, abstractmethod
from datetime import UTC, datetime
from typing import Any, ClassVar, Iterator, Sequence

from eac.models import stable_hash


class Seed(ABC):
    """A fixture a case needs before it can run.

    A seed can contain others: its children are set up after it, inside what
    it created, and cleaned up before it. If a child fails to set up, the
    seeds already set up are cleaned up before the error is reported.
    """

    name: ClassVar[str]

    #: Set False for a fixture that can never be reused, like an in-memory
    #: fake. A case that changes its fixtures sets Case(cache=False) instead.
    cacheable: ClassVar[bool] = True

    #: Seeds set up after this one and cleaned up before it.
    children: Sequence[Seed] = ()

    #: What this seed's parent shares with it; see share(). None for a
    #: top-level seed.
    parent: Any = None

    def __init__(self, *children: Seed):
        self.children = children

    def key(self) -> str:
        """Content hash. Seeds sharing a key are set up once and shared, so
        cover everything that changes what setup() produces.

        Defaults to a hash of the seed's module source and its children's
        keys, so editing a seed reseeds it. Override it when instances
        differ, e.g. by constructor arguments, and salt it with
        current_week_salt() for data anchored to now.
        """
        return stable_hash(
            {
                "seed": self.name,
                "source": stable_hash(_module_source(type(self))),
                "children": [child.key() for child in self.children],
            }
        )

    @abstractmethod
    def setup(self) -> dict[str, Any]:
        """Create the fixture and return a handle. May be async.

        The handle is written to seeds.json and read back by a later phase,
        so return ids and URLs, not live clients. If setup fails partway,
        undo what it created before raising.
        """

    def share(self, handle: dict[str, Any]) -> Any:
        """What this seed hands its children as their `parent`, e.g. clients
        for the project it created. Defaults to the handle.

        It's called before the children are set up and again before they're
        cleaned up, possibly in another process, so build it from the handle.
        """
        return handle

    def cleanup(self, handle: dict[str, Any]) -> None:
        """Release the fixture. Default is a no-op. May be async."""


def current_week_salt() -> str:
    """The ISO week for UTC now, e.g. "2026-W45". Salt a key with it to
    reseed weekly, for data anchored to now."""
    year, week, _ = datetime.now(UTC).isocalendar()
    return f"{year}-W{week:02d}"


def walk(seeds: Sequence[Seed]) -> Iterator[Seed]:
    """Each seed, then its children, depth first."""
    for seed in seeds:
        yield seed
        yield from walk(seed.children)


@functools.cache
def _module_source(cls: type) -> str:
    module = sys.modules.get(cls.__module__)
    try:
        return inspect.getsource(module) if module is not None else cls.__qualname__
    except (OSError, TypeError):
        return cls.__qualname__
