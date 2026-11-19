from __future__ import annotations

from abc import abstractmethod
from typing import Iterable

from eac.models import Case, Window
from eac.runner.runner import Runner


class OnlineRunner(Runner):
    """Collects what the system already did in production, as cases for the
    dataset's online judges to score.

    Reference it from `online.runner` in dataset.yml, next to the `judges`
    that score its cases.
    """

    @abstractmethod
    def collect_cases(self, window: Window) -> Iterable[Case]:
        """Return at most `window.limit` production runs from the window, each
        as a Case with its `output`, and its `conversation_id` for
        get_agent_trace(). May be async."""
