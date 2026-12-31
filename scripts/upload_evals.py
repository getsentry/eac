#!/usr/bin/env python3
"""Upload eac runs to evals.sentry.dev, which compares a pull request's head
run against its base run and comments on the pull request.

    upload_evals.py comparison <dataset>
    upload_evals.py run <run dir> --comparison <id> --sha <sha> [--base-sha <sha>]

Needs $EVALS_API_TOKEN, $GITHUB_SERVER_URL and $GITHUB_REPOSITORY.
$EVALS_API_URL overrides the server. Standard library only, so CI can run it
with any python3.
"""

import argparse
import json
import os
import sys
import urllib.error
import urllib.parse
import urllib.request
from pathlib import Path

API_URL = os.environ.get("EVALS_API_URL") or "https://evals.sentry.dev"


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)

    comparison = commands.add_parser("comparison", help="Create a comparison and print its id.")
    comparison.add_argument("dataset")

    run = commands.add_parser("run", help="Upload each dataset's results from a run.")
    run.add_argument("run_dir", type=Path)
    run.add_argument("--comparison", required=True)
    run.add_argument("--sha", required=True)
    run.add_argument("--base-sha")

    args = parser.parse_args()

    if args.command == "comparison":
        print(post("/api/comparisons", {"name": "head_vs_base", "dataset": args.dataset})["id"])
        return

    query = urllib.parse.urlencode({"comparison_id": args.comparison})
    for path in sorted((args.run_dir / "results").glob("*.json")):
        results = json.loads(path.read_text())
        set_commits(results, args.sha, args.base_sha)
        uploaded = post(f"/api/results?{query}", results)
        print(f"{results['dataset_name']}: {uploaded['url']}")


def set_commits(results, sha, base_sha):
    """In a pull request, eac records the head as `sha` and the base branch as
    `base_sha` whichever commit ran, so the base run would pass for the head's."""
    repo = f"{os.environ['GITHUB_SERVER_URL']}/{os.environ['GITHUB_REPOSITORY']}"
    results["source"]["sha"] = sha
    results["source"]["base_sha"] = base_sha
    results["source"]["commit_url"] = f"{repo}/commit/{sha}"


def post(path, body):
    request = urllib.request.Request(
        API_URL + path,
        data=json.dumps(body).encode(),
        headers={
            "Authorization": f"Bearer {os.environ['EVALS_API_TOKEN']}",
            "Content-Type": "application/json",
        },
        method="POST",
    )
    try:
        with urllib.request.urlopen(request, timeout=60) as response:
            return json.load(response)
    except urllib.error.HTTPError as error:
        sys.exit(f"POST {path}: {error.code} {error.read().decode()}")
    except urllib.error.URLError as error:
        sys.exit(f"POST {path}: {error.reason}")


if __name__ == "__main__":
    main()
