<img src="docs/public/logo.svg" alt="" height="96">

# eac (evals-as-code)

**Sentry uses eac to run thousands of evals every week.**

eac is a command line tool & SDKs to write evals for AI systems using the agent's run, as [ATIF](https://github.com/harbor-framework/atif) trajectories, as the primary input to judge. 

It handles fixtures, running and judging your AI system, all configurable through code.

📚 [Full Documentation](https://eac.sentry.dev)

> [!WARNING]
> eac is an early release, used internally at Sentry. There may be breaking changes in the future.

## Get started (Python example)

### 1. Install

```sh
curl -fsSL https://eac.sentry.dev/install | bash   # the CLI, on macOS or Linux
pip install eac-sdk                                # the SDK, needs Python 3.12+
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

from atif.v2 import AgentMetadata, AtifTrajectoriesDocument, ContentPart, DocumentMeta, Step, Trajectory, TrajectoryWithSteps
from eac import Case, Judge, OfflineRunner, Score


def reply(query: str) -> str:
    return "hello there" if query == "hi" else "see you later"  # call your AI agent here


class ChatRunner(OfflineRunner):

    def run_case(self, case: Case) -> tuple[dict[str, Any], AtifTrajectoriesDocument]:
        response = reply(case.input["query"])
        # The agent's run in ATIF, e.g. loaded with atif.load_trajectories()
        # from what your agent recorded. This stand-in is one reply.
        step = Step(step_id=1, source="agent", content=[ContentPart(type="text", text=response)])
        trajectory = Trajectory(agent=AgentMetadata(name="chat"))
        return {"response": response}, AtifTrajectoriesDocument(
            meta=DocumentMeta(document_type="trajectories"),
            trajectories=[TrajectoryWithSteps(trajectory_id="1", trajectory=trajectory, steps=[step])],
        )


class Greets(Judge):
    name = "greets_judge"

    def judge(self, case: Case, atif: AtifTrajectoriesDocument) -> Score | None:
        # Judge using either the outputs from run_case or the ATIF trajectories of the entire run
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

eac sets up fixtures, runs each case, judges the output and prints the results.

```sh
eac offline run chat
```

```text
RESULTS
  +------------------+-------+------------+----------+
  | Case             | Score | Conclusion | Duration |
  +==================+=======+============+==========+
  | chat/greeting    |       |            | 0.00s    |
  |   └ greets_judge | 1     | passed     |          |
  | chat/goodbye     |       |            | 0.00s    |
  |   └ greets_judge | 0     | failed     |          |
  +------------------+-------+------------+----------+

  Failures
    chat/goodbye › greets_judge: no greeting in 'see you later'

  2 cases
```

`greets_judge` passes `greeting` and fails `goodbye`, so the run fails.

## Learn more

[`examples/`](examples/) has full examples to start from. The [docs](https://eac.sentry.dev) cover everything about eac. 

For coding agents, [`llms.txt`](https://eac.sentry.dev/llms.txt) lists the docs as Markdown, and [`llms-full.txt`](https://eac.sentry.dev/llms-full.txt) has them in one file.

## Contributors

- [`core/README.md`](core/README.md) covers the CLI
- [`core/PROTOCOL.md`](core/PROTOCOL.md) how the CLI talks to an SDK
- [`CONTRIBUTING.md`](CONTRIBUTING.md) covers releasing.

## License

[Apache-2.0](LICENSE)
