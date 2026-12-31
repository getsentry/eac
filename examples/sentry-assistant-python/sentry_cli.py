"""The Sentry CLI (https://cli.sentry.dev) for the agent's tools and the evals' fixture. The project comes from $SENTRY_ORG and $SENTRY_PROJECT."""

import json
import os
import subprocess

ORG = os.environ.get("SENTRY_ORG")
PROJECT = f"{ORG}/{os.environ.get('SENTRY_PROJECT')}"


def cli_env(env=os.environ):
    """The environment to run `sentry` in. A $SENTRY_AUTH_TOKEN is used over the CLI's own login, which the CLI otherwise prefers."""
    return {**env, "SENTRY_FORCE_ENV_TOKEN": "1"} if env.get("SENTRY_AUTH_TOKEN") else dict(env)


def cli(*args):
    """Runs a `sentry` command and returns its JSON output."""
    result = subprocess.run(["sentry", *args, "--json"], env=cli_env(), capture_output=True, text=True)
    if result.returncode:
        raise RuntimeError(result.stderr.strip())
    return json.loads(result.stdout)
