from __future__ import annotations

import functools
import inspect
import sys

from abc import ABC, abstractmethod
from typing import Any, ClassVar, Sequence

from eac.credential import Credential
from eac.models import stable_hash


class Seed(ABC):
    """A fixture a case needs before it can run."""

    name: ClassVar[str]

    #: Set False for a fixture that can never be reused, like an in-memory
    #: fake. A case that changes its fixtures sets Case(cache=False) instead.
    cacheable: ClassVar[bool] = True

    #: What setting this seed up and cleaning it up needs. eac checks them
    #: before seeding and tearing down.
    credentials: Sequence[Credential] = ()

    def key(self) -> str:
        """Return a hash of everything that changes what setup() produces.
        Seeds with the same key are set up once and shared.

        The default hashes the seed's module source, so editing a seed reseeds
        it. Override it when instances differ by constructor arguments.
        """
        return stable_hash({"seed": self.name, "source": stable_hash(_module_source(type(self)))})

    @abstractmethod
    def setup(self) -> dict[str, Any]:
        """Create the fixture and return its results, like ids and URLs.

        They're saved to seeds.json and read back by a later phase, so return
        plain JSON, not live clients. If setup fails partway, undo what it
        created before raising.
        """

    def cleanup(self, seed_results: dict[str, Any]) -> None:
        """Release the fixture. Default is a no-op."""

    def load_cached(self, key: str) -> dict[str, Any] | None:
        """Return the seed results a cache shared between machines, like a
        bucket, has for this seed with key, or None. Defaults to None.

        Only called for cached seeds that eac's local seed cache doesn't
        have. Results it returns are used instead of setting the seed up. If
        it raises, the seed is set up instead.
        """
        return None

    def save_cached(self, key: str, seed_results: dict[str, Any]) -> None:
        """Save the results a cached seed was just set up with, for
        load_cached() to return. A failure only warns, since the fixture
        exists either way. Default is a no-op."""

    def delete_cached(self, key: str) -> None:
        """Remove this seed from the shared cache before eac tears it down,
        so no machine loads a deleted fixture. key is the one it was set up
        with, which differs from key() once the seed has changed, as when
        pruning. If it raises, the seed isn't torn down and stays cached.
        Default is a no-op."""


@functools.cache
def _module_source(cls: type) -> str:
    module = sys.modules.get(cls.__module__)
    try:
        return inspect.getsource(module) if module is not None else cls.__qualname__
    except (OSError, TypeError):
        return cls.__qualname__
