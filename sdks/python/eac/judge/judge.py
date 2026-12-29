from __future__ import annotations

from abc import ABC, abstractmethod
from typing import TYPE_CHECKING, Any, ClassVar, Sequence

if TYPE_CHECKING:
    from atif.v2 import AtifTrajectoriesDocument

    from eac.credential import Credential
    from eac.models import Case, Score


class Judge(ABC):
    """Scores a case's run results from 0 to 1."""

    #: What its scores are called, and what --judge-args are keyed by.
    name: ClassVar[str]

    #: The lowest score that passes, above 0 and up to 1.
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
