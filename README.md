# eac (evals-as-code)

Define evals as code and run them with one CLI. Supports both offline and online evals.

You write the runner that calls your system, the cases, and the judges that score what it returns. eac sets up fixtures, runs every case, scores the outputs and saves each run.

## Quick start

[Examples](examples/) contains basic examples covering a range of cases.

### Offline evals

1. Install the `eac` CLI and the SDK for your language. There are no packaged releases yet, so build the CLI from this repo. [`core/README.md`](core/README.md#build) lists what that needs.

   ```sh
   make install                 # puts eac on your PATH
   pip install -e sdks/python   # into the environment your evals run in
   ```

2. Add a project. An empty `eac.yml` marks its root, and each dataset gets a folder with a `dataset.yml` and its code:

   ```
   eac.yml
   evals/chat/
     dataset.yml
     dataset.py
   ```

   ```yaml
   # eac.yml
   runtimes:
      python:
         # TODO
         env: {PYTHONPATH: ../../sdks/python}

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
   from eac import Case, OfflineRunner
   from eac.judges import Contains


   def reply(query: str) -> str:
       return "hello there"  # call your system here


   class ChatRunner(OfflineRunner):
       def execute(self, case, ctx):
           return {"response": reply(case.input["query"])}


   CASES = [
      Case(
        name="greets",
        input={"query": "hi"},
        judges=[Contains(["hello"])]
      )
   ]
   ```

3. Run it from the project's root:

   ```sh
   eac list                                                   # the datasets and cases eac found
   eac offline run --dataset chat                             # seed, collect and judge every case in the chat dataset

   # Alternatively, run each step separately
   eac offline seed --dataset chat                            # seed (create fixtures) into a new run
   eac offline collect                                        # collect (execute cases) for the latest run
   eac offline judge                                          # judge (judge output of collect) for the latest run
   ```

[`examples/basic-example-python`](examples/basic-example-python) is a fuller
project to start from.

### Online evals

Online evals judge what your system already did in production, so there are no cases or seeds. You write the runner that collects production records and the judges that score them.

1. Install the `eac` CLI and SDK as in step 1 above.

2. Add an `online` section to a dataset, with its runner and the judges `--judge` can pick from. A dataset can have both an `offline` and an `online` section:

   ```yaml
   # evals/chat/dataset.yml
   name: chat
   runtime: python
   online:
     runner: ./dataset.py:ProdChats
     judges:
       - {name: greets, path: ./dataset.py:GREETS}
   ```

   ```python
   # evals/chat/dataset.py
   from eac import OnlineRunner, Record
   from eac.judges import Contains


   class ProdChats(OnlineRunner):
       def fetch(self, since, until, limit):
           rows = [{"id": "trace-1", "query": "hi", "reply": "hello there"}]  # query production here
           return [
               Record(id=row["id"], input={"query": row["query"]}, output={"response": row["reply"]})
               for row in rows[:limit]
           ]


   GREETS = Contains(["hello"])
   ```

3. Run it from the project's root:

   ```sh
   eac online run --dataset chat --judge greets --since 24h   # fetch the last 24h of records and judge them

   # Alternatively, run each step separately
   eac online collect --dataset chat --since 24h              # collect (fetch records) into a new run
   eac online judge --judge greets                            # judge the latest collected run
   ```

The `assistant` dataset in [`examples/basic-example-python`](examples/basic-example-python) has an online section too.

## SDKs

Each SDK's README covers cases, runners, judges and seeds, including sharing seeds between machines and fetching agent traces.

- Python: [`sdks/python`](sdks/python/README.md)

## More

- [`core/README.md`](core/README.md): Covers the CLI and core framework details.
- [`core/PROTOCOL.md`](core/PROTOCOL.md): how the CLI talks to an SDK, for creating a new SDK.
