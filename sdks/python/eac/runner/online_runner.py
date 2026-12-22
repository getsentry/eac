from __future__ import annotations

from abc import abstractmethod
from typing import TYPE_CHECKING, Iterable

from eac.models import Case, Window
from eac.runner.runner import Runner

if TYPE_CHECKING:
    from atif.v2 import AtifTrajectoriesDocument


class OnlineRunner(Runner):
    """Collects what the system already did in production, as cases for the
    dataset's online judges to score.

    Reference it from `online.runner` in dataset.yml, next to the `judges`
    that score its cases.
    """

    @abstractmethod
    def collect_cases(self, window: Window) -> Iterable[tuple[Case, AtifTrajectoriesDocument]]:
        """Return at most `window.limit` production runs from the window, each
        as a Case with its `run_results` and `conversation_id`, and the
        agent's trace, as in `OfflineRunner.run_case()`."""
