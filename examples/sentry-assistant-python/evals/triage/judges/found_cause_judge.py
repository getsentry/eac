from typing import Any

from eac import Case, Judge, Score


class FoundCauseJudge(Judge):
    """Passes if the agent named the function that needs fixing."""

    name = "found_cause"

    def judge(
        self,
        case: Case,
        *,
        seed_results: dict[str, dict[str, Any]],
        agent_trace: Any = None,
    ) -> Score | None:
        expected = case.expected_output["function"]
        actual = case.run_results.get("function")
        
        # Accepts "checkout.apply_coupon()" for "apply_coupon".
        if (actual or "").split(".")[-1].removesuffix("()") == (expected or ""):
            return Score.passed(self.name)
        
        return Score.failed(self.name, f"expected {expected}, actual {actual}")
