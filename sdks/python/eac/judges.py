from __future__ import annotations

import re

from typing import Any, ClassVar, Sequence

from eac.judge.judge import Judge
from eac.models import Case, Score


def _field(output: dict[str, Any] | None, key: str) -> str:
    if not output:
        return ""
    value = output.get(key)
    return value if isinstance(value, str) else ("" if value is None else str(value))


class Contains(Judge):
    """Fraction of the given substrings present in a field of the output."""

    name: ClassVar[str] = "contains"

    def __init__(self, substrings: Sequence[str], *, field: str = "response", case_sensitive: bool = False):
        if not substrings:
            raise ValueError("Contains needs at least one substring")
        self.substrings = list(substrings)
        self.field = field
        self.case_sensitive = case_sensitive

    def judge(
        self,
        *,
        case_output: dict[str, Any],
        case: Case,
        seed_results: dict[str, dict[str, Any]],
        agent_trace: Any = None,
    ) -> Score:
        text = _field(case_output, self.field)
        if not self.case_sensitive:
            text = text.lower()
        wanted = [s if self.case_sensitive else s.lower() for s in self.substrings]
        missed = [s for s in wanted if s not in text]
        return Score(
            name=self.name,
            score=(len(wanted) - len(missed)) / len(wanted),
            explanation=None if not missed else f"missing: {', '.join(missed)}",
            metadata={"missing": missed, "field": self.field},
        )


class Equals(Judge):
    """Exact match of a field against the case's expected_output. Doesn't
    apply to cases without one, like online records."""

    name: ClassVar[str] = "equals"

    def __init__(self, *, field: str = "response"):
        self.field = field

    def judge(
        self,
        *,
        case_output: dict[str, Any],
        case: Case,
        seed_results: dict[str, dict[str, Any]],
        agent_trace: Any = None,
    ) -> Score | None:
        if self.field not in case.expected_output:
            return None
        expected = case.expected_output[self.field]
        actual = case_output.get(self.field)
        ok = expected == actual
        return Score(
            name=self.name,
            score=1.0 if ok else 0.0,
            explanation=None if ok else f"expected {expected!r}, got {actual!r}",
            metadata={"field": self.field},
        )
