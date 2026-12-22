from typing import Iterator

from atif.v2 import AtifTrajectoriesDocument
from eac import Case, OnlineRunner, Window

from traces import recent_runs


class OnlineTriageRunner(OnlineRunner):
    """Collects the runs agent.py saved as production traffic."""

    def collect_cases(self, window: Window) -> Iterator[tuple[Case, AtifTrajectoriesDocument]]:
        runs = recent_runs(window.since, window.until)
        sampled = [r for r in runs if window.samples(r["conversation_id"])]

        for r in sampled[: window.limit]:
            case = Case(
                name=r["conversation_id"],
                input={"alert": r["alert"]},
                run_results=r["answer"],
                conversation_id=r["conversation_id"],
            )
            yield case, AtifTrajectoriesDocument.model_validate(r["trace"])
