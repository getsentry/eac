//! results/<ds>.json: each dataset's results, the one file in a run's
//! directory meant for other tools. `make generate` writes its JSON Schema to
//! schemas/results.schema.json, which seer's evals and the evals platform
//! follow too. The run's other files are eac's own and may change.

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::cases::{Output, Scored, Status};
use super::manifest::{Dataset, Manifest};
use crate::eac::Source;
use crate::schema::{schema_settings, Case, Metrics, Object, Score};

/// The results format's version. Bump it on any change a reader could trip
/// over, like a removed or renamed field or a new status.
pub const RESULTS_VERSION: u32 = 2;

/// The results of judging one dataset in one run, saved as
/// results/<dataset>.json in the run's directory.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[schemars(title = "eac results")]
pub struct RunResult {
    /// The version of this format. Changes that could break a reader bump it.
    #[schemars(extend("const" = RESULTS_VERSION))]
    pub schema_version: u32,
    pub dataset_name: String,
    /// When the run started.
    pub created_at: DateTime<Utc>,
    /// Every case judged, in the dataset's order.
    pub cases: Vec<CaseResult>,
    /// How long judging the dataset took.
    pub duration_seconds: f64,
    /// What sets this run apart from others of the same dataset, like the
    /// variant, args and --meta values.
    pub metadata: Object,
    pub source: Source,
}

/// One case: what the runner returned and how the judges scored it.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct CaseResult {
    pub name: String,
    pub status: Status,
    pub input: Object,
    /// Null if the runner failed.
    pub output: Option<Object>,
    pub expected_output: Option<Object>,
    /// Why the case errored.
    pub error: Option<String>,
    pub scores: Vec<Score>,
    /// The case's LLM usage, taken from its agent trace when a judge fetched
    /// one.
    pub otel_metrics: Metrics,
    /// The agent conversation, for looking up its trace.
    pub conversation_id: Option<String>,
    /// The output's `attributes` object, plus the case's `splits`.
    pub attributes: Object,
    /// When the runner started. Null for online runs.
    pub start_time: Option<DateTime<Utc>>,
    /// When the runner finished. Null for online runs.
    pub end_time: Option<DateTime<Utc>>,
    /// How long the runner took. 0 for online runs.
    pub duration_seconds: f64,
}

/// Metrics from the case's trace win over what the runner reported.
pub fn case_result(
    case: &Case,
    out: &Output,
    scored: &Scored,
    trace_metrics: Option<Metrics>,
) -> CaseResult {
    let metrics = trace_metrics.or_else(|| out.metrics.clone()).unwrap_or_default();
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
    cases: Vec<CaseResult>,
    duration_seconds: f64,
) -> RunResult {
    RunResult {
        schema_version: RESULTS_VERSION,
        dataset_name: d.name.clone(),
        created_at: m.created_at,
        duration_seconds,
        metadata: metadata(m, d),
        source: m.source.clone(),
        cases,
    }
}

/// What distinguishes this run from others of the same dataset, using seer's
/// metadata keys where it has them. Where the run came from is in `source`.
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
    for (key, value) in &m.metadata {
        put(key, json!(value));
    }
    meta
}

/// The JSON Schema of results/<ds>.json, as eac writes it.
pub fn results_schema() -> Value {
    schema_settings()
        .for_serialize()
        .into_generator()
        .into_root_schema_for::<RunResult>()
        .to_value()
}
