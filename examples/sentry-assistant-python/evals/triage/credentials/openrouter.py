import getpass

from eac import Credential


class OpenRouterKey(Credential):
    """An OpenRouter API key. Logging in asks for one, and eac saves it for later runs."""

    name = "openrouter"

    def is_authenticated(self, env):
        return bool(env.get("OPENROUTER_API_KEY"))

    def authenticate(self):
        print("Create a key at https://openrouter.ai/settings/keys")
        return {"OPENROUTER_API_KEY": getpass.getpass("OpenRouter API key: ").strip()}

    @property
    def setup_instructions(self):
        return "Set OPENROUTER_API_KEY. Get a key at https://openrouter.ai/settings/keys."
