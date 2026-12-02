<img src="docs/public/logo.svg" alt="" height="96">

# eac (evals-as-code)

eac is a command line tool & SDKs to write evals for AI systems. It handles fixtures, running and judging your AI system, all configurable through code.

📚 [Full Documentation](https://eac.sentry.dev)

> [!WARNING]
> eac is an early release, used internally at Sentry. There may be breaking changes in the future.

## Get started

### 1. Install

```sh
curl -fsSL https://eac.sentry.dev/install | bash   # the CLI, on macOS or Linux
pip install eac-sdk                                # the SDK, needs Python 3.11+
```

To build the CLI from source instead, run `make install` in the repo (needs Rust 1.87+).

### 2. Write an eval

Add a `dataset.yml` and the code it points to, anywhere in your repo.

```yaml
# evals/chat/dataset.yml
name: chat
runtime: python
offline:
  runner: ./dataset.py:ChatRunner
  cases: ./dataset.py:CASES
```

```python
# evals/chat/dataset.py
from typing import Any

from eac import AgentTrajectory, Case, Judge, OfflineRunner, Score


def reply(query: str) -> str:
    return "hello there" if query == "hi" else "see you later"  # call your AI agent here


class ChatRunner(OfflineRunner):

    def run_case(
        self,
        case: Case,
        *,
        conversation_id: str,
    ) -> tuple[dict[str, Any], AgentTrajectory]:
        query = case.input["query"]
        response = reply(query)
        # The agent's run, e.g. from_otel() on its spans. This one is built
        # from what went in and came out.
        return {"response": response}, {
            "schema_version": "ATIF-v1.8",
            "agent": {"name": "chat", "version": "1.0"},
            "steps": [
                {"step_id": 1, "source": "user", "message": query},
                {"step_id": 2, "source": "agent", "message": response},
            ],
        }


class Greets(Judge):
    name = "greets_judge"

    def judge(
        self,
        case: Case,
        *,
        agent_trajectory: AgentTrajectory,
    ) -> Score | None:
        response = case.run_results.get("response", "")
        if "hello" in response:
            return Score(name=self.name, score=1.0)

        return Score(
            name=self.name,
            score=0.0,
            explanation=f"no greeting in {response!r}",
        )


CASES = [
    Case(name="greeting", input={"query": "hi"}, judges=[Greets()]),
    Case(name="goodbye", input={"query": "bye"}, judges=[Greets()]),
]
```

### 3. Run it

eac seeds fixtures, runs each case, judges the output and prints the results.

```sh
eac offline run --dataset chat
```

```text
RESULTS
  +------------------+----------------+----------+
  | Case             | Status / score | Duration |
  +==================+================+==========+
  | chat/greeting    | PASSED         | 0.00s    |
  |   └ greets_judge | 1              |          |
  | chat/goodbye     | FAILED         | 0.00s    |
  |   └ greets_judge | 0              |          |
  +------------------+----------------+----------+

  Below 1
    chat/goodbye › greets_judge: no greeting in 'see you later'

  2 cases  1 passed  1 failed  0 errored
```

`greeting` passes, `goodbye` fails.

## Learn more

[`examples/`](examples/) has full examples to start from. The [docs](https://eac.sentry.dev) cover everything about eac. 

## Contributors

- [`core/README.md`](core/README.md) covers the CLI
- [`core/PROTOCOL.md`](core/PROTOCOL.md) how the CLI talks to an SDK
- [`CONTRIBUTING.md`](CONTRIBUTING.md) covers releasing.

## License

[Apache-2.0](LICENSE)
