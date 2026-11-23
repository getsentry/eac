import getpass
from collections.abc import Mapping

from eac import Credential


class OpenRouterKey(Credential):
    """An OpenRouter API key. Logging in asks for one, and eac saves it for later runs."""

    name = "openrouter"

    def is_authenticated(self, env: Mapping[str, str]) -> bool:
        return bool(env.get("OPENROUTER_API_KEY"))

    def authenticate(self) -> dict[str, str]:
        print("Create a key at https://openrouter.ai/settings/keys")
        return {"OPENROUTER_API_KEY": getpass.getpass("OpenRouter API key: ").strip()}

    @property
    def setup_instructions(self) -> str:
        return "Set OPENROUTER_API_KEY. Get a key at https://openrouter.ai/settings/keys."
