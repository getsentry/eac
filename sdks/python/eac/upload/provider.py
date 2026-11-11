from __future__ import annotations

from abc import ABC, abstractmethod
from pathlib import Path
from typing import Any


class ResultUploadProvider(ABC):
    """Sends judged runs somewhere, e.g. the evals platform.

    eac calls it after every judge phase unless --no-upload is passed, and
    from `eac upload`. The run it gets includes only the datasets that use it.
    Configure it under `offline.result_upload_provider` or
    `online.result_upload_provider` in eac.yml, or in a dataset.yml for that
    dataset alone. eac builds it with the entry's config as keyword arguments.
    May be async.
    """

    @abstractmethod
    def upload(
        self,
        *,
        run_id: str,
        run_dir: Path,
        manifest: dict[str, Any],
        summary: dict[str, Any],
        results: list[dict[str, Any]],
    ) -> str | None:
        """Send the run and return a URL to view it, or None. `results` holds
        one entry per dataset, in seer's RunResult shape."""
