# eac (evals-as-code)

Define evals in code and run them with one CLI. You write the runner that
calls your system, the cases, and the judges that score what it returns. eac
sets up fixtures, runs every case, scores the outputs and saves each run.

## Quick start

1. Install the `eac` CLI and the SDK for your language. There are no packaged
   releases yet, so build the CLI from this repo.
   [`core/README.md`](core/README.md#build) lists what that needs.

   ```sh
   make install                 # puts eac on your PATH
   pip install -e sdks/python   # into the environment your evals run in
   ```

2. Add a project. An empty `eac.yml` marks its root, and each dataset gets a
   folder with a `dataset.yml` and its code:

   ```
   eac.yml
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
   from eac import Case, OfflineRunner
   from eac.judges import Contains


   def reply(query: str) -> str:
       return "hello there"  # call your system here


   class ChatRunner(OfflineRunner):
       def execute(self, case, ctx):
           return {"response": reply(case.input["query"])}


   CASES = [Case(name="greets", input={"query": "hi"}, judges=[Contains(["hello"])])]
   ```

3. Run it from the project's root:

   ```sh
   eac list                     # the datasets and cases eac found
   eac offline run              # seed, collect and judge every case, then print the results
   ```

[`examples/basic-example-python`](examples/basic-example-python) is a fuller
project to start from.

## SDKs

Each SDK's README covers cases, runners, judges, seeds and providers.

- Python: [`sdks/python`](sdks/python/README.md)

## More

- [`core/README.md`](core/README.md): the CLI's commands, config files and run
  files, and how to build it.
- [`core/PROTOCOL.md`](core/PROTOCOL.md): how the CLI talks to an SDK, for
  writing a new one.
