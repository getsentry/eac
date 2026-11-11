from __future__ import annotations

from abc import ABC, abstractmethod
from dataclasses import dataclass
from datetime import datetime
from typing import Any

from eac.models import LLMMetrics


@dataclass(frozen=True)
class AgentTrace:
    """A run's agent trace, and the LLM usage it shows. The usage replaces
    what the runner reported in the results."""

    trace: Any
    metrics: LLMMetrics | None = None


class AgentTraceProvider(ABC):
    """Fetches the agent trace of a run, e.g. from Sentry, for judges.

    eac asks during the judge phase, once per case, and keeps the trace in
    the run so a re-judge doesn't ask again. With several providers, the
    first that has a trace wins. Name it under offline.agent_trace_provider
    or online.agent_trace_provider in eac.yml, or in a dataset.yml; eac
    builds it with the entry's config as keyword arguments. May be async.
    """

    @abstractmethod
    def fetch(
        self,
        *,
        conversation_id: str,
        dataset: str,
        agent: str | None,
        case: str,
        started_at: datetime | None,
        ended_at: datetime | None,
    ) -> AgentTrace | Any | None:
        """The trace tagged with conversation_id, as an AgentTrace or any
        JSON value, or None if there is none."""
