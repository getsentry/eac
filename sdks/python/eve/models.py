from __future__ import annotations

import glob
import hashlib
import inspect
import json
import os

from abc import ABC, abstractmethod
from dataclasses import dataclass, field
from datetime import datetime
from typing import Any, ClassVar, Iterable, Sequence


@dataclass(frozen=True)
class Score:
    """A judgement, 0..1. None is a diagnostic: recorded and shown, but it
    does not gate the verdict."""

    name: str
    score: float | None = None
    label: str | None = None
    explanation: str | None = None
    metadata: dict[str, Any] = field(default_factory=dict)

    def __post_init__(self) -> None:
        if self.score is not None and not (0.0 <= self.score <= 1.0):
            raise ValueError(f"score must be between 0 and 1, got {self.score}")




class Seed(ABC):
    """A fixture a case needs before it can run."""

    name: ClassVar[str]

    #: Reuse the fixture across runs while its key matches. Set False for one
    #: the system under test changes: it's set up for each run and torn down
    #: after.
    cache: ClassVar[bool] = True

    def key(self) -> str:
        """Content hash. Seeds sharing a key are set up once and shared, so
        cover everything that changes what setup() produces."""
        return stable_hash({"seed": self.name})

    @abstractmethod
    def setup(self) -> dict[str, Any]:
        """Create the fixture and return a handle.

        The handle is written to seeds.json and read back by a later phase,
        so return ids and URLs, not live clients.
        """

    def teardown(self, handle: dict[str, Any]) -> None:
        """Release the fixture. Default is a no-op."""


@dataclass
class Context:
    """What an OfflineRunner is given alongside its case."""

    seeds: dict[str, dict[str, Any]] = field(default_factory=dict)
    #: The run's --args.
    args: dict[str, Any] = field(default_factory=dict)
    #: Tag the system's agent run with this, so its trace can be found for judging.
    conversation_id: str | None = None

    def seed(self, name: str) -> dict[str, Any]:
        try:
            return self.seeds[name]
        except KeyError:
            known = ", ".join(sorted(self.seeds)) or "(none)"
            raise KeyError(f"no seed named {name!r} in this case; available: {known}") from None


@dataclass(frozen=True)
class Case:
    name: str
    input: dict[str, Any] = field(default_factory=dict)
    expected_output: dict[str, Any] = field(default_factory=dict)
    #: Named groups `eve --split` picks cases by.
    splits: Sequence[str] = ()
    #: A disabled case runs only when picked by name or by one of its splits.
    enabled: bool = True
    seeds: Sequence[Seed] = ()
    judges: Sequence[Judge] = ()


@dataclass(frozen=True)
class Record:
    """One thing the system already did, as observed in production."""

    id: str
    input: dict[str, Any] = field(default_factory=dict)
    output: dict[str, Any] = field(default_factory=dict)
    #: The production run's agent trace, for the traces plugin.
    conversation_id: str | None = None


class OfflineRunner(ABC):
    """Calls the system under test on the dataset's cases.

    A subclass with its own config must forward cases:

        def __init__(self, model, **kw):
            super().__init__(**kw)
            self.model = model
    """

    def __init__(self, cases: Sequence[Case] = ()):
        self.cases = list(cases)
        seen: set[str] = set()
        for case in self.cases:
            if case.name in seen:
                raise ValueError(f"duplicate case name {case.name!r}")
            seen.add(case.name)

    @abstractmethod
    def execute(self, case: Case, ctx: Context) -> dict[str, Any]:
        """Run the case and return JSON-serializable output. May be async."""


class OnlineRunner(ABC):
    """Reads output the system already produced in production."""

    @abstractmethod
    def fetch(self, since: datetime, until: datetime, limit: int) -> Iterable[Record]:
        """At most `limit` records observed in [since, until). May be async."""


@dataclass(frozen=True)
class Dataset:
    name: str
    offline: OfflineRunner | None = None
    online: OnlineRunner | None = None
    #: Judges `eve online judge --judge` can pick from. Must not need expected_output.
    online_judges: Sequence[Judge] = ()

    def __post_init__(self) -> None:
        if self.offline is None and self.online is None:
            raise ValueError(f"dataset {self.name!r} needs an offline runner, an online runner, or both")
        if self.online is not None and not self.online_judges:
            raise ValueError(f"dataset {self.name!r} has an online runner but no online_judges")
        if self.online is None and self.online_judges:
            raise ValueError(f"dataset {self.name!r} has online_judges but no online runner")
        names = [judge.name for judge in self.online_judges]
        if len(names) != len(set(names)):
            raise ValueError(f"dataset {self.name!r} has duplicate online judge names")
        bad = [judge.name for judge in self.online_judges if judge.needs_expected]
        if bad:
            raise ValueError(
                f"dataset {self.name!r}: online judges need expected_output, which "
                f"production records do not have: {', '.join(bad)}"
            )


def stable_hash(value: Any) -> str:
    """A short, deterministic hash of any JSON-able value."""
    return hashlib.sha256(json.dumps(value, sort_keys=True, default=str).encode()).hexdigest()[:16]


def from_jsonl(pattern: str, *, judges: Sequence[Judge] = (), splits: Sequence[str] = ()) -> list[Case]:
    """Cases from JSONL files, relative to the file that calls this.

    Each line is {"name", "input", "expected_output"}.
    """
    root = os.path.dirname(os.path.abspath(inspect.stack()[1].filename))
    paths = sorted(glob.glob(os.path.join(root, pattern)))
    if not paths:
        raise FileNotFoundError(f"no files matched {pattern!r} under {root}")

    out: list[Case] = []
    for path in paths:
        with open(path, encoding="utf-8") as handle:
            for lineno, line in enumerate(handle, 1):
                if not line.strip():
                    continue
                try:
                    row = json.loads(line)
                except json.JSONDecodeError as exc:
                    raise ValueError(f"{path}:{lineno}: {exc}") from None
                if "name" not in row:
                    raise ValueError(f'{path}:{lineno}: every row needs a "name"')
                out.append(
                    Case(
                        name=row["name"],
                        input=row.get("input", {}),
                        expected_output=row.get("expected_output", {}),
                        splits=tuple(row.get("splits", ())) + tuple(splits),
                        judges=judges,
                    )
                )
    return out
