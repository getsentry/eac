# basic-example-python

A complete eval with no network calls and no API keys, laid out as an eac
project: one dataset, in its own folder.

```
eac.yml                    the project: settings every dataset shares
evals/assistant/
  dataset.yml              the dataset: its name, and the code it runs offline and online
  dataset.py               that code: runners, cases, a seed and judges
```

The system under test is the `assistant()` function at the bottom of
`dataset.py`. Replace it with a call to your product to make this a real eval.

Run from this directory, or from `evals/assistant/`, which picks only that
dataset:

```sh
eac list                                  # the datasets eac found, and their cases
eac offline run                           # seed, collect, judge
eac offline run --dataset assistant       # only this dataset, once there are more
eac offline run --case get_dsn
eac offline run --split smoke
eac online run --judge contains           # collect and score "production" records
eac offline prune                         # tear down the cached seed
```

Its `eac.yml` points `PYTHONPATH` at `sdks/python` because the SDK isn't
installed inside this repo. In your own project, `pip install` the SDK and drop
that `runtimes` block. Providers, like a shared seed cache or an agent
trace source, would also go in `eac.yml`.

It shows:

- A `dataset.yml` that points at its code in `dataset.py`. Offline, that's the
  runner and `CASES`. Online, it's the runner and the judge it names
  `contains`.
- An offline runner that calls the system under test and returns raw output.
  It doesn't score or decide pass/fail.
- An online runner, `ProdChats`, and the online judge that
  `eac online run --judge contains` picks.
- A seed, `FakeProject`, with a `key()`. All three cases ask for the same
  fixture, so setup runs once and is shared. The seed phase prints
  "creating project demo" only once. The seed is cached, so later runs reuse it
  until `eac offline prune`.
- The built-in `Regex` and `Contains` judges, and a custom one, `CalledTool`,
  for anything product-specific.

## Add a dataset of your own

Make a folder next to `evals/assistant/` with a runner, its cases, and a
`dataset.yml` that points at them with paths relative to itself. eac finds it
without any change to `eac.yml`.

```yaml
# evals/my_feature/dataset.yml
name: my_feature
runtime: python
offline:
  runner: ./runner.py:Runner
  cases: ./cases.py:CASES
```

Code in the folder can import its neighbors as `evals.my_feature.runner` and
so on, because eac imports `./runner.py` under that same name. `python` is the
only runtime so far.

## Common mistakes

- Returning live objects from a runner. The output is written to disk and read
  back by the judge phase, maybe in another process on another day. Return ids
  and text, not clients. eac fails the case with an error instead of dropping
  the value.
- A `key()` that misses something that changes the fixture. Seeds with equal
  keys are set up once and shared, so if two cases need different fixtures but
  hash the same, one of them gets the wrong one.
- Re-running the system to tweak a judge. `eac offline judge --run latest`
  re-scores the recorded output without running anything again, which is fast
  and free.
