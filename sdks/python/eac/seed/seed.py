from __future__ import annotations

import functools
import inspect
import sys

from abc import ABC, abstractmethod
from datetime import UTC, datetime
from typing import Any, ClassVar, Iterator, Sequence

from eac.credential import Credential
from eac.models import stable_hash


class Seed(ABC):
    """A fixture a case needs before it can run.

    A seed's children are set up after it, inside what it created, and cleaned
    up before it. If a child fails to set up, the seeds already set up are
    cleaned up before the error is reported.
    """

    name: ClassVar[str]

    #: Set False for a fixture that can never be reused, like an in-memory
    #: fake. A case that changes its fixtures sets Case(cache=False) instead.
    cacheable: ClassVar[bool] = True

    children: Sequence[Seed] = ()

    #: What setting this seed up and cleaning it up needs. eac checks them,
    #: and its children's, before seeding and tearing down.
    credentials: Sequence[Credential] = ()

    #: What the parent seed's share() returned. None for a top-level seed.
    parent: Any = None

    def __init__(self, *children: Seed):
        self.children = children

    def key(self) -> str:
        """Return a hash of everything that changes what setup() produces.
        Seeds with the same key are set up once and shared.

        The default hashes the seed's module source and its children's keys,
        so editing a seed reseeds it. Override it when instances differ by
        constructor arguments, and salt it with current_week_salt() for data
        anchored to the current date.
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

        The handle is saved to seeds.json and read back by a later phase, so
        return ids and URLs, not live clients. If setup fails partway,
        undo what it created before raising.
        """

    def share(self, handle: dict[str, Any]) -> Any:
        """Return what the children get as their `parent`, e.g. clients for
        the project this seed created. Defaults to the handle.

        Called before the children are set up and again before they're
        cleaned up, possibly in another process, so build it from the handle.
        """
        return handle

    def cleanup(self, handle: dict[str, Any]) -> None:
        """Release the fixture. Default is a no-op. May be async."""

    def load_cached(self, key: str) -> dict[str, Any] | None:
        """Return the handle a cache shared between machines, like a bucket,
        has for this seed with key, or None. Defaults to None. May be async.

        Only called for cached seeds that eac's local seed cache doesn't
        have. A handle it returns is used instead of setting the seed and its
        children up. If it raises, the seed is set up instead.
        """
        return None

    def save_cached(self, key: str, handle: dict[str, Any]) -> None:
        """Save the handle a cached seed was just set up with, children's
        included, for load_cached() to return. A failure only warns, since
        the fixture exists either way. Default is a no-op. May be async."""

    def delete_cached(self, key: str) -> None:
        """Remove this seed from the shared cache before eac tears it down,
        so no machine loads a deleted fixture. key is the one it was set up
        with, which differs from key() once the seed has changed, as when
        pruning. If it raises, the seed isn't torn down and stays cached.
        Default is a no-op. May be async."""


def current_week_salt() -> str:
    """The current ISO week in UTC, e.g. "2026-W45". Salt a key with it to
    reseed weekly."""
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
