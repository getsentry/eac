"""OpenTelemetry GenAI spans as an ATIF trajectory, for a runner to return."""

from __future__ import annotations

import json
import warnings
from typing import Any, Iterable, Mapping

from eac.protocol import AgentTrajectory, ContentPart, MediaSource, Observation, Step, StepMetrics, ToolCall

#: The operations that call a model, from OpenTelemetry's GenAI semantic
#: conventions v0.1.0.
MODEL_CALLS = {"chat", "generate_content", "text_completion"}


def from_otel(spans: Iterable[Mapping[str, Any]], *, agent_name: str, agent_version: str) -> AgentTrajectory:
    """An agent run's trajectory, in ATIF-v1.8, from the attributes of its
    OpenTelemetry GenAI spans (semantic conventions v0.1.0), in the order
    they started. Attributes may be JSON strings or already parsed.

    Each model call is an agent step with its reply, reasoning, tool calls and
    token usage, after the messages its input adds: the first call's system
    instructions and messages, then each later call's messages since the last
    reply. Tool results go on the step that called the tools. Other spans,
    like `execute_tool`, are skipped, since the next call's input has their
    results. OpenTelemetry records no cost, so steps have none.
    """
    steps: list[Step] = []
    tool_definitions: list[dict[str, Any]] = []
    model_name: str | None = None
    session_id: str | None = None
    for span in spans:
        if not _is_model_call(span):
            continue
        inputs = _json_list(span, "gen_ai.input.messages")
        if steps:
            inputs = _since_last_reply(inputs)
        else:
            for part in _json_list(span, "gen_ai.system_instructions"):
                if part.get("type") == "text":
                    steps.append({"step_id": len(steps) + 1, "source": "system", "message": part["content"]})
        for message in inputs:
            _add_input(steps, message)

        outputs = _json_list(span, "gen_ai.output.messages")
        steps.append(_agent_step(len(steps) + 1, outputs[0] if outputs else {}, span))
        tool_definitions = tool_definitions or [_tool(d) for d in _json_list(span, "gen_ai.tool.definitions")]
        model_name = model_name or span.get("gen_ai.request.model") or span.get("gen_ai.response.model")
        session_id = session_id or span.get("gen_ai.conversation.id")

    trajectory: AgentTrajectory = {
        "schema_version": "ATIF-v1.8",
        "agent": {"name": agent_name, "version": agent_version, "model_name": model_name},
        "steps": steps,
    }
    if tool_definitions:
        trajectory["agent"]["tool_definitions"] = tool_definitions
    if session_id:
        trajectory["session_id"] = session_id
    return trajectory


def _is_model_call(span: Mapping[str, Any]) -> bool:
    """Spans without an operation name count if they have the model's reply."""
    operation = span.get("gen_ai.operation.name")
    return operation in MODEL_CALLS or (operation is None and "gen_ai.output.messages" in span)


def _since_last_reply(messages: list[dict[str, Any]]) -> list[dict[str, Any]]:
    """A later call's input repeats the conversation so far, so only what
    comes after the model's last reply is new."""
    replies = [i for i, message in enumerate(messages) if message.get("role") == "assistant"]
    return messages[replies[-1] + 1 :] if replies else messages


def _add_input(steps: list[Step], message: dict[str, Any]) -> None:
    """A message the model was sent, as a step, or as results on the step
    whose tool calls they answer."""
    parts = message.get("parts") or []
    responses = [part for part in parts if part.get("type") == "tool_call_response"]
    agent_steps = [step for step in steps if step["source"] == "agent"]
    if responses and agent_steps:
        observation: Observation = agent_steps[-1].get("observation") or {"results": []}
        agent_steps[-1]["observation"] = observation
        for part in responses:
            observation["results"].append({"source_call_id": part.get("id"), "content": _text(part.get("response"))})
        return
    role = message.get("role")
    step: Step = {"step_id": len(steps) + 1, "source": "user", "message": _content(parts)}
    if role == "system":
        step["source"] = "system"
    elif role == "assistant":
        # A reply from before this run, like an earlier turn's.
        step["source"] = "agent"
        step["is_copied_context"] = True
    steps.append(step)


def _agent_step(step_id: int, reply: dict[str, Any], span: Mapping[str, Any]) -> Step:
    parts = reply.get("parts") or []
    step: Step = {"step_id": step_id, "source": "agent", "message": _content(parts)}
    if reasoning := [part["content"] for part in parts if part.get("type") == "reasoning"]:
        step["reasoning_content"] = "\n".join(reasoning)
    calls: list[ToolCall] = [
        {
            "tool_call_id": part.get("id") or f"call_{step_id}_{i}",
            "function_name": part["name"],
            "arguments": _arguments(part.get("arguments")),
        }
        for i, part in enumerate(parts)
        if part.get("type") == "tool_call"
    ]
    if calls:
        step["tool_calls"] = calls
    if model := span.get("gen_ai.response.model") or span.get("gen_ai.request.model"):
        step["model_name"] = model

    metrics: StepMetrics = {}
    if (tokens := span.get("gen_ai.usage.input_tokens")) is not None:
        metrics["prompt_tokens"] = int(tokens)
    if (tokens := span.get("gen_ai.usage.output_tokens")) is not None:
        metrics["completion_tokens"] = int(tokens)
    if (tokens := span.get("gen_ai.usage.cache_read.input_tokens")) is not None:
        metrics["cached_tokens"] = int(tokens)
    extra = {
        key: int(value)
        for key, attribute in [
            ("reasoning_tokens", "gen_ai.usage.reasoning.output_tokens"),
            ("cache_creation_input_tokens", "gen_ai.usage.cache_write.input_tokens"),
        ]
        if (value := span.get(attribute)) is not None
    }
    if extra:
        metrics["extra"] = extra
    if metrics:
        step["metrics"] = metrics
    return step


def _content(parts: list[dict[str, Any]]) -> str | list[ContentPart]:
    """Text parts as one string, or as content parts beside images and
    audio given by URI. Inline data has no place in ATIF, which refers to
    files."""
    texts = [part["content"] for part in parts if part.get("type") == "text"]
    media = [part for part in parts if part.get("type") == "uri" and part.get("modality") in ("image", "audio")]
    if not media:
        return "\n".join(texts)
    content: list[ContentPart] = [{"type": "text", "text": text} for text in texts]
    for part in media:
        source: MediaSource = {"media_type": part.get("mime_type") or "", "path": part["uri"]}
        content.append({"type": "image" if part["modality"] == "image" else "audio", "source": source})
    return content


def _arguments(arguments: Any) -> dict[str, Any]:
    """A tool call's arguments as the object ATIF needs. JSON text is read,
    and anything that isn't an object is kept under "value"."""
    if isinstance(arguments, str):
        try:
            arguments = json.loads(arguments)
        except json.JSONDecodeError:
            pass
    if arguments is None:
        return {}
    return arguments if isinstance(arguments, dict) else {"value": arguments}


def _tool(definition: dict[str, Any]) -> dict[str, Any]:
    """An OpenTelemetry tool definition in OpenAI's function format, which
    ATIF uses. Other types are kept as they are."""
    if definition.get("type") != "function":
        return definition
    function = {key: definition[key] for key in ("name", "description", "parameters") if key in definition}
    return {"type": "function", "function": function}


def _text(value: Any) -> str:
    return value if isinstance(value, str) else json.dumps(value)


def _json_list(span: Mapping[str, Any], key: str) -> list[dict[str, Any]]:
    value = span.get(key)
    if isinstance(value, str):
        try:
            value = json.loads(value)
        except json.JSONDecodeError as exc:
            warnings.warn(f"skipping {key}, which isn't valid JSON: {exc}", stacklevel=3)
            return []
    return list(value) if isinstance(value, list) else []
