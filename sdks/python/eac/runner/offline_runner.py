from __future__ import annotations

from abc import abstractmethod
from typing import TYPE_CHECKING, Any

from eac.models import Case
from eac.runner.runner import Runner

if TYPE_CHECKING:
    from eac.protocol import AgentTrajectory


class OfflineRunner(Runner):
    """Calls the system under test on the dataset's cases.

    Reference it from `offline.runner` in dataset.yml, as a configured instance
    or a subclass that takes no arguments.
    """

    @abstractmethod
    def run_case(self, case: Case, *, conversation_id: str) -> tuple[dict[str, Any], AgentTrajectory]:
        """Run the case, and return its results as a JSON-serializable dict
        and the agent's trajectory in ATIF, which every judge gets as
        `agent_trajectory`. Build the trajectory as the agent runs, or fetch
        its traces, e.g. from Sentry with from_otel(). Raise if there isn't
        one, which errors the case.

        Tag the agent's run with `conversation_id`.
        """
