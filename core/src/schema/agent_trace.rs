//! The agent trace: an agent run as OpenTelemetry spans, with the attributes
//! of the GenAI semantic conventions
//! (https://github.com/open-telemetry/semantic-conventions-genai/tree/v0.1.0).
//!
//! eac saves a trace as the JSON it got, so fields these types leave out are
//! kept, and reads its model calls' attributes for the LLM usage it records.

use anyhow::{anyhow, Result};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::de::Error as _;
use serde::{Deserialize, Deserializer};
use serde_json::Value;

use super::types::{Metrics, Object};

/// The operations that call a model.
const MODEL_CALLS: [&str; 3] = ["chat", "generate_content", "text_completion"];

/// An agent run's OpenTelemetry spans, with GenAI semantic conventions
/// attributes.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct AgentTrace {
    /// In any order. Parents link them into a tree.
    pub spans: Vec<Span>,
}

/// An Otel span, with GenAI attributes.
///
/// https://opentelemetry.io/docs/specs/otel/trace/api/#span
// The fields eac doesn't read are typed so a trace is checked against them.
#[allow(dead_code)]
#[derive(Debug, Deserialize, JsonSchema)]
pub struct Span {
    pub span_id: String,
    /// Absent for a root span.
    #[serde(default)]
    pub parent_span_id: Option<String>,
    #[serde(default)]
    pub trace_id: Option<String>,
    /// Like "chat gpt-6" or "execute_tool search_issues".
    pub name: String,
    /// RFC 3339.
    #[serde(default)]
    pub start_time: Option<DateTime<Utc>>,
    /// RFC 3339.
    #[serde(default)]
    pub end_time: Option<DateTime<Utc>>,
    #[serde(default)]
    pub attributes: SpanAttributes,
    #[serde(default)]
    pub status: Option<SpanStatus>,
}

/// Whether a span's operation failed.
///
/// https://opentelemetry.io/docs/specs/otel/trace/api/#set-status
#[allow(dead_code)]
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SpanStatus {
    pub code: StatusCode,
    #[serde(default)]
    pub message: Option<String>,
}

/// https://opentelemetry.io/docs/specs/otel/trace/api/#set-status
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum StatusCode {
    Unset,
    Ok,
    Error,
}

/// The GenAI attributes of agent, model call and tool call spans, and any
/// others. Messages and tool calls are JSON strings.
///
/// https://github.com/open-telemetry/semantic-conventions-genai/blob/main/docs/gen-ai/registry/README.md#attributes
#[allow(dead_code)]
#[derive(Debug, Default, Deserialize, JsonSchema)]
pub struct SpanAttributes {
    /// Like "chat", "execute_tool" or "invoke_agent".
    #[serde(rename = "gen_ai.operation.name", default)]
    pub operation_name: Option<String>,
    #[serde(rename = "gen_ai.provider.name", default)]
    pub provider_name: Option<String>,
    #[serde(rename = "gen_ai.request.model", default)]
    pub request_model: Option<String>,
    #[serde(rename = "gen_ai.response.model", default)]
    pub response_model: Option<String>,
    #[serde(rename = "gen_ai.response.id", default)]
    pub response_id: Option<String>,
    #[serde(rename = "gen_ai.response.finish_reasons", default)]
    pub response_finish_reasons: Option<Vec<String>>,

    #[serde(rename = "gen_ai.agent.id", default)]
    pub agent_id: Option<String>,
    #[serde(rename = "gen_ai.agent.name", default)]
    pub agent_name: Option<String>,
    #[serde(rename = "gen_ai.agent.description", default)]
    pub agent_description: Option<String>,
    #[serde(rename = "gen_ai.agent.version", default)]
    pub agent_version: Option<String>,
    #[serde(rename = "gen_ai.conversation.id", default)]
    pub conversation_id: Option<String>,

    #[serde(rename = "gen_ai.system_instructions", default)]
    pub system_instructions: Option<Value>,
    #[serde(rename = "gen_ai.input.messages", default)]
    pub input_messages: Option<Value>,
    #[serde(rename = "gen_ai.output.messages", default)]
    pub output_messages: Option<Value>,
    #[serde(rename = "gen_ai.tool.definitions", default)]
    pub tool_definitions: Option<Value>,

    #[serde(rename = "gen_ai.usage.input_tokens", default, deserialize_with = "count")]
    #[schemars(with = "Option<u64>")]
    pub input_tokens: Option<f64>,
    #[serde(rename = "gen_ai.usage.output_tokens", default, deserialize_with = "count")]
    #[schemars(with = "Option<u64>")]
    pub output_tokens: Option<f64>,
    #[serde(rename = "gen_ai.usage.cache_read.input_tokens", default, deserialize_with = "count")]
    #[schemars(with = "Option<u64>")]
    pub cache_read_input_tokens: Option<f64>,
    #[serde(rename = "gen_ai.usage.cache_write.input_tokens", default, deserialize_with = "count")]
    #[schemars(with = "Option<u64>")]
    pub cache_write_input_tokens: Option<f64>,
    #[serde(rename = "gen_ai.usage.reasoning.output_tokens", default, deserialize_with = "count")]
    #[schemars(with = "Option<u64>")]
    pub reasoning_output_tokens: Option<f64>,

    #[serde(rename = "gen_ai.tool.name", default)]
    pub tool_name: Option<String>,
    /// Like "function", "extension" or "datastore".
    #[serde(rename = "gen_ai.tool.type", default)]
    pub tool_type: Option<String>,
    #[serde(rename = "gen_ai.tool.description", default)]
    pub tool_description: Option<String>,
    #[serde(rename = "gen_ai.tool.call.id", default)]
    pub tool_call_id: Option<String>,
    #[serde(rename = "gen_ai.tool.call.arguments", default)]
    pub tool_call_arguments: Option<Value>,
    #[serde(rename = "gen_ai.tool.call.result", default)]
    pub tool_call_result: Option<Value>,

    #[serde(flatten)]
    pub other: Object,
}

impl AgentTrace {
    /// Reads a trace, saying where it isn't one.
    pub fn parse(trace: &Value) -> Result<AgentTrace> {
        if trace.is_null() {
            return Err(anyhow!("the runner returned no agent trace"));
        }
        serde_path_to_error::deserialize(trace)
            .map_err(|e| anyhow!("the agent trace isn't valid: {}: {}", e.path(), e.inner()))
    }

    /// The first `gen_ai.conversation.id` its spans record.
    pub fn conversation_id(&self) -> Option<&str> {
        self.spans.iter().find_map(|s| s.attributes.conversation_id.as_deref())
    }

    /// The LLM usage the trace's model call spans record, and how many tools
    /// it ran. Spans like `invoke_agent` often total their children's usage,
    /// so only model calls count. Cost is Sentry's `gen_ai.cost.total_tokens`,
    /// in USD, since OpenTelemetry records none.
    pub fn metrics(&self) -> Metrics {
        let mut m = Metrics::default();
        for span in &self.spans {
            let a = &span.attributes;
            let operation = a.operation_name.as_deref();
            if operation == Some("execute_tool") {
                m.tool_calls += 1;
            }
            if !operation.is_some_and(|o| MODEL_CALLS.contains(&o)) {
                continue;
            }
            m.llm_calls += 1;
            m.input_tokens += a.input_tokens.unwrap_or(0.0);
            m.output_tokens += a.output_tokens.unwrap_or(0.0);
            m.cache_read_tokens += a.cache_read_input_tokens.unwrap_or(0.0);
            m.cache_write_tokens += a.cache_write_input_tokens.unwrap_or(0.0);
            m.reasoning_tokens += a.reasoning_output_tokens.unwrap_or(0.0);
            m.cost_usd += number(a.other.get("gen_ai.cost.total_tokens"));
            if let (Some(start), Some(end)) = (span.start_time, span.end_time) {
                m.llm_duration_seconds += (end - start).as_seconds_f64().max(0.0);
            }
        }
        m.total_tokens = m.input_tokens + m.output_tokens;
        m
    }
}

/// A numeric attribute, which some exporters record as a string.
fn number(value: Option<&Value>) -> f64 {
    match value {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(0.0),
        Some(Value::String(s)) => s.parse().unwrap_or(0.0),
        _ => 0.0,
    }
}

/// A token count. OpenTelemetry records an integer, but Sentry stores numbers
/// as floats and some exporters write them as strings.
fn count<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<f64>, D::Error> {
    let value = Value::deserialize(deserializer)?;
    let n = match &value {
        Value::Null => return Ok(None),
        Value::Number(n) => n.as_f64(),
        Value::String(s) => s.parse().ok(),
        _ => None,
    };
    n.map(Some).ok_or_else(|| D::Error::custom(format!("expected a number, got {value}")))
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn metrics_add_up_model_calls_and_tools() {
        let trace = json!({
            "spans": [
                {
                    "span_id": "1",
                    "name": "invoke_agent triage",
                    // A total of its children's usage, which isn't counted again.
                    "attributes": {"gen_ai.operation.name": "invoke_agent", "gen_ai.usage.input_tokens": 1000},
                },
                {
                    "span_id": "2",
                    "parent_span_id": "1",
                    "name": "chat gpt-6",
                    "start_time": "2026-12-01T10:00:00Z",
                    "end_time": "2026-12-01T10:00:01.5Z",
                    "attributes": {
                        "gen_ai.operation.name": "chat",
                        "gen_ai.usage.input_tokens": 100,
                        "gen_ai.usage.output_tokens": 20,
                        "gen_ai.usage.cache_read.input_tokens": 60,
                        "gen_ai.usage.cache_write.input_tokens": 30,
                        "gen_ai.usage.reasoning.output_tokens": 8,
                        "gen_ai.cost.total_tokens": 0.1,
                    },
                },
                {
                    "span_id": "3",
                    "parent_span_id": "1",
                    "name": "execute_tool search",
                    "attributes": {"gen_ai.operation.name": "execute_tool", "gen_ai.tool.name": "search"},
                    "status": {"code": "error", "message": "timed out"},
                },
                {
                    "span_id": "4",
                    "parent_span_id": "1",
                    "name": "chat gpt-6",
                    // Counts as a string or a float, and attributes of its own.
                    "attributes": {
                        "gen_ai.operation.name": "chat",
                        "gen_ai.usage.input_tokens": "5",
                        "gen_ai.usage.output_tokens": 2.0,
                        "sentry.op": "gen_ai.chat",
                    },
                    "custom": "kept",
                },
            ],
        });

        let m = AgentTrace::parse(&trace).unwrap().metrics();
        assert_eq!((m.input_tokens, m.output_tokens, m.total_tokens), (105.0, 22.0, 127.0));
        assert_eq!(
            (m.cache_read_tokens, m.cache_write_tokens, m.reasoning_tokens),
            (60.0, 30.0, 8.0)
        );
        assert_eq!((m.cost_usd, m.llm_duration_seconds), (0.1, 1.5));
        assert_eq!((m.llm_calls, m.tool_calls), (2, 1));
    }

    #[test]
    fn a_trace_that_isnt_valid_says_where() {
        let trace = json!({"spans": [{"span_id": "1", "name": "chat", "start_time": "yesterday"}]});
        let e = AgentTrace::parse(&trace).unwrap_err().to_string();
        assert!(e.contains("spans[0].start_time"), "{e}");

        let trace =
            json!({"spans": [{"span_id": "1", "name": "chat", "status": {"code": "ERROR"}}]});
        let e = AgentTrace::parse(&trace).unwrap_err().to_string();
        assert!(e.contains("spans[0].status.code"), "{e}");

        for (attribute, value) in [
            ("gen_ai.tool.name", json!(1)),
            ("gen_ai.usage.input_tokens", json!("lots")),
            ("gen_ai.response.finish_reasons", json!("stop")),
        ] {
            let trace = json!({"spans": [{"span_id": "1", "name": "chat", "attributes": {attribute: value}}]});
            let e = AgentTrace::parse(&trace).unwrap_err().to_string();
            assert!(e.contains(&format!("spans[0].attributes.{attribute}")), "{e}");
        }
    }
}
