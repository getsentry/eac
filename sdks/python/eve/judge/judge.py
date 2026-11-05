from abc import ABC, abstractmethod
from typing import ClassVar, Any


class Judge(ABC):
    name: ClassVar[str]

    #: Also judge cases whose execution raised.
    run_on_error: ClassVar[bool] = False

    #: Compares against case.expected_output. Production records have none,
    #: so these are rejected as online judges instead of scoring zero.
    needs_expected: ClassVar[bool] = False

    @abstractmethod
    def judge(self, *, case: Case, output: dict[str, Any] | None) -> Score:
        """Return a Score. May be async."""