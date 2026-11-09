from __future__ import annotations

import glob
import hashlib
import inspect
import json
import os

from abc import ABC, abstractmethod
from dataclasses import dataclass, field
from datetime import datetime
from typing import TYPE_CHECKING, Any, ClassVar, Iterable, Sequence

if TYPE_CHECKING:
    from eac.judge.judge import Judge
    from eac.seed.seed import Seed


@dataclass(frozen=True)
class LLMMetrics:
    """LLM usage. Every field defaults to 0."""

    input_tokens: float = 0
    output_tokens: float = 0
    total_tokens: float = 0
    cache_read_tokens: float = 0
    cache_write_tokens: float = 0
    reasoning_tokens: float = 0
    llm_duration_seconds: float = 0
    llm_calls: int = 0
    tool_calls: int = 0
    cost_usd: float = 0


@dataclass(frozen=True)
class Score:
    """A judgement, 0..1. None is a diagnostic: recorded and shown, but it
    does not gate the verdict."""

    name: str
    score: float | None = None
    label: str | None = None
    explanation: str | None = None
    metadata: dict[str, Any] = field(default_factory=dict)
    #: What an LLM judge spent producing this score.
    llm_judge_metrics: LLMMetrics | None = None

    def __post_init__(self) -> None:
        if self.score is not None and not (0.0 <= self.score <= 1.0):
            raise ValueError(f"score must be between 0 and 1, got {self.score}")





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
    #: Named groups `eac --split` picks cases by.
    splits: Sequence[str] = ()
    #: A disabled case runs only when picked by name or by one of its splits.
    enabled: bool = True
    seeds: Sequence[Seed] = ()
    judges: Sequence[Judge] = ()
    #: Reuse cached seeds. Set False for a case that changes its fixtures:
    #: its seeds are then set up fresh for it and cleaned up after the run.
    cache: bool = True

    def __post_init__(self) -> None:
        from eac.seed.seed import walk

        # Runners and judges look seeds up by name, children included.
        names = [seed.name for seed in walk(self.seeds)]
        duplicates = sorted({name for name in names if names.count(name) > 1})
        if duplicates:
            raise ValueError(f"case {self.name!r} has more than one seed named {', '.join(duplicates)}")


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
    #: Judges `eac online judge --judge` can pick from. Production records
    #: have no expected_output, so a judge that needs one returns None.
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
        # --judge-args are keyed by judge name and always optional.
        args_models: dict[str, Any] = {}
        for judge in self.all_judges():
            if judge.args_model is None:
                continue
            if args_models.setdefault(judge.name, judge.args_model) is not judge.args_model:
                raise ValueError(
                    f"dataset {self.name!r} has judges named {judge.name!r} with different "
                    f"args models, which --judge-args can't tell apart"
                )
            try:
                judge.args_model.model_validate({})
            except Exception as exc:
                raise ValueError(
                    f"dataset {self.name!r}: judge {judge.name!r} needs args, but --judge-args "
                    f"are optional, so give every field of its args_model a default ({exc})"
                ) from None

    def all_judges(self) -> list[Judge]:
        """Every judge the dataset uses, online and offline."""
        cases = self.offline.cases if self.offline is not None else []
        return [*self.online_judges, *(judge for case in cases for judge in case.judges)]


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
