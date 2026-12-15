from __future__ import annotations

from abc import abstractmethod
from typing import TYPE_CHECKING, Any

from eac.models import Case
from eac.runner.runner import Runner

if TYPE_CHECKING:
    from eac.protocol import AgentTrace


class OfflineRunner(Runner):
    """Calls the system under test on the dataset's cases.

    Reference it from `offline.runner` in dataset.yml, as a configured instance
    or a subclass that takes no arguments.
    """

    @abstractmethod
    def run_case(self, case: Case, *, conversation_id: str) -> tuple[dict[str, Any], AgentTrace]:
        """Run the case, and return its results as a JSON-serializable dict
        and the agent's trace, its OpenTelemetry spans, which every judge gets
        as `agent_trace`. Record the spans as the agent runs, or fetch them,
        e.g. from Sentry. Raise if there isn't one, which errors the case.

        Tag the agent's run with `conversation_id`.
        """
