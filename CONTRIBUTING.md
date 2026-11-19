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
4. Ask someone else to add the `accepted` label to the issue. Craft then
   publishes everything and merges the branch back into `main`.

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

Install the CLI and the SDK from a GitHub release, here `0.0.1`:

```sh
gh release download 0.0.1 -R getsentry/eac -p eac-Darwin-universal -O ~/.local/bin/eac
chmod +x ~/.local/bin/eac
gh release download 0.0.1 -R getsentry/eac -p 'eac_sdk-*.whl' -D /tmp/eac
uv pip install /tmp/eac/eac_sdk-0.0.1-py3-none-any.whl    # in your project
```

### Before the first PyPI release

- Get approval to publish the SDK. PyPI is public, and the sdist includes its
  source.
- Onboard to `getsentry/publish` for the release bot and PyPI credentials.
