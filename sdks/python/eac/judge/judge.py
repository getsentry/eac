from __future__ import annotations

from abc import ABC, abstractmethod
from typing import TYPE_CHECKING, Any, ClassVar

if TYPE_CHECKING:
    from eac.models import Case, Score


class Judge(ABC):
    name: ClassVar[str]

    #: What `--judge-args` this judge takes, under its name: a pydantic model,
    #: or anything with model_validate() and model_json_schema(). Args are
    #: always optional, so every field needs a default. None takes no args.
    args_model: ClassVar[type[Any] | None] = None

    #: This run's args, validated against args_model. eac sets them on a copy
    #: of the judge before judging; None without an args_model.
    args: Any = None

    def with_args(self, args: dict[str, Any] | None) -> Judge:
        
        """Return this judge configured by `--judge-args`.

        Every selected judge receives the same args, so ignore keys this judge doesn't read.
        Prefer parsing them into a Pydantic model; raise `ValueError` for invalid args.
        """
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
        """Return a Score, or None if this judge doesn't apply, e.g. to a case
        without the expected output it compares against. May be async.

        Only cases that ran are judged: one whose execution raised gets no
        scores. `seed_results` maps each of the case's seed names to its
        handle; online records have none. `agent_trace` is the trace from the
        agent trace provider, or None when there isn't one, so handle that.
        """
