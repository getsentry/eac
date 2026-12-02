import json
import unittest

from eac import from_otel


def chat(input_messages: str, reply: str) -> dict[str, str]:
    output = [{"role": "assistant", "parts": [{"type": "text", "content": reply}]}]
    return {
        "gen_ai.operation.name": "chat",
        "gen_ai.input.messages": input_messages,
        "gen_ai.output.messages": json.dumps(output),
    }


class FromOtel(unittest.TestCase):
    def test_an_attribute_that_isnt_json_is_skipped_with_a_warning(self) -> None:
        question = json.dumps([{"role": "user", "parts": [{"type": "text", "content": "What's broken?"}]}])
        spans = [chat(question, "Let me look."), chat(question[:20], "Checkout raises a KeyError.")]
        with self.assertWarnsRegex(UserWarning, "skipping gen_ai.input.messages, which isn't valid JSON"):
            trajectory = from_otel(spans, agent_name="chatbot", agent_version="1.0")
        steps = [(step["source"], step["message"]) for step in trajectory["steps"]]
        self.assertEqual(
            steps,
            [("user", "What's broken?"), ("agent", "Let me look."), ("agent", "Checkout raises a KeyError.")],
        )

    def test_an_attribute_that_isnt_a_list_is_skipped(self) -> None:
        spans = [chat(json.dumps({"role": "user"}), "Hello.")]
        trajectory = from_otel(spans, agent_name="chatbot", agent_version="1.0")
        self.assertEqual([step["source"] for step in trajectory["steps"]], ["agent"])


if __name__ == "__main__":
    unittest.main()
