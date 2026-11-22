from eac import Judge, Score


class FoundCauseJudge(Judge):
    """Passes if the agent named the function that needs fixing."""

    name = "found_cause"

    def judge(self, case, *, seeds, agent_trace=None):
        expected = case.expected_output["function"]
        actual = case.output.get("function")
        
        # Accepts "checkout.apply_coupon()" for "apply_coupon".
        if (actual or "").split(".")[-1].removesuffix("()") == (expected or ""):
            return Score.passed(self.name)
        
        return Score.failed(self.name, f"expected {expected}, actual {actual}")
