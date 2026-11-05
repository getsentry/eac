from __future__ import annotations

import re

from typing import Any, ClassVar, Sequence

from eve.models import Case, Judge, Score


def _field(output: dict[str, Any] | None, key: str) -> str:
    if not output:
        return ""
    value = output.get(key)
    return value if isinstance(value, str) else ("" if value is None else str(value))


class Regex(Judge):
    """Fraction of the given patterns that match a field of the output."""

    name: ClassVar[str] = "regex"

    def __init__(self, patterns: Sequence[str], *, field: str = "response"):
        if not patterns:
            raise ValueError("Regex needs at least one pattern")
        self.patterns = [re.compile(p) for p in patterns]
        self.field = field

    def judge(self, *, case: Case, output: dict[str, Any] | None) -> Score:
        text = _field(output, self.field)
        matched = [p.pattern for p in self.patterns if p.search(text)]
        missed = [p.pattern for p in self.patterns if not p.search(text)]
        return Score(
            name=self.name,
            score=len(matched) / len(self.patterns),
            explanation=None if not missed else f"no match for: {', '.join(missed)}",
            metadata={"matched": matched, "missed": missed, "field": self.field},
        )


class Contains(Judge):
    """Fraction of the given substrings present in a field of the output."""

    name: ClassVar[str] = "contains"

    def __init__(self, substrings: Sequence[str], *, field: str = "response", case_sensitive: bool = False):
        if not substrings:
            raise ValueError("Contains needs at least one substring")
        self.substrings = list(substrings)
        self.field = field
        self.case_sensitive = case_sensitive

    def judge(self, *, case: Case, output: dict[str, Any] | None) -> Score:
        text = _field(output, self.field)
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
    """Exact match of a field against the case's expected_output."""

    name: ClassVar[str] = "equals"
    needs_expected: ClassVar[bool] = True

    def __init__(self, *, field: str = "response"):
        self.field = field

    def judge(self, *, case: Case, output: dict[str, Any] | None) -> Score:
        expected = case.expected_output.get(self.field)
        actual = (output or {}).get(self.field)
        ok = expected == actual
        return Score(
            name=self.name,
            score=1.0 if ok else 0.0,
            explanation=None if ok else f"expected {expected!r}, got {actual!r}",
            metadata={"field": self.field},
        )
