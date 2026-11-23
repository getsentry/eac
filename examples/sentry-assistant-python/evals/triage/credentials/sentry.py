import os
import shutil
import subprocess
from collections.abc import Mapping

from eac import Credential

from sentry_cli import cli_env


class SentryLogin(Credential):
    """A Sentry login that can see the project the evals fill with issues.

    Logging in runs `sentry auth login`, which keeps its own login, then asks
    for the org and project if they aren't set, which eac saves. When
    $SENTRY_AUTH_TOKEN, $SENTRY_ORG and $SENTRY_PROJECT are set, as in CI,
    they're used instead."""

    name = "sentry"

    def is_authenticated(self, env: Mapping[str, str]) -> bool:
        if not (shutil.which("sentry") and env.get("SENTRY_ORG") and env.get("SENTRY_PROJECT")):
            return False
        project = f"{env['SENTRY_ORG']}/{env['SENTRY_PROJECT']}"
        return subprocess.run(["sentry", "project", "view", project], env=cli_env(env), capture_output=True).returncode == 0

    def authenticate(self) -> dict[str, str]:
        # A token, when set, is the login. Otherwise use the CLI's, logging in if there isn't one.
        if not os.environ.get("SENTRY_AUTH_TOKEN") and subprocess.run(["sentry", "auth", "whoami"], capture_output=True).returncode:
            subprocess.run(["sentry", "auth", "login"], check=True)
        # Only what isn't set already, so eac saves just what you entered.
        prompts = {"SENTRY_ORG": "Sentry org: ", "SENTRY_PROJECT": "Sentry project, an empty one the evals can fill with issues: "}
        return {key: input(prompt).strip() for key, prompt in prompts.items() if not os.environ.get(key)}

    @property
    def setup_instructions(self) -> str:
        return (
            "Install the Sentry CLI (https://cli.sentry.dev) and log in with `sentry auth login`, or set "
            "SENTRY_AUTH_TOKEN. Set SENTRY_ORG and SENTRY_PROJECT to an empty project the evals can fill with issues."
        )
