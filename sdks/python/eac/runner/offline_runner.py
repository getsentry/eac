from __future__ import annotations

from abc import abstractmethod
from typing import TYPE_CHECKING, Any

from eac.models import Case
from eac.runner.runner import Runner

if TYPE_CHECKING:
    from atif.v2 import AtifTrajectoriesDocument


class OfflineRunner(Runner):
    """Calls the system under test on the dataset's cases.

    Reference it from `offline.runner` in dataset.yml, as a configured instance
    or a subclass that takes no arguments.
    """

    @abstractmethod
    def run_case(self, case: Case) -> tuple[dict[str, Any], AtifTrajectoriesDocument]:
        """Run the case, and return its results as a JSON-serializable dict
        and the agent's trace, which every judge gets as `agent_trace`: the
        atif package's model of an ATIF trajectories document, like
        `atif.load_trajectories()` returns. Raise if there isn't one, which
        errors the case.
        """
