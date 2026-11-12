from __future__ import annotations

from abc import ABC, abstractmethod
from dataclasses import dataclass
from datetime import datetime
from typing import Any, Sequence

from eac.credential import Credential
from eac.models import LLMMetrics


@dataclass(frozen=True)
class AgentTrace:
    """A run's agent trace and the LLM usage it records. The usage replaces
    what the runner reported."""

    trace: Any
    metrics: LLMMetrics | None = None


class AgentTraceProvider(ABC):
    """Fetches a run's agent trace for judges, e.g. from Sentry.

    eac calls it once per case in the judge phase and stores the trace in the
    run, so re-judging doesn't fetch it again. With several providers, the
    first one that returns a trace wins. Configure it under
    `offline.agent_trace_provider` or `online.agent_trace_provider` in eac.yml
    or a dataset.yml. eac builds it with the entry's config as keyword
    arguments. May be async.
    """

    #: What the provider needs. eac checks them before the phases that use
    #: it, so build clients when they're first used, not in __init__.
    credentials: Sequence[Credential] = ()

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
        """Return the trace tagged with conversation_id, as an AgentTrace or
        any JSON value, or None if there isn't one."""
