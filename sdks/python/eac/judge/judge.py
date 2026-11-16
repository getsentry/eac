from __future__ import annotations

from abc import ABC, abstractmethod
from typing import TYPE_CHECKING, Any, ClassVar, Sequence

if TYPE_CHECKING:
    from eac.credential import Credential
    from eac.models import AgentRun, AgentTrace, Case, Score


class Judge(ABC):
    name: ClassVar[str]

    #: Validates the `--judge-args` given under this judge's name. Usually a
    #: pydantic model, but anything with model_validate() and
    #: model_json_schema() works. Args are optional, so every field needs a
    #: default. None means the judge takes no args.
    args_model: ClassVar[type[Any] | None] = None

    #: This run's validated args. eac sets them on a copy of the judge before
    #: judging.
    args: Any = None

    #: What judging needs, such as an LLM provider's key or what
    #: get_agent_trace() reads traces with. eac checks them before the judge
    #: phase.
    credentials: Sequence[Credential] = ()

    def with_args(self, args: dict[str, Any] | None) -> Judge:
        
        """Return this judge configured by `--judge-args`. Raise ValueError for
        invalid args."""
        if self.args_model is None:
            raise ValueError("Judge does not accept args")
        
        self.args = self.args_model.model_validate(args)
        return self

    @abstractmethod
    def judge(
        self,
        *,
        case_output: dict[str, Any],
        case: Case,
        seed_results: dict[str, dict[str, Any]], # TODO: Type?
        agent_trace: Any = None, # TODO: Type?
    ) -> Score | None:
        """Return a Score, or None if this judge doesn't apply to the case,
        e.g. one without the expected output it compares against. May be async.

        Cases whose execution raised are never judged. `seed_results` maps
        each of the case's seed names to its handle and is empty for online
        records. `agent_trace` is the trace a judge's get_agent_trace()
        found, or None.
        """

    def get_agent_trace(self, run: AgentRun) -> AgentTrace | None:
        """Return the agent trace of `run`, e.g. from Sentry, or None if there
        isn't one. Defaults to None. May be async.

        Before judging a case, eac asks its judges in order and gives the
        first trace found to all of them. Each class's implementation is
        asked once per case. The trace is saved in the run, so judging it
        again doesn't fetch it again.
        """
        return None
