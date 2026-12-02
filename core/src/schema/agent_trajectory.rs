//! The agent trajectory: an agent run in Harbor's Agent Trajectory
//! Interchange Format, ATIF-v1.8
//! (https://github.com/harbor-framework/harbor/blob/main/rfcs/0001-trajectory-format.md).
//! Update the version here and in `AgentTrajectory`'s description when these types
//! follow a newer one.
//!
//! eac saves a trajectory as the JSON it got, so fields these types leave out
//! are kept, and reads it with these types for the LLM usage it records.

// The fields eac doesn't read are typed so a trajectory is checked against
// the whole format.
#![allow(dead_code)]

use anyhow::{anyhow, Result};
use schemars::JsonSchema;
use serde::Deserialize;
use serde_json::Value;

use super::types::{Metrics, Object};

/// An agent run's trajectory, in ATIF-v1.8. Custom data goes in the `extra`
/// objects.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct AgentTrajectory {
    /// Like "ATIF-v1.8".
    pub schema_version: String,
    /// The run's id, which subagents and continuations may share.
    #[serde(default)]
    pub session_id: Option<String>,
    /// This trajectory's own id. Subagent trajectories must have one.
    #[serde(default)]
    pub trajectory_id: Option<String>,
    pub agent: Agent,
    /// Every system prompt, user message and agent turn, in order.
    pub steps: Vec<Step>,
    #[serde(default)]
    pub notes: Option<String>,
    /// Totals for the trajectory's own steps.
    #[serde(default)]
    pub final_metrics: Option<FinalMetrics>,
    /// The file the trajectory continues in, like after a context summary.
    #[serde(default)]
    pub continued_trajectory_ref: Option<String>,
    /// Subagents' trajectories, which observations refer to by `trajectory_id`.
    #[serde(default)]
    pub subagent_trajectories: Vec<AgentTrajectory>,
    #[serde(default)]
    pub extra: Option<Object>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Agent {
    /// Like "claude-code".
    pub name: String,
    pub version: String,
    /// The model steps use unless they name their own.
    #[serde(default)]
    pub model_name: Option<String>,
    /// The tools the agent could call, in OpenAI's function calling format.
    #[serde(default)]
    pub tool_definitions: Vec<Object>,
    #[serde(default)]
    pub extra: Option<Object>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Step {
    /// From 1, in order.
    pub step_id: u64,
    /// ISO 8601.
    #[serde(default)]
    pub timestamp: Option<String>,
    pub source: StepSource,
    /// Agent steps only, when it isn't the agent's.
    #[serde(default)]
    pub model_name: Option<String>,
    /// Agent steps only, like "low" or a score.
    #[serde(default)]
    pub reasoning_effort: Option<ReasoningEffort>,
    /// The system prompt, the user's message or the agent's reply, which may be
    /// empty.
    pub message: Content,
    /// Agent steps only.
    #[serde(default)]
    pub reasoning_content: Option<String>,
    /// Agent steps only.
    #[serde(default)]
    pub tool_calls: Vec<ToolCall>,
    /// What the step's tool calls or actions returned.
    #[serde(default)]
    pub observation: Option<Observation>,
    /// Agent steps only.
    #[serde(default)]
    pub metrics: Option<StepMetrics>,
    /// How many LLM calls the step's metrics add up. 0 for an agent step that
    /// didn't call one. Absent means 1.
    #[serde(default)]
    pub llm_call_count: Option<u64>,
    /// Copied from an earlier trajectory for context, so it isn't a new
    /// interaction.
    #[serde(default)]
    pub is_copied_context: Option<bool>,
    #[serde(default)]
    pub extra: Option<Object>,
}

#[derive(Debug, PartialEq, Eq, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum StepSource {
    System,
    User,
    Agent,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum ReasoningEffort {
    Level(String),
    Score(f64),
}

/// Text, or a list of parts for multimodal content.
#[derive(Debug, Deserialize, JsonSchema)]
#[serde(untagged)]
pub enum Content {
    Text(String),
    Parts(Vec<ContentPart>),
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ContentPart {
    pub r#type: ContentType,
    /// Text parts only.
    #[serde(default)]
    pub text: Option<String>,
    /// Image and audio parts only.
    #[serde(default)]
    pub source: Option<MediaSource>,
}

#[derive(Debug, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ContentType {
    Text,
    Image,
    Audio,
}

/// An image or audio file, stored beside the trajectory.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct MediaSource {
    /// Like "image/png" or "audio/wav".
    pub media_type: String,
    /// A file path or URL.
    pub path: String,
    /// Audio only.
    #[serde(default)]
    pub duration_sec: Option<f64>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ToolCall {
    /// What the observation's result refers to it by.
    pub tool_call_id: String,
    pub function_name: String,
    pub arguments: Object,
    #[serde(default)]
    pub extra: Option<Object>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Observation {
    pub results: Vec<ObservationResult>,
}

/// What one tool call or action returned.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct ObservationResult {
    /// The tool call's `tool_call_id`. Absent for an action that wasn't one.
    #[serde(default)]
    pub source_call_id: Option<String>,
    #[serde(default)]
    pub content: Option<Content>,
    /// The subagents the call delegated to.
    #[serde(default)]
    pub subagent_trajectory_ref: Vec<SubagentTrajectoryRef>,
    #[serde(default)]
    pub extra: Option<Object>,
}

/// A subagent's trajectory: one of `subagent_trajectories`, or a file.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct SubagentTrajectoryRef {
    #[serde(default)]
    pub trajectory_id: Option<String>,
    #[serde(default)]
    pub trajectory_path: Option<String>,
    #[serde(default)]
    pub session_id: Option<String>,
    #[serde(default)]
    pub extra: Option<Object>,
}

/// An agent step's LLM usage.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct StepMetrics {
    /// Every input token, cached ones included.
    #[serde(default)]
    pub prompt_tokens: Option<u64>,
    /// Reasoning and tool calls included.
    #[serde(default)]
    pub completion_tokens: Option<u64>,
    /// The prompt tokens read from a cache.
    #[serde(default)]
    pub cached_tokens: Option<u64>,
    #[serde(default)]
    pub cost_usd: Option<f64>,
    #[serde(default)]
    pub prompt_token_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub completion_token_ids: Option<Vec<i64>>,
    #[serde(default)]
    pub logprobs: Option<Vec<f64>>,
    /// Others, like `reasoning_tokens` and `cache_creation_input_tokens`.
    #[serde(default)]
    pub extra: Option<Object>,
}

/// Totals for a trajectory's own steps.
#[derive(Debug, Deserialize, JsonSchema)]
pub struct FinalMetrics {
    #[serde(default)]
    pub total_prompt_tokens: Option<u64>,
    #[serde(default)]
    pub total_completion_tokens: Option<u64>,
    #[serde(default)]
    pub total_cached_tokens: Option<u64>,
    #[serde(default)]
    pub total_cost_usd: Option<f64>,
    /// May differ from the number of steps, if `notes` says why.
    #[serde(default)]
    pub total_steps: Option<u64>,
    #[serde(default)]
    pub extra: Option<Object>,
}

impl AgentTrajectory {
    /// Reads a trajectory, saying where it isn't ATIF.
    pub fn parse(trajectory: &Value) -> Result<AgentTrajectory> {
        if trajectory.is_null() {
            return Err(anyhow!("the runner returned no agent trajectory"));
        }
        serde_path_to_error::deserialize(trajectory)
            .map_err(|e| anyhow!("the agent trajectory isn't ATIF: {}: {}", e.path(), e.inner()))
    }

    /// The LLM usage the trajectory records, its subagents' included. Steps
    /// copied from an earlier trajectory were counted there. ATIF doesn't
    /// record how long LLM calls took.
    pub fn metrics(&self) -> Metrics {
        let mut m = Metrics::default();
        self.add_metrics(&mut m);
        m
    }

    fn add_metrics(&self, m: &mut Metrics) {
        let steps = self
            .steps
            .iter()
            .filter(|s| s.source == StepSource::Agent && s.is_copied_context != Some(true));
        let (mut input, mut output, mut cached, mut cost) = (0.0, 0.0, 0.0, 0.0);
        for s in steps {
            m.llm_calls += s.llm_call_count.unwrap_or(1);
            m.tool_calls += s.tool_calls.len() as u64;
            let Some(usage) = &s.metrics else { continue };
            input += usage.prompt_tokens.unwrap_or(0) as f64;
            output += usage.completion_tokens.unwrap_or(0) as f64;
            cached += usage.cached_tokens.unwrap_or(0) as f64;
            cost += usage.cost_usd.unwrap_or(0.0);
            m.reasoning_tokens += extra_number(&usage.extra, "reasoning_tokens");
            m.cache_write_tokens += extra_number(&usage.extra, "cache_creation_input_tokens");
        }
        // The totals win, since they may count steps the trajectory leaves out.
        if let Some(totals) = &self.final_metrics {
            input = totals.total_prompt_tokens.map_or(input, |t| t as f64);
            output = totals.total_completion_tokens.map_or(output, |t| t as f64);
            cached = totals.total_cached_tokens.map_or(cached, |t| t as f64);
            cost = totals.total_cost_usd.unwrap_or(cost);
        }
        m.input_tokens += input;
        m.output_tokens += output;
        m.total_tokens += input + output;
        m.cache_read_tokens += cached;
        m.cost_usd += cost;
        for sub in &self.subagent_trajectories {
            sub.add_metrics(m);
        }
    }
}

fn extra_number(extra: &Option<Object>, key: &str) -> f64 {
    extra.as_ref().and_then(|e| e.get(key)).and_then(Value::as_f64).unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn step(id: u64, source: &str, metrics: Value) -> Value {
        json!({"step_id": id, "source": source, "message": "", "metrics": metrics})
    }

    #[test]
    fn metrics_add_up_agent_steps_and_subagents() {
        let sub = json!({
            "schema_version": "ATIF-v1.8",
            "trajectory_id": "sub",
            "agent": {"name": "searcher", "version": "1"},
            "steps": [step(1, "agent", json!({"prompt_tokens": 5, "completion_tokens": 1, "cost_usd": 0.01}))],
        });
        let mut copied = step(3, "agent", json!({"prompt_tokens": 1000}));
        copied["is_copied_context"] = json!(true);
        let mut called = step(
            4,
            "agent",
            json!({
                "prompt_tokens": 100,
                "completion_tokens": 20,
                "cached_tokens": 60,
                "cost_usd": 0.1,
                "extra": {"reasoning_tokens": 8, "cache_creation_input_tokens": 30},
            }),
        );
        called["tool_calls"] =
            json!([{"tool_call_id": "c1", "function_name": "search", "arguments": {}}]);
        called["llm_call_count"] = json!(2);
        let trajectory = json!({
            "schema_version": "ATIF-v1.8",
            "agent": {"name": "triage", "version": "1"},
            "steps": [step(1, "user", Value::Null), step(2, "agent", Value::Null), copied, called],
            "subagent_trajectories": [sub],
            "custom": "kept",
        });

        let m = AgentTrajectory::parse(&trajectory).unwrap().metrics();
        assert_eq!((m.input_tokens, m.output_tokens, m.total_tokens), (105.0, 21.0, 126.0));
        assert_eq!(
            (m.cache_read_tokens, m.cache_write_tokens, m.reasoning_tokens),
            (60.0, 30.0, 8.0)
        );
        assert!((m.cost_usd - 0.11).abs() < 1e-9);
        // The step without metrics, the one with two calls, and the subagent's.
        assert_eq!((m.llm_calls, m.tool_calls), (4, 1));
    }

    #[test]
    fn final_metrics_win_over_the_steps() {
        let trajectory = json!({
            "schema_version": "ATIF-v1.8",
            "agent": {"name": "triage", "version": "1"},
            "steps": [step(1, "agent", json!({"prompt_tokens": 10, "cost_usd": 0.1}))],
            "final_metrics": {"total_prompt_tokens": 50},
        });
        let m = AgentTrajectory::parse(&trajectory).unwrap().metrics();
        assert_eq!((m.input_tokens, m.cost_usd), (50.0, 0.1));
    }

    #[test]
    fn a_trajectory_that_isnt_atif_says_where() {
        let trajectory = json!({
            "schema_version": "ATIF-v1.8",
            "agent": {"name": "triage", "version": "1"},
            "steps": [{"step_id": 1, "source": "agent", "message": "", "tool_calls": [{"tool_call_id": "c1", "function_name": "f", "arguments": "{}"}]}],
        });
        let e = AgentTrajectory::parse(&trajectory).unwrap_err().to_string();
        assert!(e.contains("steps[0].tool_calls[0].arguments"), "{e}");
    }
}
