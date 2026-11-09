# basic-example-python

A complete eval in one file, with no network calls and no API keys. The
"system under test" is the `assistant()` function at the bottom of
`dataset.py` — replace it with a call to your product and this is a real eval.

Run from this directory, which has its own `eac.yml`:

```sh
eac offline execute                       # seed, run, judge
eac offline execute --case get_dsn
eac offline execute --split smoke
eac online judge --judge contains         # score "production" records
eac offline prune                         # tear down the cached seed
```

Its `eac.yml` points `PYTHONPATH` at `sdks/python`, because inside this repo
the SDK isn't installed. In your own project, `pip install` it and drop that
`runtimes` block.

It shows:

- **A dataset** assigned to a module-level name. No registry, nothing to
  decorate. eac finds it by importing the file `eac.yml` lists it at.
- **An offline runner** that calls the system under test and returns raw
  output. It does not score and does not decide pass/fail.
- **An online runner** (`ProdChats`) and the `online_judges` that
  `eac online judge --judge` picks from.
- **A seed** (`FakeProject`) with a `key()`. All three cases ask for the
  same fixture, so setup runs once and is shared — watch for a single
  "creating project demo" in the seed phase. It's cached, so the next run
  reuses it until `eac offline prune`.
- **Built-in judges** (`Regex`, `Contains`) and a **custom one**
  (`CalledTool`), which is what anything product-specific looks like.

## Add a dataset of your own

Write the file, then add it to `eac.yml` with the name its `Dataset` has and
its path relative to `eac.yml`:

```yaml
datasets:
  - name: basic_example_python
    runtime: python
    path: dataset.py
  - name: my_feature
    runtime: python
    path: my_feature/dataset.py
```

One dataset per file, and each names its runtime; `python` is the only one so far.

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
