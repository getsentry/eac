from eac import Case, OnlineRunner, Window

from traces import recent_conversations


class OnlineTriageRunner(OnlineRunner):
    """Collects the conversations agent.py saved as production traffic."""

    def collect_cases(self, window: Window) -> list[Case]:
        conversations = recent_conversations(window.since, window.until)
        sampled = [c for c in conversations if window.samples(c["conversation_id"])]
        
        cases = []
        for c in sampled[: window.limit]:
            cases.append(
                Case(
                    name=c["conversation_id"],
                    input={"alert": c["alert"]},
                    run_results=c["answer"],
                    conversation_id=c["conversation_id"],
                )
            )
        
        return cases
