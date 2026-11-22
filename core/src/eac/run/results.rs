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
use crate::schema::{schema_settings, Case, Metrics, Object, Score, Window};

/// The results format's version. Bump it on any change a reader could trip
/// over, like a removed or renamed field or a new status.
pub const RESULTS_VERSION: u32 = 3;

/// The results of judging one dataset in one run, saved as
/// results/<dataset>.json in the run's directory.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[schemars(title = "eac results")]
pub struct RunResult {
    /// The version of this format. Changes that could break a reader bump it.
    #[schemars(extend("const" = RESULTS_VERSION))]
    pub schema_version: u32,
    pub run_id: String,
    pub dataset_name: String,
    /// When the run started.
    pub created_at: DateTime<Utc>,
    pub args: Args,
    /// Every case judged, in the dataset's order.
    pub cases: Vec<CaseResult>,
    /// How long judging the dataset took.
    pub duration_seconds: f64,
    /// The dataset.yml's `metadata`, with the run's --meta values over it.
    pub metadata: Object,
    pub source: Source,
}

/// What the run was asked to do.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
#[serde(tag = "mode", rename_all = "lowercase")]
pub enum Args {
    Offline(OfflineArgs),
    Online(OnlineArgs),
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct OfflineArgs {
    /// --args.
    pub runner_args: Object,
    /// A comparison's judges, replaces each case's defined judges.
    pub judges: Vec<String>,
    /// --judge-args.
    pub judge_args: Object,
    pub comparison: Option<String>,
    pub arm: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct OnlineArgs {
    /// --args.
    pub runner_args: Object,
    /// --judge.
    pub judges: Vec<String>,
    /// --judge-args.
    pub judge_args: Object,
    pub window: Window,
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
        run_id: m.id.clone(),
        dataset_name: d.name.clone(),
        created_at: m.created_at,
        args: run_args(m, d),
        cases,
        duration_seconds,
        metadata: metadata(m, d),
        source: m.source.clone(),
    }
}

fn metadata(m: &Manifest, d: &Dataset) -> Object {
    let mut metadata = d.metadata.clone();
    metadata.extend(m.metadata.iter().map(|(key, value)| (key.clone(), json!(value))));
    metadata
}

fn run_args(m: &Manifest, d: &Dataset) -> Args {
    let (runner_args, judges, judge_args) =
        (d.args.clone(), d.judges.clone(), d.judge_args.clone());
    match &m.window {
        Some(window) => {
            Args::Online(OnlineArgs { runner_args, judges, judge_args, window: window.clone() })
        }
        None => Args::Offline(OfflineArgs {
            runner_args,
            judges,
            judge_args,
            comparison: m.comparison.as_ref().map(|c| c.comparison.clone()),
            arm: m.comparison.as_ref().map(|c| c.arm.clone()),
        }),
    }
}

/// The JSON Schema of results/<ds>.json, as eac writes it.
pub fn results_schema() -> Value {
    schema_settings()
        .for_serialize()
        .into_generator()
        .into_root_schema_for::<RunResult>()
        .to_value()
}
