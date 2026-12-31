# sentry-assistant-python

A Sentry triage agent evals. 

Given a Sentry alert like "checkout fails with coupons since shop@1.4.2", the agent searches Sentry, reads the app's code and says which issue is behind it and what to fix.

## Get started

### 1. Set up

You'll need [uv](https://docs.astral.sh/uv/), eac ([install](https://eac.sentry.dev/introduction#install), or `make cli-install` from the repo root and run `eac-dev`), the [Sentry CLI](https://cli.sentry.dev), an [OpenRouter](https://openrouter.ai) key and an empty Sentry project. A free account works.

```sh
cp .env.example .env   # set SENTRY_ORG and SENTRY_PROJECT
uv sync
```

### 2. Run the evals

```sh
eac offline run triage                                            # with GPT-6 Luna
eac offline run triage --args '{"model": "openai/gpt-6.2-sol"}'   # with another model
```

eac offers to log in to Sentry and OpenRouter the first time. The first run takes about 30s while the fixture waits on Sentry, and later runs reuse it. `eac offline prune triage --all` starts over.

### 3. Judge production traffic

The agent saves each run, with its ATIF document, to `.runs/`, standing in for production runs.

```sh
eac online run triage --judge triage_llm_judge --judge tools
```

## How it works

`agent.py`, `runs.py`, `sentry_cli.py` and `app/` are the product being evaluated. The evals are in [`evals/triage/`](evals/triage/):

- [`dataset.yml`](evals/triage/dataset.yml) points at everything else
- [`cases.py`](evals/triage/cases.py) has four alerts and what the agent should find for each
- [`fixture.py`](evals/triage/fixture.py) releases the shop and sends it requests that fail, so three checkout bugs and an unrelated error show up in Sentry
- [`runners/`](evals/triage/runners/) runs the agent offline, and collects saved conversations online
- [`judges/`](evals/triage/judges/) checks the answer against the case and the fixture, has a model check the root cause and fix, and counts the agent's tool calls
- [`credentials/`](evals/triage/credentials/) logs in to Sentry and OpenRouter

## CI

[`evals.yml`](../../.github/workflows/evals.yml) runs the evals on each pull request and its merge base, then uploads both to [evals.sentry.dev](https://evals.sentry.dev), which comments the comparison on the pull request. It needs the `OPENROUTER_API_KEY`, `SENTRY_AUTH_TOKEN` and `EVALS_API_TOKEN` secrets.
