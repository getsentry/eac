from eac import OfflineRunner

from agent import DEFAULT_MODEL, triage
from evals.triage.credentials.openrouter import OpenRouterKey
from evals.triage.credentials.sentry import SentryLogin


class OfflineTriageRunner(OfflineRunner):
    """Runs the agent on each case's alert, about the release the seed made."""

    credentials = [OpenRouterKey(), SentryLogin()]

    async def run_case(self, case, *, seeds, conversation_id):
        alert = case.input["alert"].format(release=seeds["incident"]["release"])
        return await triage(alert, conversation_id=conversation_id, model=self.args.get("model", DEFAULT_MODEL))
