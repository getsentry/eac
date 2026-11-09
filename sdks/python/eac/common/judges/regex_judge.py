from __future__ import annotations

from typing import Any, Callable, ClassVar, Sequence
import re
from eac.judge.judge import Judge
from eac.models import Case, Score

OutputLambda = Callable[[dict[str, Any] | None], str]

class Regex(Judge):
    """Fraction of the given patterns that match a field of the output."""

    name: ClassVar[str] = "regex"
    # Lambda to extract the text to match from the case output.
    output_lambda: OutputLambda | None = None

    def __init__(
        self,
        patterns: Sequence[str], # TODO: Type?
        *,
        output_lambda: OutputLambda | None = None,
    ):
        if not patterns:
            raise ValueError("Regex needs at least one pattern")
        
        self.patterns = [re.compile(p) for p in patterns]
        self.output_lambda = output_lambda

    def judge(
        self,
        *,
        case: Case,
        case_output: dict[str, Any] | None,
        seed_results: dict[str, dict[str, Any]],
        agent_trace: Any = None,
    ) -> Score:
        # TODO
        text = self.output_lambda(case_output)
        matched = [p.pattern for p in self.patterns if p.search(text)]
        missed = [p.pattern for p in self.patterns if not p.search(text)]
        return Score(
            name=self.name,
            score=len(matched) / len(self.patterns),
            explanation=None if not missed else f"no match for: {', '.join(missed)}",
            metadata={"matched": matched, "missed": missed, "field": self.field},
        )
