from __future__ import annotations

from abc import ABC, abstractmethod
from collections.abc import Mapping
from typing import ClassVar


class Credential(ABC):
    """Credentials a seed, runner, judge or provider needs, such as a token in
    .env or a CLI login.

    List them in `credentials` on a Seed, Judge or provider, or return them
    from a runner's credentials(). Before each phase, eac checks every
    distinct credential the phase needs and stops if one isn't set up. On a
    terminal it offers to log in first, and `eac auth` logs in to every one.

    eac rebuilds credentials in other processes from their class and fields,
    so make each a frozen dataclass whose fields are JSON values, or a class
    that takes no arguments. Credentials with the same class and fields are
    checked once. A list field comes back as a tuple.
    """

    #: Shown in status lines and prompts, e.g. "github". A dataclass field
    #: with a default can replace it, to name instances differently.
    name: ClassVar[str]

    @abstractmethod
    def is_authenticated(self, env: Mapping[str, str]) -> bool:
        """Whether the credentials are present and still work. `env` is the
        environment, which includes the .env next to eac.yml. May be async."""

    def authenticate(self) -> dict[str, str]:
        """Obtain the credentials and return any environment variables they
        need. Once the credential checks out, eac saves them for later
        commands in its artifacts directory, never in .env. It runs on the
        terminal, so it can prompt or run a command like `gh auth login`.
        Raise RuntimeError saying what went wrong when it can't finish. May
        be async.

        Without it, eac shows `setup_instructions` instead of offering to log
        in.
        """
        raise RuntimeError("it can't be set up from eac")

    @property
    def setup_instructions(self) -> str:
        """How to set the credentials up by hand."""
        return ""
