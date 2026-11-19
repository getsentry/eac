from __future__ import annotations

from abc import ABC
from typing import Any, Sequence

from eac.credential import Credential


class Runner(ABC):
    """What offline and online runners share."""

    #: The run's --args, as given. eac sets them on a copy of the runner, one
    #: per distinct args, before calling it. Checking them is up to you.
    args: dict[str, Any] = {}

    #: What the runner needs. eac checks them before the collect phase.
    credentials: Sequence[Credential] = ()
