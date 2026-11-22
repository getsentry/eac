//! Types shared by worker methods.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::fields::{is_empty, is_true, nullable, yes};

pub type Object = Map<String, Value>;

/// An offline case, or a production run collected for online judging.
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
    pub output: Option<Object>,
    /// The ID the agent's run was tagged with, for judges to fetch its trace
    /// by. Set like `output`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Vec::is_empty")]
    pub splits: Vec<String>,
    /// A disabled case runs only when picked by name or by one of its splits.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Vec::is_empty")]
    pub seeds: Vec<Seed>,
    /// The judges' names, for display. The worker runs the judges itself.
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Vec::is_empty")]
    pub judges: Vec<String>,
}

impl Default for Case {
    fn default() -> Case {
        Case {
            name: String::new(),
            input: None,
            expected_output: None,
            output: None,
            conversation_id: None,
            splits: vec![],
            enabled: true,
            seeds: vec![],
            judges: vec![],
        }
    }
}

/// A fixture. Seeds with the same `key`, a content hash, are set up once and
/// shared.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Seed {
    pub name: String,
    pub key: String,
    /// Whether to reuse the seed across runs while its key matches. Turn it off
    /// for seeds the agent changes, so they're torn down after each run.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub cache: bool,
    /// The credentials setting it up or tearing it down needs, including its
    /// children's.
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Vec::is_empty")]
    pub credentials: Vec<Credential>,
}

/// A credential a seed, runner or judge needs, like a token or a CLI login. The
/// SDK rebuilds it from `path` and `fields`, so eac can check each distinct one
/// once.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Credential {
    /// The credential's class, as a code reference.
    pub path: CodeRef,
    /// The arguments its class is built with.
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Object::is_empty")]
    pub fields: Object,
    /// Shown in status lines and prompts, like "github".
    pub name: String,
    /// How to set it up by hand, shown when it isn't set up.
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "String::is_empty")]
    pub setup_instructions: String,
    /// Can only be set up by hand, so eac shows the instructions instead of
    /// offering to log in.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub manual: bool,
}

impl Credential {
    /// Credentials with the same class and fields are the same.
    pub fn key(&self) -> String {
        format!("{}:{}", self.path, Value::Object(self.fields.clone()))
    }
}

/// What a seed's setup returned. Saved to seeds.json for later phases, so it
/// must be JSON.
pub type Handle = Object;

// An alias can't derive JsonSchema. Handle fields use this schema so the
// generated types keep the name.
/// What a seed's setup returned. Saved to seeds.json for later phases, so it
/// must be JSON.
#[derive(JsonSchema)]
#[schemars(rename = "Handle")]
pub(super) struct HandleSchema(#[allow(dead_code)] Object);

/// A judge's score from 0 to 1. A null score is recorded but doesn't count
/// toward pass or fail.
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct Score {
    /// The judge's name.
    pub name: String,
    #[serde(default)]
    pub score: Option<f64>,
    /// Why the judge gave this score.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
    /// Anything else the judge recorded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Object>,
    /// The judge's own LLM usage.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_judge_metrics: Option<Metrics>,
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

/// The params to select cases from production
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

/// A code reference, either `module.path:attr` or `./file.py:attr` relative
/// to the project root.
pub type CodeRef = String;

/// Where a dataset's code is, from its dataset.yml. Sent with every method that
/// needs the dataset, so any worker can import it.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct DatasetRef {
    /// The dataset's name, from its dataset.yml.
    pub name: String,
    pub mode: Mode,
    /// The OfflineRunner or OnlineRunner, as a class or a configured instance.
    pub runner: CodeRef,
    /// The dataset's cases. Offline only.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cases: Option<CodeRef>,
    /// The judges --judge picks from. Online only.
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Vec::is_empty")]
    pub judges: Vec<JudgeRef>,
}

/// A judge named in a dataset.yml's online.judges.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct JudgeRef {
    /// The name --judge and --judge-args use. Scores still carry the judge's
    /// own name.
    pub name: String,
    /// A Judge class, built with no arguments, or a configured instance.
    pub path: CodeRef,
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
