from __future__ import annotations

from abc import ABC, abstractmethod
from typing import TYPE_CHECKING, Any, ClassVar, Literal, Sequence

if TYPE_CHECKING:
    from atif.v2 import AtifTrajectoriesDocument

    from eac.credential import Credential
    from eac.models import Case, Score


class Judge(ABC):
    """Scores a case's run results from 0 to 1."""

    #: What its scores are called, and what --judge-args are keyed by.
    name: ClassVar[str]

    #: The lowest score `conclusion()` passes, above 0 and up to 1.
    threshold: float = 1.0

    #: The --judge-args given under this judge's name, as given. eac sets them
    #: on a copy of the judge, one per distinct args, before judging. Checking
    #: them is up to you.
    args: dict[str, Any] = {}

    #: What judging needs, such as an LLM provider's key. eac checks them
    #: before the judge phase.
    credentials: Sequence[Credential] = ()

    @abstractmethod
    def judge(self, case: Case, atif: AtifTrajectoriesDocument, /) -> Score | None:
        """Score `case.run_results`, or return None if this judge doesn't apply to
        the case, e.g. one without the expected output it compares against.

        Cases whose runner raised are never judged. `atif` is the agent's
        run, from the runner, as the atif package's model of an ATIF
        trajectories document.
        """

    def conclusion(self, score: Score, /) -> Literal["passed", "failed", "error"] | None:
        """Whether the score passed, failed or errored, or None if it doesn't
        count toward pass or fail. A case's status is the worst of its scores'
        conclusions.

        A score passes at `threshold` or above, and metrics and scores of None
        don't count. Override this to decide another way, like failing a case
        on a metric.
        """
        if score.type == "metric" or score.score is None:
            return None
        return "passed" if score.score >= self.threshold else "failed"
