from __future__ import annotations

from abc import ABC, abstractmethod
from dataclasses import dataclass
from typing import Any, Iterable, Sequence

from eac.credential import Credential


@dataclass(frozen=True)
class SeedRef:
    """Identifies a cached seed."""

    #: The dataset's name, from its dataset.yml.
    dataset: str
    name: str
    key: str


@dataclass(frozen=True)
class CachedSeed:
    ref: SeedRef
    handle: dict[str, Any]


class SeedCacheProvider(ABC):
    """Shares cached seeds between machines, e.g. in a GCS bucket.

    eac checks it after the local seed cache and before setting a seed up,
    saves every seed it sets up, and deletes the ones it prunes. Configure it
    under `offline.seed_cache_provider` in eac.yml, or in a dataset.yml for
    that dataset alone. eac builds it with the entry's config as keyword
    arguments. Every method may be async.
    """

    #: What the provider needs. eac checks them before the phases that use
    #: it, so build clients when they're first used, not in __init__.
    credentials: Sequence[Credential] = ()

    @abstractmethod
    def get(self, ref: SeedRef) -> dict[str, Any] | None:
        """Return the handle saved for this seed, or None."""

    @abstractmethod
    def put(self, ref: SeedRef, handle: dict[str, Any]) -> None:
        """Save a seed's handle."""

    @abstractmethod
    def delete(self, ref: SeedRef) -> None:
        """Delete a saved seed. Deleting one that isn't saved is not an error."""

    @abstractmethod
    def list(self) -> Iterable[CachedSeed]:
        """Return every saved seed. `eac offline prune` uses this to find seeds
        no case uses."""
