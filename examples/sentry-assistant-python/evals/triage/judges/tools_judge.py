from atif.v2 import AtifTrajectoriesDocument
from eac import Case, Judge, Score

from agent import FUNCTIONS


class ToolsJudge(Judge):
    """Counts the agent's calls to each tool. More calls aren't better or
    worse, so it's a metric, which never passes or fails a case."""

    name = "tools"

    def judge(self, case: Case, atif: AtifTrajectoriesDocument) -> Score | None:
        called = [
            action.name
            for trajectory in atif.trajectories
            for step in trajectory.steps
            for action in step.actions
        ]
        # Every tool, even ones it didn't call, so each case lists the same items.
        return Score.metric(self.name, {tool: called.count(tool) for tool in FUNCTIONS})
