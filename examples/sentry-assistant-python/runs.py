"""The agent's saved runs, in .runs/, each with its answer and its ATIF document.
They stand in for the runs a real product would store: the offline runs make them, and the online evals read them back as production traffic.
"""

import json
from datetime import datetime
from pathlib import Path

RUNS = Path(__file__).parent / ".runs"


def save_run(run):
    RUNS.mkdir(exist_ok=True)
    (RUNS / f"{run['conversation_id']}.json").write_text(json.dumps(run, indent=2))


def recent_runs(since, until):
    """The runs started in [since, until), oldest first."""
    runs = [json.loads(path.read_text()) for path in RUNS.glob("*.json")]
    in_window = [r for r in runs if since <= datetime.fromisoformat(r["started_at"]) < until]
    return sorted(in_window, key=lambda r: r["started_at"])
