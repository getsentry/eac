# basic-example-python

A complete eval with no network calls and no API keys, laid out as an eac
project: one dataset, in its own folder.

```
eac.yml                    the project: settings every dataset shares
evals/assistant/
  dataset.yml              the dataset: its name, and the code it runs offline and online
  dataset.py               that code: runners, cases, a seed and judges
```

The "system under test" is the `assistant()` function at the bottom of
`dataset.py` — replace it with a call to your product and this is a real eval.

Run from this directory, or from `evals/assistant/`, which picks just that
dataset:

```sh
eac list                                  # the datasets eac found, and their cases
eac offline execute                       # seed, run, judge
eac offline execute --dataset assistant   # just this dataset, once there are more
eac offline execute --case get_dsn
eac offline execute --split smoke
eac online judge --judge contains         # score "production" records
eac offline prune                         # tear down the cached seed
```

Its `eac.yml` only points `PYTHONPATH` at `sdks/python`, because inside this
repo the SDK isn't installed. In your own project, `pip install` it and drop
that `runtimes` block. Providers, like a shared seed cache or a results
upload, would go there too.

It shows:

- **A dataset** declared in `dataset.yml`, which points at its code in
  `dataset.py`: the runner and the `CASES` offline, and online the runner and
  the judge it names `contains`. No registry, nothing to decorate.
- **An offline runner** that calls the system under test and returns raw
  output. It does not score and does not decide pass/fail.
- **An online runner** (`ProdChats`) and the online judge that
  `eac online judge --judge contains` picks.
- **A seed** (`FakeProject`) with a `key()`. All three cases ask for the
  same fixture, so setup runs once and is shared — watch for a single
  "creating project demo" in the seed phase. It's cached, so the next run
  reuses it until `eac offline prune`.
- **Built-in judges** (`Regex`, `Contains`) and a **custom one**
  (`CalledTool`), which is what anything product-specific looks like.

## Add a dataset of your own

Make a folder for it next to `evals/assistant/`, with a runner, its cases and a
`dataset.yml` pointing at them, relative to that file. eac finds it there;
`eac.yml` doesn't change.

```yaml
# evals/my_feature/dataset.yml
name: my_feature
runtime: python
offline:
  runner: ./runner.py:Runner
  cases: ./cases.py:CASES
```

Code in the folder can import its neighbors as `evals.my_feature.runner` and
so on: eac imports `./runner.py` under that same name.

Each dataset names its runtime; `python` is the only one so far.

## Things that will bite

**Return plain data.** The runner's output is written to disk and read back by
the judge phase, possibly in another process on another day. Return ids and
text, not live clients. eac fails the case with an explicit message rather
than silently dropping the value.

**Make `key()` cover everything that changes the fixture.** Seeds with equal
keys are set up once and shared. If two cases need genuinely different
fixtures but hash the same, one of them quietly gets the wrong one.

**Iterate on judges with `eac offline judge --run latest`.** It re-scores recorded
output without re-executing — seconds, and free.
