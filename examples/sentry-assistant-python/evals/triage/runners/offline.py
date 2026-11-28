from typing import Any

from eac import Case, OfflineRunner

from agent import DEFAULT_MODEL, triage
from evals.triage.credentials.openrouter import OpenRouterKey
from evals.triage.credentials.sentry import SentryLogin


class OfflineTriageRunner(OfflineRunner):
    """Runs the agent on each case's alert, about the release the seed made."""

    credentials = [OpenRouterKey(), SentryLogin()]

    def run_case(
        self,
        case: Case,
        *,
        seed_results: dict[str, dict[str, Any]],
        conversation_id: str,
    ) -> dict[str, Any]:
        alert = case.input["alert"].format(release=seed_results["incident"]["release"])
        return triage(alert, conversation_id=conversation_id, model=self.args.get("model", DEFAULT_MODEL))
