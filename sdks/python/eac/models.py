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
    from eac.credential import Credential
    from eac.judge.judge import Judge
    from eac.seed.seed import Seed


@dataclass(frozen=True)
class LLMMetrics:
    """LLM usage."""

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
    """A judgement between 0 and 1. A None score is recorded and shown but
    doesn't gate the verdict."""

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
    #: Set False for a case that changes its fixtures. Its seeds are then set
    #: up fresh for it and cleaned up after the run.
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
    #: Lets judges fetch the production run's agent trace.
    conversation_id: str | None = None


@dataclass(frozen=True)
class AgentRun:
    """The agent run a judge's get_agent_trace() looks the trace up by."""

    #: What the run was tagged with: Context.conversation_id offline, or the
    #: Record's conversation_id online.
    conversation_id: str
    #: The dataset's name, from its dataset.yml.
    dataset: str
    #: The production agent, from dataset.yml's `agent`.
    agent: str | None
    #: The case's name, or the record's id online.
    case: str
    #: When the case ran. None for production records.
    started_at: datetime | None = None
    ended_at: datetime | None = None


@dataclass(frozen=True)
class AgentTrace:
    """A run's agent trace and the LLM usage it records. The usage replaces
    what the runner reported."""

    trace: Any
    metrics: LLMMetrics | None = None


class OfflineRunner(ABC):
    """Calls the system under test on the dataset's cases.

    Reference it from `offline.runner` in dataset.yml, as a configured instance
    or a subclass that takes no arguments.
    """

    @abstractmethod
    def execute(self, case: Case, ctx: Context) -> dict[str, Any]:
        """Run the case and return its output as a JSON-serializable dict.
        May be async."""

    def credentials(self, args: dict[str, Any]) -> Sequence[Credential]:
        """What running cases with these --args needs. eac checks them
        before the collect phase. Defaults to none."""
        return ()


class OnlineRunner(ABC):
    """Reads output the system already produced in production.

    Reference it from `online.runner` in dataset.yml, next to the `judges`
    that score its records.
    """

    @abstractmethod
    def fetch(self, since: datetime, until: datetime, limit: int) -> Iterable[Record]:
        """Return at most `limit` Records observed in [since, until). May be
        async."""

    def credentials(self, args: dict[str, Any]) -> Sequence[Credential]:
        """What fetching records with these --args needs. eac checks them
        before the collect phase. Defaults to none."""
        return ()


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
