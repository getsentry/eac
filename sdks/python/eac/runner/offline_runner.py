from __future__ import annotations

from abc import abstractmethod
from typing import Any

from eac.models import Case
from eac.runner.runner import Runner


class OfflineRunner(Runner):
    """Calls the system under test on the dataset's cases.

    Reference it from `offline.runner` in dataset.yml, as a configured instance
    or a subclass that takes no arguments.
    """

    @abstractmethod
    def run_case(self, case: Case, *, seed_results: dict[str, dict[str, Any]], conversation_id: str) -> dict[str, Any]:
        """Run the case and return its results as a JSON-serializable dict.

        `seed_results` maps each of the case's seed names to what its setup()
        returned. Tag the agent's run with `conversation_id`, so a judge's
        get_agent_trace() can find it.
        """
