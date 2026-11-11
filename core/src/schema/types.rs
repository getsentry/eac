//! Types shared by worker and provider methods.

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::fields::{is_empty, is_true, nullable, yes};

pub type Object = Map<String, Value>;

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Case {
    pub name: String,
    #[serde(default, skip_serializing_if = "is_empty")]
    pub input: Option<Object>,
    #[serde(default, skip_serializing_if = "is_empty")]
    pub expected_output: Option<Object>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub splits: Vec<String>,
    /// A disabled case runs only when picked by name or by one of its splits.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub enabled: bool,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub seeds: Vec<Seed>,
    /// Names, for display only. Judges run inside the worker.
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub judges: Vec<String>,
}

impl Case {
    pub fn named(name: String, input: Option<Object>) -> Case {
        Case {
            name,
            input,
            expected_output: None,
            splits: vec![],
            enabled: true,
            seeds: vec![],
            judges: vec![],
        }
    }
}

/// A fixture. `key` is a content hash, and seeds with the same key are set up
/// once and shared.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Seed {
    pub name: String,
    pub key: String,
    /// Cached seeds are reused across runs while their key matches. Uncached
    /// ones are torn down after the run, e.g. because the agent mutates them.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub cache: bool,
}

/// What a seed's setup returned. It must be JSON-serializable because it's
/// written to seeds.json and read back by a later phase.
pub type Handle = Object;

// An alias can't derive JsonSchema. Handle fields use this schema so the
// generated types keep the name.
/// What a seed's setup returned. It must be JSON-serializable because it's
/// written to seeds.json and read back by a later phase.
#[derive(JsonSchema)]
#[schemars(rename = "Handle")]
pub(super) struct HandleSchema(#[allow(dead_code)] Object);

/// One thing the system already did, observed in production.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Record {
    pub id: String,
    /// Identifies the production run's agent trace for the agent trace provider.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(default, skip_serializing_if = "is_empty")]
    pub input: Option<Object>,
    #[serde(default, skip_serializing_if = "is_empty")]
    pub output: Option<Object>,
}

/// A score from 0 to 1. A null score is diagnostic and doesn't affect the
/// verdict.
#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct Score {
    pub name: String,
    #[serde(default)]
    pub score: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub explanation: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metadata: Option<Object>,
    /// What an LLM judge spent producing this score.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub llm_judge_metrics: Option<Metrics>,
}

/// LLM usage for one case, reported by the runner or derived from its trace.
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

/// A code reference, either `module.path:attr` or `./file.py:attr` relative
/// to the project root.
pub type CodeRef = String;

/// Where a dataset's code is, per its dataset.yml. Every worker method that
/// needs the dataset gets this, so a worker can import it in any phase.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct DatasetRef {
    /// The dataset's name, from its dataset.yml.
    pub name: String,
    pub mode: Mode,
    /// The OfflineRunner or OnlineRunner, as a class or a configured instance.
    pub runner: CodeRef,
    /// Offline: the sequence of Cases.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cases: Option<CodeRef>,
    /// Online: the judges `eac online judge --judge` picks from.
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub judges: Vec<JudgeRef>,
}

/// A judge named in a dataset.yml or in eac.yml's online.judges.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct JudgeRef {
    /// The name --judge and --judge-args use. Its scores keep the judge's own
    /// name.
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
