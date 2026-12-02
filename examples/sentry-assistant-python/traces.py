"""The agent's saved runs, in .traces/, each with its answer and its trajectory in ATIF.
They stand in for agent traces a real product would send to Sentry: the offline runs make them, and the online evals read them back as production traffic.
See https://docs.sentry.io/product/agents for full docs.
"""

import json
from datetime import datetime
from pathlib import Path

TRACES = Path(__file__).parent / ".traces"


def save_run(run):
    TRACES.mkdir(exist_ok=True)
    (TRACES / f"{run['conversation_id']}.json").write_text(json.dumps(run, indent=2))


def recent_runs(since, until):
    """The runs started in [since, until), oldest first."""
    runs = [json.loads(path.read_text()) for path in TRACES.glob("*.json")]
    in_window = [r for r in runs if since <= datetime.fromisoformat(r["started_at"]) < until]
    return sorted(in_window, key=lambda r: r["started_at"])
