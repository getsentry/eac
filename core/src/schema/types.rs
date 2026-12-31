//! Types shared by worker methods.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::fields::{is_empty, is_true, nullable, yes};

pub type Object = Map<String, Value>;

/// An offline case's name.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Case {
    /// Unique in its dataset. An online case's id.
    pub name: String,
    #[serde(default, skip_serializing_if = "is_empty")]
    pub input: Option<Object>,
    #[serde(default, skip_serializing_if = "is_empty")]
    pub expected_output: Option<Object>,
    /// What the system produced: a collected online case's production output,
    /// or the runner's output when eac sends the case to be judged. Absent
    /// otherwise, including when the runner failed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub run_results: Option<Object>,
    /// The ID the agent's run was tagged with.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Vec::is_empty")]
    pub splits: Vec<String>,
    /// A disabled case runs only when picked by name or by one of its splits.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Vec::is_empty")]
    pub fixtures: Vec<Fixture>,
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Vec::is_empty")]
    pub judges: Vec<String>,
}

impl Default for Case {
    fn default() -> Case {
        Case {
            name: String::new(),
            input: None,
            expected_output: None,
            run_results: None,
            conversation_id: None,
            splits: vec![],
            enabled: true,
            fixtures: vec![],
            judges: vec![],
        }
    }
}

/// Something a case needs set up. Fixtures with the same `key`, a content
/// hash, are set up once and shared.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Fixture {
    pub name: String,
    pub key: String,
    /// Whether to keep the fixture for later runs, instead of tearing it down after
    /// this one.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub cache: bool,
}

/// A credential a fixture, runner or judge needs, like a token or a CLI login.
#[derive(Clone, Debug, Deserialize, JsonSchema)]
pub struct Credential {
    /// Set by the SDK. Equal credentials share an id.
    pub id: String,
    /// Shown in status lines and prompts, like "github".
    pub name: String,
    /// Can only be set up by hand, so eac doesn't offer to log in.
    #[serde(default)]
    pub manual: bool,
    /// Whether it's set up and works.
    #[serde(default)]
    pub authenticated: bool,
}

/// A run phase. eac checks its credentials before it starts.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Phase {
    Setup,
    Execute,
    Judge,
}

/// A judge's score from 0 to 1, or a metric's count per item. A score passes
/// at its threshold or above. Neither a null score nor a metric counts toward
/// pass or fail.
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct Score {
    pub name: String,
    #[serde(default, rename = "type")]
    pub kind: ScoreType,
    /// Null for metrics.
    #[serde(default)]
    pub score: Option<f64>,
    /// The lowest score that passes, from the judge. Absent counts as 1.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub threshold: Option<f64>,
    /// A metric's counts, in display order.
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<MetricItem>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Object>,
    /// The judge's own LLM usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_judge_metrics: Option<Metrics>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl Score {
    /// Whether the score reaches its threshold. None for a null score or a
    /// metric.
    pub fn passed(&self) -> Option<bool> {
        self.score.map(|score| score >= self.threshold.unwrap_or(1.0))
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ScoreType {
    #[default]
    Standard,
    Metric,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct MetricItem {
    /// Unique to the metric.
    pub name: String,
    pub count: f64,
}

/// LLM usage: tokens, calls, time and cost.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Metrics {
    pub input_tokens: f64,
    pub output_tokens: f64,
    pub total_tokens: f64,
    pub cache_read_tokens: f64,
    pub cache_write_tokens: f64,
    pub reasoning_tokens: f64,
    pub llm_duration_seconds: f64,
    pub llm_calls: u64,
    pub tool_calls: u64,
    pub cost_usd: f64,
}

/// Which production runs to collect.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Window {
    #[schemars(extend("format" = "date-time"))]
    pub since: String,
    #[schemars(extend("format" = "date-time"))]
    pub until: String,
    pub limit: usize,
    /// The fraction of runs to collect, picked by a hash of each run's id.
    #[serde(default = "full_sample")]
    pub sample_rate: f64,
}

fn full_sample() -> f64 {
    1.0
}

/// Where a dataset's code is, from its dataset.yml. Code references are
/// `module.path:attr` or `./file.py:attr`, relative to the project root.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct DatasetRef {
    pub name: String,
    pub mode: Mode,
    /// The OfflineRunner or OnlineRunner, as a class or a configured instance.
    pub runner: String,
    /// The dataset's cases. Offline only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cases: Option<String>,
    /// The judges --judge picks from. Online only.
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Vec::is_empty")]
    pub judges: Vec<JudgeRef>,
}

/// A judge named in a dataset.yml's online.judges.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct JudgeRef {
    /// The name --judge and --judge-args use.
    pub name: String,
    /// A Judge class, built with no arguments, or a configured instance.
    pub path: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Offline,
    Online,
}

impl Mode {
    pub fn as_str(self) -> &'static str {
        match self {
            Mode::Offline => "offline",
            Mode::Online => "online",
        }
    }
}
