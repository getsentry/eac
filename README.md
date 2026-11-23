# eac (evals-as-code)

EAC is a command line tool & SDKs to write evals for AI systems. It handles fixtures, running and judging your AI system, all configurable through code.

📚 [Full Documentation](https://eac.sentry.dev)

## Get started

### 1. Install

```sh
git clone https://github.com/getsentry/eac.git && cd eac
make install                 # needs Rust 1.87+
pip install -e sdks/python   # needs Python 3.11+
```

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

from eac import Case, Judge, OfflineRunner, Score


def reply(query: str) -> str:
    return "hello there" if query == "hi" else "see you later"  # call your AI agent here


class ChatRunner(OfflineRunner):
    def run_case(self, case: Case, *, seeds: dict[str, dict[str, Any]], conversation_id: str) -> dict[str, Any]:
        return {"response": reply(case.input["query"])}


class Greets(Judge):
    name = "greets_judge"

    def judge(self, case: Case, *, seeds: dict[str, dict[str, Any]], agent_trace: Any = None) -> Score | None:
        response = case.output.get("response", "")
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

[`examples/`](examples/) has full examples to start from. The [docs](https://eac.sentry.dev) cover everything about EAC. 

## Contributors

- [`core/README.md`](core/README.md) covers the CLI
- [`core/PROTOCOL.md`](core/PROTOCOL.md) how the CLI talks to an SDK
- [`CONTRIBUTING.md`](CONTRIBUTING.md) covers releasing.

## License

[Apache-2.0](LICENSE)
