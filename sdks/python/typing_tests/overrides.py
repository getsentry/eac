"""Subclasses written the way the README shows, that `make typecheck` checks
against the base classes. Never run."""

from __future__ import annotations

from collections.abc import Mapping
from typing import Any

from eac import AgentRun, AgentTrace, Case, Credential, Judge, OfflineRunner, OnlineRunner, Score, Seed, Window


class Key(Credential):
    name = "key"

    def is_authenticated(self, env: Mapping[str, str]) -> bool:
        return "KEY" in env

    def authenticate(self) -> dict[str, str]:
        return {"KEY": "x"}


class Project(Seed):
    name = "project"

    def setup(self) -> dict[str, Any]:
        return {"id": 1}

    def cleanup(self, handle: dict[str, Any]) -> None:
        pass

    def load_cached(self, key: str) -> dict[str, Any] | None:
        return None

    def save_cached(self, key: str, handle: dict[str, Any]) -> None:
        pass

    def delete_cached(self, key: str) -> None:
        pass


class Runner(OfflineRunner):
    credentials = [Key()]

    def run_case(self, case: Case, *, seeds: dict[str, dict[str, Any]], conversation_id: str) -> dict[str, Any]:
        return {"echo": case.input}


class Prod(OnlineRunner):
    def collect_cases(self, window: Window) -> list[Case]:
        return []


class Matches(Judge):
    name = "matches"

    def judge(self, case: Case, *, seeds: dict[str, dict[str, Any]], agent_trace: Any = None) -> Score | None:
        return Score.passed(self.name)

    def get_agent_trace(self, run: AgentRun) -> AgentTrace | None:
        return None


CASES = [Case(name="c", seeds=[Project()], judges=[Matches()])]
