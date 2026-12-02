from __future__ import annotations

from abc import abstractmethod
from typing import TYPE_CHECKING, Iterable

from eac.models import Case, Window
from eac.runner.runner import Runner

if TYPE_CHECKING:
    from eac.protocol import AgentTrajectory


class OnlineRunner(Runner):
    """Collects what the system already did in production, as cases for the
    dataset's online judges to score.

    Reference it from `online.runner` in dataset.yml, next to the `judges`
    that score its cases.
    """

    @abstractmethod
    def collect_cases(self, window: Window) -> Iterable[tuple[Case, AgentTrajectory]]:
        """Return at most `window.limit` production runs from the window, each
        as a Case with its `run_results` and `conversation_id`, and the
        agent's trajectory in ATIF, e.g. from its traces with from_otel()."""
