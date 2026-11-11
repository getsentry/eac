//! Each dataset's results in the shape of seer's RunResult, so an upload
//! provider can send them to the evals platform as they are.

use std::collections::BTreeSet;

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::cases::{Output, Scored, Status};
use super::manifest::{Dataset, Manifest};
use crate::eac::Source;
use crate::schema::{Case, Metrics, Object, Score};

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct RunResult {
    pub dataset_name: String,
    pub created_at: DateTime<Utc>,
    /// The cases; seer's API still calls them scenarios.
    pub scenarios: Vec<CaseResult>,
    pub duration_seconds: f64,
    pub metadata: Object,
    pub source: Source,
    pub summary: RunSummary,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct CaseResult {
    pub name: String,
    pub status: Status,
    pub input: Object,
    pub output: Option<Object>,
    pub expected_output: Option<Object>,
    pub error: Option<String>,
    pub scores: Vec<Score>,
    pub otel_metrics: Metrics,
    pub conversation_id: Option<String>,
    /// The output's "attributes" object, plus the case's splits.
    pub attributes: Object,
    pub start_time: Option<DateTime<Utc>>,
    pub end_time: Option<DateTime<Utc>>,
    pub cost_usd: f64,
    pub duration_seconds: f64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct RunSummary {
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub errors: usize,
    /// Judges that produced at least one score.
    pub evaluators: Vec<String>,
}

/// Metrics from the case's trace win over what the runner reported.
pub fn case_result(
    case: &Case,
    out: &Output,
    scored: &Scored,
    trace_metrics: Option<Metrics>,
) -> CaseResult {
    let metrics = trace_metrics
        .or_else(|| out.metrics.clone())
        .unwrap_or_default();
    let mut attributes = out
        .output
        .as_ref()
        .and_then(|o| o.get("attributes"))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    if !case.splits.is_empty() {
        attributes.insert("splits".to_string(), json!(case.splits));
    }
    CaseResult {
        name: case.name.clone(),
        status: scored.status,
        input: out.input.clone().unwrap_or_default(),
        output: out.output.clone(),
        expected_output: case.expected_output.clone(),
        error: Some(scored.error.clone()).filter(|e| !e.is_empty()),
        scores: scored.scores.clone(),
        cost_usd: metrics.cost_usd,
        otel_metrics: metrics,
        conversation_id: out.conversation_id.clone(),
        attributes,
        start_time: out.started_at,
        end_time: out.ended_at,
        duration_seconds: out.duration_seconds,
    }
}

pub fn run_result(
    m: &Manifest,
    d: &Dataset,
    scenarios: Vec<CaseResult>,
    duration_seconds: f64,
) -> RunResult {
    let count = |status| scenarios.iter().filter(|c| c.status == status).count();
    let evaluators: BTreeSet<&str> = scenarios
        .iter()
        .flat_map(|c| &c.scores)
        .filter(|s| s.score.is_some())
        .map(|s| s.name.as_str())
        .collect();
    let summary = RunSummary {
        total: scenarios.len(),
        passed: count(Status::Passed),
        failed: count(Status::Failed),
        errors: count(Status::Error),
        evaluators: evaluators.into_iter().map(String::from).collect(),
    };
    RunResult {
        dataset_name: d.name.clone(),
        created_at: m.created_at,
        duration_seconds,
        metadata: metadata(m, d),
        source: m.source.clone(),
        summary,
        scenarios,
    }
}

/// What distinguishes this run from others of the same dataset, using seer's
/// metadata keys where it has them.
fn metadata(m: &Manifest, d: &Dataset) -> Object {
    let mut meta = Object::new();
    let mut put = |key: &str, value: Value| {
        if !value.is_null() {
            meta.insert(key.to_string(), value);
        }
    };
    put("run_id", json!(m.id));
    put("variant", json!(m.variant));
    if let Some(arm) = &m.comparison {
        put("comparison", json!(arm.comparison));
        put("arm", json!(arm.arm));
    }
    if let Some(shard) = &m.shard {
        put("shard_index", json!(shard.index));
        put("shard_count", json!(shard.count));
    }
    if let Some(window) = &m.window {
        put("online", json!(true));
        put("window_since", json!(window.since));
        put("window_until", json!(window.until));
        put("limit", json!(window.limit));
    }
    put("agent", json!(d.agent));
    if !d.args.is_empty() {
        put("args", Value::Object(d.args.clone()));
    }
    if !d.judges.is_empty() {
        put("judges", json!(d.judges));
    }
    if !d.judge_args.is_empty() {
        put("judge_args", Value::Object(d.judge_args.clone()));
    }
    let source = &m.source;
    put("branch_name", json!(source.branch));
    put("sha", json!(source.sha));
    put("pr_number", json!(source.pr_number.map(|n| n.to_string())));
    put("ci_run_url", json!(source.run_url));
    for (key, value) in &m.metadata {
        put(key, json!(value));
    }
    meta
}
