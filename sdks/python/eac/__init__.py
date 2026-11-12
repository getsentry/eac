"""eac - define evals in code, run them with the eac CLI."""

from eac.credential import Credential
from eac.judge.judge import Judge
from eac.models import (
    Case,
    Context,
    LLMMetrics,
    OfflineRunner,
    OnlineRunner,
    Record,
    Score,
    from_jsonl,
    stable_hash,
)
from eac.protocol import PROTOCOL_VERSION
from eac.seed.provider import CachedSeed, SeedCacheProvider, SeedRef
from eac.seed.seed import Seed, current_week_salt
from eac.trace.provider import AgentTrace, AgentTraceProvider
from eac.upload.provider import ResultUploadProvider

__all__ = [
    "AgentTrace",
    "AgentTraceProvider",
    "CachedSeed",
    "Case",
    "Context",
    "Credential",
    "Judge",
    "LLMMetrics",
    "OfflineRunner",
    "OnlineRunner",
    "PROTOCOL_VERSION",
    "Record",
    "ResultUploadProvider",
    "Score",
    "Seed",
    "SeedCacheProvider",
    "SeedRef",
    "current_week_salt",
    "from_jsonl",
    "stable_hash",
]
