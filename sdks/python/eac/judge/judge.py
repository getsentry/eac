from __future__ import annotations

from abc import ABC, abstractmethod
from typing import TYPE_CHECKING, Any, ClassVar, Sequence

if TYPE_CHECKING:
    from eac.credential import Credential
    from eac.models import AgentRun, AgentTrace, Case, Score


class Judge(ABC):
    """Scores a case's run results from 0 to 1."""

    #: What its scores are called, and what --judge-args are keyed by.
    name: ClassVar[str]

    #: The --judge-args given under this judge's name, as given. eac sets them
    #: on a copy of the judge, one per distinct args, before judging. Checking
    #: them is up to you.
    args: dict[str, Any] = {}

    #: What judging needs, such as an LLM provider's key or what
    #: get_agent_trace() reads traces with. eac checks them before the judge
    #: phase.
    credentials: Sequence[Credential] = ()

    @abstractmethod
    def judge(self, case: Case, *, seed_results: dict[str, dict[str, Any]], agent_trace: Any = None) -> Score | None:
        """Score `case.run_results`, or return None if this judge doesn't apply to
        the case, e.g. one without the expected output it compares against.

        Cases whose runner raised are never judged. `seed_results` maps each
        of the case's seed names to what its setup() returned, and is empty
        online. `agent_trace` is the trace a judge's get_agent_trace() found,
        or None.
        """

    def get_agent_trace(self, run: AgentRun) -> AgentTrace | None:
        """Return the agent trace of `run`, e.g. from Sentry, or None if there
        isn't one. Defaults to None.

        Before judging a case, eac asks its judges in order and gives the
        first trace found to all of them. Each class's implementation is
        asked once per case. The trace is saved in the run, so judging it
        again doesn't fetch it again.
        """
        return None
