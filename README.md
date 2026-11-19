# eac (evals-as-code)

Define evals as code and run them with one CLI. Supports both offline and online evals.

You write the runner that calls your system, the cases, and the judges that score what it returns. eac sets up fixtures, runs every case, scores the outputs and saves each run.

The full docs are at [eac.sentry.dev](https://eac.sentry.dev).

## Quick start

[Examples](examples/) contains basic examples covering a range of cases.

### Offline evals

1. Install the `eac` CLI and the SDK for your language. There are no packaged releases yet, so build the CLI from this repo. [`core/README.md`](core/README.md#build) lists what that needs.

   ```sh
   make install                 # puts eac on your PATH
   pip install -e sdks/python   # into the environment your evals run in
   ```

2. Add a dataset: a folder anywhere in your repo with a `dataset.yml` and its code. eac finds every `dataset.yml` under the repo's root, or under the nearest folder with an [`eac.yml`](core/README.md#eacyml) if you need shared settings.

   ```
   evals/chat/
     dataset.yml
     dataset.py
   ```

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
   from eac import Case, Judge, OfflineRunner, Score


   def reply(query: str) -> str:
       return "hello there"  # call your system here


   class ChatRunner(OfflineRunner):
       def run_case(self, case, *, seeds, conversation_id):
           return {"response": reply(case.input["query"])}


   class Greets(Judge):
       name = "greets"

       def judge(self, case, *, seeds, agent_trace=None):
           ok = "hello" in case.output.get("response", "")
           return Score(name=self.name, score=1.0 if ok else 0.0)


   CASES = [Case(name="greets", input={"query": "hi"}, judges=[Greets()])]
   ```

3. Run it from the repo's root:

   ```sh
   eac list                                                   # the datasets and cases eac found
   eac offline run --dataset chat                             # seed, execute and judge every case in the chat dataset

   # Alternatively, run each step separately
   eac offline seed --dataset chat                            # seed (create fixtures) into a new run
   eac offline execute                                        # execute (run each case) for the latest run
   eac offline judge                                          # judge (judge output of execute) for the latest run
   ```

[`examples/basic-example-python`](examples/basic-example-python) is a fuller
project to start from.

### Online evals

Online evals judge what your system already did in production, so nothing is re-run and there are no seeds. You write the runner that collects production runs as cases, and the judges that score them.

1. Install the `eac` CLI and SDK as in step 1 above.

2. Add an `online` section to a dataset, with its runner and the judges `--judge` can pick from. A dataset can have both an `offline` and an `online` section:

   ```yaml
   # evals/chat/dataset.yml
   name: chat
   runtime: python
   online:
     runner: ./dataset.py:ProdChats
     judges:
       - {name: greets, path: ./dataset.py:Greets}
   ```

   ```python
   # evals/chat/dataset.py, next to the Greets judge above
   from eac import Case, OnlineRunner


   class ProdChats(OnlineRunner):
       def collect_cases(self, window):
           rows = [{"id": "trace-1", "query": "hi", "reply": "hello there"}]  # query production here
           return [
               Case(name=row["id"], input={"query": row["query"]}, output={"response": row["reply"]})
               for row in rows[: window.limit]
           ]
   ```

3. Run it from the repo's root:

   ```sh
   eac online run --dataset chat --judge greets --since 24h   # collect the last 24h of production runs and judge them

   # Alternatively, run each step separately
   eac online execute --dataset chat --since 24h              # execute (collect production runs as cases) into a new run
   eac online judge --judge greets                            # judge the latest collected run
   ```

The `assistant` dataset in [`examples/basic-example-python`](examples/basic-example-python) has an online section too.

## SDKs

Each SDK's README covers cases, runners, judges and seeds, including sharing seeds between machines and fetching agent traces.

- Python: [`sdks/python`](sdks/python/README.md)

## More

- [eac.sentry.dev](https://eac.sentry.dev): the full docs.
- [`core/README.md`](core/README.md): Covers the CLI and core framework details.
- [`core/PROTOCOL.md`](core/PROTOCOL.md): how the CLI talks to an SDK, for creating a new SDK.

## License

[Apache-2.0](LICENSE)
