from eac import Case

from evals.triage.judges.found_cause_judge import FoundCauseJudge
from evals.triage.judges.found_issue_judge import FoundIssueJudge
from evals.triage.judges.tools_judge import ToolsJudge
from evals.triage.judges.triage_llm_judge import TriageLLMJudge
from evals.triage.fixture import Incident

JUDGES = [FoundIssueJudge(), FoundCauseJudge(), TriageLLMJudge(), ToolsJudge()]

# Every case shares one incident: a release with three checkout bugs and an
# unrelated error, so the agent has to pick the right issue for each alert.
# "error" is the one in fixture.REQUESTS behind the alert, and "function" is the
# one the fix changes.
OFFLINE_CASES = [
    Case(
        name="coupon",
        input={
            "alert": "Since {release} went out, customers say checkout fails when they use a coupon code.",
        },
        expected_output={
            "error": "coupon",
            "function": "apply_coupon",
        },
        fixtures=[Incident()],
        judges=JUDGES,
    ),
    Case(
        name="quantity",
        input={
            "alert": "Since {release}, customers can't check out when they order more than one of something."
        },
        expected_output={
            "error": "quantity",
            "function": "parse_line",
        },
        fixtures=[Incident()],
        judges=JUDGES,
    ),
    Case(
        name="empty_cart",
        input={
            "alert": "Since {release}, checkout crashes when a customer's cart is empty."
        },
        expected_output={
            "error": "empty_cart",
            "function": "average_price"
        },
        fixtures=[Incident()],
        judges=JUDGES,
    ),
    Case(
        name="false_alarm",
        input={
            "alert": "A customer says checkout has been broken since {release}. Is it?",
        },
        expected_output={
            "error": None,
            "function": None,
        },
        fixtures=[Incident()],
        judges=JUDGES,
    ),
]
