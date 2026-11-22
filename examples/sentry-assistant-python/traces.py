"""The agent's saved conversations, in .traces/. 
They represent agent traces a real product would send to Sentry: the offline runs make them, and the online evals read them back as production traffic.
See https://docs.sentry.io/product/agents for full docs.
"""

import json
from datetime import datetime
from pathlib import Path

TRACES = Path(__file__).parent / ".traces"


def save_conversation(conversation):
    TRACES.mkdir(exist_ok=True)
    (TRACES / f"{conversation['conversation_id']}.json").write_text(json.dumps(conversation, indent=2))


def load_conversation(conversation_id):
    path = TRACES / f"{conversation_id}.json"
    return json.loads(path.read_text()) if path.exists() else None


def recent_conversations(since, until):
    """The conversations started in [since, until), oldest first."""
    conversations = [json.loads(path.read_text()) for path in TRACES.glob("*.json")]
    in_window = [c for c in conversations if since <= datetime.fromisoformat(c["started_at"]) < until]
    return sorted(in_window, key=lambda c: c["started_at"])
