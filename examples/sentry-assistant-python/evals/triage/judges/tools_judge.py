from atif.v2 import AtifTrajectoriesDocument
from eac import Case, Judge, Score

from agent import FUNCTIONS  # the agent's tools, by name


class ToolsJudge(Judge):
    """Counts how many times the agent called each of its tools.
    More calls aren't better or worse, so it's a metric. 
    By default, a metric doesn't pass or fail a case."""

    name = "tools"

    def judge(self, case: Case, atif: AtifTrajectoriesDocument) -> Score | None:
        # Start every tool at 0, so each case lists all of them, even the ones
        # the agent didn't call.
        calls = {tool_name: 0 for tool_name in FUNCTIONS}

        for trajectory in atif.trajectories:
            for step in trajectory.steps:
                for action in step.actions:
                    if action.name in calls:
                        calls[action.name] += 1

        return Score.metric(self.name, calls)
