# Contributing

See [`core/README.md`](core/README.md#build) for building and testing the CLI, and each [SDK's](sdks) README for its code.

## Releasing

eac ships as two packages that always release together, because they share a
protocol version:

- `eac` - the CLI, as binaries on the repo's
  [GitHub releases](https://github.com/getsentry/eac/releases)
- `eac-sdk` - the Python SDK, on PyPI (`uv add eac-sdk`), Sentry's internal
  index, and attached to each GitHub release

Releases run through [Craft](https://craft.sentry.dev), configured in
[`.craft.yml`](.craft.yml).

### Releasing a new version

1. Open a PR that sets the new version in [`VERSION`](VERSION) and copies it
   into the CLI and SDK:

   ```sh
   echo 0.2.0 > VERSION
   make version
   ```

2. Once it's merged, run the **Release** workflow from the Actions tab. It
   releases the version in `VERSION`: Craft creates a `release/<version>`
   branch and a release issue in
   [`getsentry/publish`](https://github.com/getsentry/publish).
3. Review the changelog on the release branch and wait for CI to pass.
4. Check the issue's targets. A checked target is skipped, so leave `github`,
   `pypi` and `sentry-pypi` unchecked.
5. Ask someone else to add the `accepted` label to the issue. Craft then
   publishes everything and merges the branch back into `main`.

The `sentry-pypi` target doesn't upload anything itself. It adds the version to
`packages.ini` in [`getsentry/pypi`](https://github.com/getsentry/pypi), whose
CI fetches it from public PyPI. So it only works once `pypi` has published.

### Testing locally

Craft can't publish to your machine, but its dry runs show what a release
would do without pushing anything. They only see committed changes:

```sh
export GITHUB_TOKEN=$(gh auth token)
npx @sentry/craft targets                             # check .craft.yml
npx @sentry/craft prepare $(cat VERSION) --dry-run    # preview the release branch
```

To try your changes, install from this checkout:

```sh
make install                                   # the CLI
uv add --editable path/to/eac/sdks/python      # the SDK, in your project
```

### Trying a release in another project

Install a release's CLI and SDK, here `0.0.2`:

```sh
EAC_VERSION=0.0.2 bash docs/public/install    # the installer at eac.sentry.dev/install
uv add eac-sdk==0.0.2                         # in your project
```

To install the SDK from Sentry's internal index instead, add it to the
project's `pyproject.toml`. It lists a version once `getsentry/pypi`'s CI has
built it:

```toml
[[tool.uv.index]]
url = "https://pypi.devinfra.sentry.io/simple"
```
