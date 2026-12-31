from __future__ import annotations

from abc import ABC, abstractmethod
from collections.abc import Mapping


class Credential(ABC):
    """Credentials a fixture/runner/judge requires, such as a token in .env or a CLI login.

    List them in `credentials` on a Fixture, Judge or runner. Before each phase,
    eac checks every credential the phase needs and stops if one isn't set up.
    """

    #: Shown in status lines and prompts, e.g. "github".
    name: str

    @abstractmethod
    def is_authenticated(self, env: Mapping[str, str]) -> bool:
        """Whether the credentials are present and still work."""

    def authenticate(self) -> dict[str, str]:
        """Obtain the credentials and return any environment variables they
        need. Once the credential checks out, eac saves them for later
        commands in its artifacts directory, never in .env. It runs on the
        terminal, so it can prompt or run a command like `gh auth login`.
        Raise RuntimeError saying what went wrong when it can't finish, which
        eac shows.

        Without it, the credential can only be set up by hand, so eac doesn't
        offer to log in.
        """
        raise RuntimeError("it can't be set up from eac")
