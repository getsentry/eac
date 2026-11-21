from __future__ import annotations

from abc import ABC, abstractmethod
from collections.abc import Mapping
from typing import Any, Self


class Credential(ABC):
    """Credentials a seed, runner or judge needs, such as a token in .env or
    a CLI login.

    List them in `credentials` on a Seed, Judge or runner. Before each phase,
    eac checks every distinct credential the phase needs and stops if one
    isn't set up. On a terminal it offers to log in first.

    eac rebuilds credentials in other processes from their class and
    arguments, so build them with JSON values. Credentials with the same class
    and arguments are checked once.
    """

    #: Shown in status lines and prompts, e.g. "github".
    name: str

    def __new__(cls, /, *args: Any, **kwargs: Any) -> Self:
        if cls.__init__ is object.__init__ and (args or kwargs):
            raise TypeError(f"{cls.__qualname__}() takes no arguments")
        credential = super().__new__(cls)
        # object.__setattr__ works on frozen dataclasses too.
        object.__setattr__(credential, "_eac_built_with", (args, kwargs))
        return credential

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
