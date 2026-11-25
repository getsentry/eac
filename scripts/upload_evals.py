#!/usr/bin/env python3
"""Upload eac runs to evals.sentry.dev, which compares a pull request's head
run against its base run and comments on the pull request.

    upload_evals.py comparison <dataset>
    upload_evals.py run <run dir> --comparison <id> --sha <sha> [--base-sha <sha>]

Needs $EVALS_API_TOKEN, and $GITHUB_SERVER_URL and $GITHUB_REPOSITORY, which
GitHub Actions sets. Standard library only, so CI can run it with any python3.
"""

import argparse
import json
import os
import sys
import urllib.error
import urllib.request
from pathlib import Path

API_URL = os.environ.get("EVALS_API_URL") or "https://evals.sentry.dev"

# The fields of each case in eac's results that evals.sentry.dev takes.
CASE_FIELDS = [
    "name",
    "status",
    "input",
    "error",
    "conversation_id",
    "attributes",
    "duration_seconds",
]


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
        print(create_comparison(args.dataset))
    else:
        for path in sorted((args.run_dir / "results").glob("*.json")):
            results = json.loads(path.read_text())
            url = upload_run(results, args.comparison, args.sha, args.base_sha)
            print(f"{results['dataset_name']}: {url}")


def create_comparison(dataset):
    comparison = post("/api/comparisons", {"name": "head_vs_base", "dataset": dataset})
    return comparison["id"]


def upload_run(results, comparison_id, sha, base_sha):
    """Upload one dataset's results, and return the run's URL."""
    run = post(
        "/api/runs",
        {
            "dataset": results["dataset_name"],
            "comparison_id": comparison_id,
            "created_at": results["created_at"],
            "metadata": results["metadata"],
            "source": source_of(results, sha, base_sha),
            "scenarios": [{"name": case["name"]} for case in results["cases"]],
        },
    )

    cases = []
    for case in results["cases"]:
        cases.append(case_of(case))

    uploaded = post(f"/api/runs/{run['id']}/cases", {"run_id": run["id"], "scenarios": cases})
    if uploaded["reported"] != uploaded["total"]:
        sys.exit(f"evals.sentry.dev took {uploaded['reported']} of {uploaded['total']} cases")
    return run["url"]


def source_of(results, sha, base_sha):
    """Where the run came from. eac attributes a pull request's runs to its
    head, so this sets the commit the run actually tested."""
    repo = f"{os.environ['GITHUB_SERVER_URL']}/{os.environ['GITHUB_REPOSITORY']}"
    source = dict(results["source"])
    source["sha"] = sha
    source["base_sha"] = base_sha
    source["commit_url"] = f"{repo}/commit/{sha}"
    return without_nulls(source)


def case_of(case):
    """A case as evals.sentry.dev takes it. A null error is kept, since it
    clears the error an earlier upload of the case set. The same goes for a
    score's score and explanation."""
    body = {}
    for field in CASE_FIELDS:
        body[field] = case.get(field)
    # evals.sentry.dev takes these under its own names.
    body["output"] = case.get("run_results")
    body["otel_metrics"] = case.get("llm_metrics")
    body = without_nulls(body, keep=["error"])

    body["scores"] = []
    for score in case["judge_results"]:
        body["scores"].append(without_nulls(score, keep=["score", "explanation"]))
    return body


def without_nulls(values, keep=()):
    """`values` without its null fields, except the ones in `keep`."""
    result = {}
    for key, value in values.items():
        if value is not None or key in keep:
            result[key] = value
    return result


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
