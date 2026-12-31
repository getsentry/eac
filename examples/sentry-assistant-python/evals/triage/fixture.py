import secrets
import time
from typing import Any

import sentry_sdk
from eac import Fixture

from app import app
from evals.triage.credentials.sentry import SentryLogin
from sentry_cli import ORG, PROJECT, cli

# A request to the shop that hits each error.
REQUESTS = {
    "coupon": ("/checkout", {"cart": ["MUG"], "country": "US", "coupon": "SPRING"}),
    "quantity": ("/checkout", {"cart": ["TEE:2"], "country": "US"}),
    "empty_cart": ("/checkout", {"cart": [], "country": "US"}),
    "newsletter": ("/newsletter", {"email": "ada@example.com"}),
}


class Incident(Fixture):
    """Releases a new version of the shop, sends it a request for each error in REQUESTS, and waits for their issues to show up in Sentry."""

    name = "incident"
    credentials = [SentryLogin()]

    def setup(self) -> dict[str, Any]:
        release = f"shop@1.4.{secrets.token_hex(3)}"
        dsn = cli("dsn", "list", PROJECT)["data"][0]["dsn"]
        sentry_sdk.init(dsn=dsn, release=release, default_integrations=False)
        
        for error, request in REQUESTS.items():
            with sentry_sdk.new_scope() as scope:
                # Keeps each run's issues apart, instead of grouping them with
                # the same error from other runs.
                scope.fingerprint = ["{{ default }}", release]
                scope.set_tag("eac_error", error)
                app.handle(*request)
        
        sentry_sdk.flush()
        
        return {
            "release": release,
            "issues": {error: self.wait_for_issue(release, error) for error in REQUESTS},
        }

    def wait_for_issue(self, release: str, error: str) -> str:
        """The short ID of the issue `error` created, once Sentry has it."""
        for _ in range(60):
            issues = cli("issue", "list", PROJECT, "--query", f"release:{release} eac_error:{error}")["data"]
            if issues:
                return issues[0]["shortId"]
            time.sleep(2)
        raise TimeoutError(f"the {error} issue didn't show up in Sentry within 2 minutes")

    def cleanup(self, fixture_results: dict[str, Any]) -> None:
        for short_id in fixture_results["issues"].values():
            cli("issue", "resolve", f"{ORG}/{short_id}")
