from typing import Any

from eac import Case, Judge, Score


class FoundIssueJudge(Judge):
    """Passes if the agent named the issue the seed created for the expected
    error, or no issue when there's nothing to find."""

    name = "found_issue"

    def judge(
        self,
        case: Case,
        *,
        seed_results: dict[str, dict[str, Any]],
        agent_trace: Any = None,
    ) -> Score | None:
        error = case.expected_output["error"]
        
        expected = seed_results["incident"]["issues"][error] if error else None
        actual = case.run_results.get("issue")
        
        if actual == expected:
            return Score.passed(self.name)
        
        return Score.failed(self.name, f"expected {expected}, actual {actual}")
