//! The params and results of the methods an SDK worker answers.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::fields::{no_object, no_strings, nullable};
use super::types::{
    Case, DatasetRef, Handle, HandleSchema, Metrics, Mode, Object, Record, Score, Seed,
};

#[derive(Serialize, JsonSchema)]
pub struct DiscoverParams<'a> {
    pub dataset: &'a DatasetRef,
}

/// What only the dataset's code knows; its dataset.yml says the rest.
#[derive(Default, Deserialize, JsonSchema)]
pub struct DiscoverResult {
    /// Offline: every case.
    #[serde(default, deserialize_with = "nullable")]
    pub cases: Vec<Case>,
    /// JSON Schema of the runner's --args.
    #[serde(default)]
    pub args_schema: Option<Value>,
    /// JSON Schema of each judge's --judge-args, by judge name, for the
    /// judges that take any.
    #[serde(default, deserialize_with = "nullable")]
    pub judge_args_schemas: BTreeMap<String, Value>,
}

#[derive(Serialize, JsonSchema)]
pub struct ArgsValidateParams<'a> {
    pub dataset: &'a DatasetRef,
    pub mode: Mode,
    pub args: &'a Object,
    /// Online: the judges picked. Offline: the judges that score every case
    /// instead of each case's own, like a comparison's; empty keeps them.
    #[serde(skip_serializing_if = "no_strings")]
    pub judges: &'a [String],
    /// --judge-args, by judge name.
    #[serde(skip_serializing_if = "no_object")]
    pub judge_args: &'a Object,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct ArgsValidateResult {
    /// The args with defaults filled in; absent keeps them as sent.
    #[serde(default)]
    pub args: Option<Object>,
}

#[derive(Serialize, JsonSchema)]
pub struct SeedSetupParams<'a> {
    pub dataset: &'a DatasetRef,
    pub seed: &'a Seed,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct SeedSetupResult {
    #[serde(default, deserialize_with = "nullable")]
    #[schemars(with = "HandleSchema")]
    pub handle: Handle,
}

#[derive(Serialize, JsonSchema)]
pub struct SeedTeardownParams<'a> {
    pub dataset: &'a DatasetRef,
    pub seed: &'a Seed,
    #[schemars(with = "HandleSchema")]
    pub handle: &'a Handle,
}

#[derive(Serialize, JsonSchema)]
pub struct CaseExecuteParams<'a> {
    pub dataset: &'a DatasetRef,
    pub case: &'a Case,
    /// seed name -> handle
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(with = "BTreeMap<String, HandleSchema>")]
    pub seeds: BTreeMap<&'a str, &'a Handle>,
    #[serde(skip_serializing_if = "no_object")]
    pub args: &'a Object,
    /// Tag the agent run with this so its trace can be fetched for judging.
    pub conversation_id: &'a str,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct CaseExecuteResult {
    /// Must be JSON-serializable: it crosses the phase boundary to judge.
    #[serde(default)]
    pub output: Option<Object>,
    /// Overrides the conversation id eac sent, if the agent used another.
    #[serde(default)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    pub metrics: Option<Metrics>,
}

#[derive(Serialize, JsonSchema)]
pub struct CaseJudgeParams<'a> {
    pub dataset: &'a DatasetRef,
    pub case: &'a Case,
    /// Judges that score the case instead of its own, by name, like a
    /// comparison's; empty keeps its own.
    #[serde(skip_serializing_if = "no_strings")]
    pub judges: &'a [String],
    pub output: &'a Option<Object>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<&'a str>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(with = "BTreeMap<String, HandleSchema>")]
    pub seeds: BTreeMap<&'a str, &'a Handle>,
    /// The agent trace from the agent trace provider.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation: Option<&'a Value>,
    /// --judge-args, by judge name.
    #[serde(skip_serializing_if = "no_object")]
    pub judge_args: &'a Object,
}

/// Also what online.judge returns.
#[derive(Default, Deserialize, JsonSchema)]
pub struct CaseJudgeResult {
    #[serde(default, deserialize_with = "nullable")]
    pub scores: Vec<Score>,
}

#[derive(Serialize, JsonSchema)]
pub struct OnlineFetchParams<'a> {
    pub dataset: &'a DatasetRef,
    /// RFC 3339; only records in [since, until).
    pub since: &'a str,
    pub until: &'a str,
    pub limit: usize,
    #[serde(skip_serializing_if = "no_object")]
    pub args: &'a Object,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct OnlineFetchResult {
    #[serde(default, deserialize_with = "nullable")]
    pub records: Vec<Record>,
}

#[derive(Serialize, JsonSchema)]
pub struct OnlineJudgeParams<'a> {
    pub dataset: &'a DatasetRef,
    pub record: Record,
    /// The judges picked, by the names their YAML gives them.
    pub judges: &'a [String],
    /// --judge-args, by judge name.
    #[serde(skip_serializing_if = "no_object")]
    pub judge_args: &'a Object,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation: Option<&'a Value>,
}
