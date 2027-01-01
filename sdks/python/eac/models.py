from __future__ import annotations

import glob
import hashlib
import inspect
import json
import math
import os
from collections.abc import Mapping, Sequence
from dataclasses import dataclass, field
from datetime import datetime
from enum import StrEnum
from typing import TYPE_CHECKING, Any, Literal

if TYPE_CHECKING:
    from eac.judge import Judge
    from eac.fixture import Fixture

@dataclass(frozen=True)
class LLMMetrics:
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


class Conclusion(StrEnum):
    PASSED = "passed"
    FAILED = "failed"
    ERROR = "error"


@dataclass(frozen=True)
class Score:
    #: Usually the judge's name.
    name: str
    #: From 0 to 1. None is recorded but doesn't count toward pass or fail.
    score: float | None = None
    explanation: str | None = None
    metadata: dict[str, Any] = field(default_factory=dict)
    #: What an LLM judge spent producing this score.
    llm_judge_metrics: LLMMetrics | None = None
    #: "metric" for a count per item instead of a score. See `Score.metric()`.
    type: Literal["standard", "metric"] = "standard"
    #: A metric's count for each item, in display order.
    items: Mapping[str, float] = field(default_factory=dict)

    def __post_init__(self) -> None:
        if self.type == "metric":
            if self.score is not None:
                raise ValueError("a metric has items instead of a score")
            if not self.items:
                raise ValueError("a metric needs at least one item")
            for item, count in self.items.items():
                if not isinstance(count, (int, float)) or not 0 <= count < math.inf:
                    raise ValueError(f"metric item {item!r} needs a count of 0 or more, got {count!r}")
        elif self.items:
            raise ValueError("only a metric has items")
        elif self.score is not None and not (0.0 <= self.score <= 1.0):
            raise ValueError(f"score must be between 0 and 1, got {self.score}")

    @classmethod
    def passed(
        cls,
        name: str,
        explanation: str | None = None,
        *,
        metadata: dict[str, Any] | None = None,
        llm_judge_metrics: LLMMetrics | None = None,
    ) -> Score:
        return cls(
            name=name,
            score=1.0,
            explanation=explanation,
            metadata=metadata or {},
            llm_judge_metrics=llm_judge_metrics,
        )

    @classmethod
    def failed(
        cls,
        name: str,
        explanation: str | None = None,
        *,
        metadata: dict[str, Any] | None = None,
        llm_judge_metrics: LLMMetrics | None = None,
    ) -> Score:
        return cls(
            name=name,
            score=0.0,
            explanation=explanation,
            metadata=metadata or {},
            llm_judge_metrics=llm_judge_metrics,
        )

    @classmethod
    def not_applicable(
        cls,
        name: str,
        explanation: str | None = None,
        *,
        metadata: dict[str, Any] | None = None,
        llm_judge_metrics: LLMMetrics | None = None,
    ) -> Score:
        """A score of None, for a judge that doesn't apply to the case. It's
        recorded with its explanation but doesn't count toward pass or fail."""
        return cls(
            name=name,
            explanation=explanation,
            metadata=metadata or {},
            llm_judge_metrics=llm_judge_metrics,
        )

    @classmethod
    def metric(
        cls,
        name: str,
        items: Mapping[str, float],
        explanation: str | None = None,
        *,
        metadata: dict[str, Any] | None = None,
        llm_judge_metrics: LLMMetrics | None = None,
    ) -> Score:
        """A count per item, like each tool the agent called, which doesn't
        count toward pass or fail by default. True and False count as 1 and 0."""
        return cls(
            name=name,
            type="metric",
            items=items,
            explanation=explanation,
            metadata=metadata or {},
            llm_judge_metrics=llm_judge_metrics,
        )


@dataclass(frozen=True)
class Case:
    """An offline case to run, or a production run an OnlineRunner collected."""

    name: str
    input: dict[str, Any] = field(default_factory=dict)
    expected_output: dict[str, Any] = field(default_factory=dict)
    #: What the system produced, which judges score. An OnlineRunner sets it
    #: on the cases it collects. Offline, eac sets it to what the runner
    #: returned before judging.
    run_results: dict[str, Any] = field(default_factory=dict)
    #: The ID the agent's run was tagged with. Set like `run_results`.
    conversation_id: str | None = None
    #: What each of the case's fixtures' setup() returned, by fixture name. eac
    #: sets it before running and judging. Empty online.
    fixture_results: dict[str, dict[str, Any]] = field(default_factory=dict)
    #: Named groups `eac --split` picks cases by.
    splits: Sequence[str] = ()
    #: A disabled case runs only when picked by name or by one of its splits.
    enabled: bool = True
    fixtures: Sequence[Fixture] = ()
    judges: Sequence[Judge] = ()
    #: Set False when the case changes its fixtures or can't reuse them. Its
    #: fixtures are then set up fresh and cleaned up after the run.
    cache: bool = True

    def __post_init__(self) -> None:
        # Runners and judges look fixtures up by name.
        names = [fixture.name for fixture in self.fixtures]
        if duplicates := sorted({name for name in names if names.count(name) > 1}):
            raise ValueError(f"case {self.name!r} has more than one fixture named {', '.join(duplicates)}")


@dataclass(frozen=True)
class Window:
    """The production runs an OnlineRunner collects: at most `limit` of them,
    from `since` up to, but not including, `until`, sampled at
    `sample_rate`."""

    since: datetime
    until: datetime
    limit: int
    sample_rate: float = 1.0

    def __post_init__(self) -> None:
        if not 0 < self.sample_rate <= 1:
            raise ValueError(f"sample_rate must be more than 0 and at most 1, got {self.sample_rate}")

    def samples(self, key: Any) -> bool:
        """Whether the run with this id, like its conversation id, is in the sample.
        It hashes the id, so reruns pick the same runs."""
        digest = hashlib.sha256(str(key).encode()).digest()
        return int.from_bytes(digest[:8], "big") < self.sample_rate * 2**64


def stable_hash(value: Any) -> str:
    """A short, deterministic hash of any JSON-able value."""
    return hashlib.sha256(json.dumps(value, sort_keys=True, default=str).encode()).hexdigest()[:16]


def from_jsonl(pattern: str, *, judges: Sequence[Judge] = (), splits: Sequence[str] = ()) -> list[Case]:
    """Cases from JSONL files, relative to the file that calls this.

    Each line is {"name", "input", "expected_output", "splits"}.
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
