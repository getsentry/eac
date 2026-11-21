# sentry-assistant-python

A Sentry triage agent and its evals.

Given an alert like "checkout fails with coupons since shop@1.4.2", the agent searches Sentry, reads the shop's code and reports which issue is behind it and what to fix.

## Run it

You'll need [uv](https://docs.astral.sh/uv/), eac (`make install` from the repo root), the [Sentry CLI](https://cli.sentry.dev) and an [OpenRouter](https://openrouter.ai) key.

The evals fill a Sentry project with real issues, so create an empty one first. A free account works.

```sh
cp .env.example .env    # set SENTRY_ORG and SENTRY_PROJECT
uv sync
eac offline run         # offers to log in to Sentry and OpenRouter if you haven't
```

The first run takes about 30s while the seed waits on Sentry. Later runs reuse it. To start over, run `eac offline prune --all`.

The agent uses GPT-6 Luna. To try another model:

```sh
eac offline run --args '{"model": "openai/gpt-6.2-sol"}'
```

## How it works

`agent.py`, `traces.py`, `sentry_cli.py` and `app/` are the product being evaluated. You don't need to read them to follow the evals.

The evals are in [`evals/triage/`](evals/triage/). Read them in this order:

1. [`dataset.yml`](evals/triage/dataset.yml) is where eac starts. It points at everything else.
2. [`cases.py`](evals/triage/cases.py) has the four alerts, and what the agent should find for each.
3. [`seed.py`](evals/triage/seed.py) sets up the incident the cases investigate. It releases a new version of the shop and sends it requests that fail, so three checkout bugs and an unrelated newsletter error show up in Sentry as real issues.
4. [`runners/offline.py`](evals/triage/runners/offline.py) runs the agent on each case.
5. [`judges/`](evals/triage/judges/) scores the answers. `FoundIssue` and `FoundCause` check them against the case's `expected_output` and the issues the seed created. `TriageLLMJudge` has a model review the whole investigation.

Each case is hard in its own way. The agent has to pick the right issue out of four, read the code when the stack trace blames the wrong function, and say so when nothing explains the alert.

### Online evals

The agent saves every conversation to `.traces/`, standing in for a real product's traces. [`runners/online.py`](evals/triage/runners/online.py) collects them as production traffic, and `TriageLLMJudge` scores them:

```sh
eac online run --judge triage_llm_judge
```

### Credentials

[`credentials/`](evals/triage/credentials/) has what the evals log in to. Each seed, runner and judge lists what it needs, and eac checks them all before starting.

- `SentryLogin` hands off to `sentry auth login`, which keeps its own login, then asks which project to use.
- `OpenRouterKey` asks for a key, which eac saves for later runs.

## CI

[`evals.yml`](../../.github/workflows/evals.yml) runs the evals on each pull request and on its merge base. It uploads both runs to [evals.sentry.dev](https://evals.sentry.dev), which comments the comparison on the pull request. In this repo, that makes the example an integration test too.

The upload is [`scripts/upload_evals.py`](../../scripts/upload_evals.py). It needs `EVALS_API_TOKEN`, and reads `GITHUB_SERVER_URL` and `GITHUB_REPOSITORY`, which GitHub Actions sets. Copy the workflow and the script to do the same in your own repo.
