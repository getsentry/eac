from __future__ import annotations

from abc import abstractmethod
from typing import Any

from eac.models import Case, Handle
from eac.runner.runner import Runner


class OfflineRunner(Runner):
    """Calls the system under test on the dataset's cases.

    Reference it from `offline.runner` in dataset.yml, as a configured instance
    or a subclass that takes no arguments.
    """

    @abstractmethod
    def run_case(self, case: Case, *, seeds: dict[str, Handle], conversation_id: str) -> dict[str, Any]:
        """Run the case and return its output as a JSON-serializable dict.
        May be async.

        `seeds` maps each of the case's seed names to its handle. Tag the
        agent's run with `conversation_id`, so a judge's get_agent_trace() can
        find it.
        """
