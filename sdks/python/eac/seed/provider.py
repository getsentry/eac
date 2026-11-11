from __future__ import annotations

from abc import ABC, abstractmethod
from dataclasses import dataclass
from typing import Any, Iterable


@dataclass(frozen=True)
class SeedRef:
    """A cached seed, as a seed cache provider files it."""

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

    eac looks a cached seed up here after its local seed cache and before
    setting it up, saves each one it sets up, and deletes the ones it prunes.
    Name it under offline.seed_cache_provider in eac.yml, or in a dataset.yml
    for that dataset alone; eac builds it with the entry's config as keyword
    arguments. Every method may be async.
    """

    @abstractmethod
    def get(self, ref: SeedRef) -> dict[str, Any] | None:
        """The handle saved for this seed, or None."""

    @abstractmethod
    def put(self, ref: SeedRef, handle: dict[str, Any]) -> None:
        """Save a seed's handle."""

    @abstractmethod
    def delete(self, ref: SeedRef) -> None:
        """Forget a seed. Forgetting one that isn't saved is not an error."""

    @abstractmethod
    def list(self) -> Iterable[CachedSeed]:
        """Every saved seed, so `eac offline prune` can find the ones no
        case uses anymore."""
