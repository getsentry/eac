from typing import Any

from atif.v2 import AtifTrajectoriesDocument
from eac import Case, OfflineRunner

from agent import DEFAULT_MODEL, triage
from evals.triage.credentials.openrouter import OpenRouterKey
from evals.triage.credentials.sentry import SentryLogin


class OfflineTriageRunner(OfflineRunner):
    """Runs the agent on each case's alert, about the release the fixture made."""

    credentials = [OpenRouterKey(), SentryLogin()]

    def run_case(self, case: Case) -> tuple[dict[str, Any], AtifTrajectoriesDocument]:
        alert = case.input["alert"].format(release=case.fixture_results["incident"]["release"])
        return triage(alert, model=self.args.get("model", DEFAULT_MODEL))
