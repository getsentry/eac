//! The params and results of the methods an SDK worker answers.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::fields::{no_object, no_strings, nullable};
use super::types::{
    Case, Credential, DatasetRef, Handle, HandleSchema, Metrics, Mode, Object, Score, Seed,
};

#[derive(Serialize, JsonSchema)]
pub struct DiscoverParams<'a> {
    pub dataset: &'a DatasetRef,
}

/// What eac learns by importing the dataset's code. Its dataset.yml covers the
/// rest.
#[derive(Default, Deserialize, JsonSchema)]
pub struct DiscoverResult {
    /// Every case. Offline only.
    #[serde(default, deserialize_with = "nullable")]
    pub cases: Vec<Case>,
}

#[derive(Serialize, JsonSchema)]
pub struct ArgsValidateParams<'a> {
    pub dataset: &'a DatasetRef,
    pub mode: Mode,
    pub args: &'a Object,
    /// For an online run, the judges picked with --judge. For an offline run,
    /// judges that replace every case's own, as in a comparison. Empty keeps
    /// each case's judges.
    #[serde(skip_serializing_if = "no_strings")]
    pub judges: &'a [String],
    /// --judge-args, by judge name.
    #[serde(skip_serializing_if = "no_object")]
    pub judge_args: &'a Object,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct ArgsValidateResult {
    /// The credentials the runner needs.
    #[serde(default, deserialize_with = "nullable")]
    pub runner_credentials: Vec<Credential>,
    /// The credentials each of the run's judges needs, by judge name.
    #[serde(default, deserialize_with = "nullable")]
    pub judge_credentials: BTreeMap<String, Vec<Credential>>,
}

#[derive(Serialize, JsonSchema)]
pub struct CredentialsCheckParams<'a> {
    pub credentials: &'a [Credential],
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct CredentialsCheckResult {
    /// Whether each credential is set up and works, in the order sent.
    #[serde(default, deserialize_with = "nullable")]
    pub authenticated: Vec<bool>,
}

#[derive(Serialize, JsonSchema)]
pub struct CredentialsLoginParams<'a> {
    pub credential: &'a Credential,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct CredentialsLoginResult {
    /// Environment variables the credential sets. eac passes them to every
    /// process it starts and saves them once the credential checks out.
    #[serde(default, deserialize_with = "nullable")]
    pub env: BTreeMap<String, String>,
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
    /// The seed's own cache had it, so nothing was set up.
    #[serde(default)]
    pub from_cache: bool,
}

/// A cached seed is also removed from its own cache before it's torn down.
#[derive(Serialize, JsonSchema)]
pub struct SeedTeardownParams<'a> {
    pub dataset: &'a DatasetRef,
    pub seed: &'a Seed,
    #[schemars(with = "HandleSchema")]
    pub handle: &'a Handle,
}

#[derive(Serialize, JsonSchema)]
pub struct CaseRunParams<'a> {
    pub dataset: &'a DatasetRef,
    pub case: &'a Case,
    /// Each seed's handle, by seed name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(with = "BTreeMap<String, HandleSchema>")]
    pub seeds: BTreeMap<&'a str, &'a Handle>,
    #[serde(skip_serializing_if = "no_object")]
    pub args: &'a Object,
    /// Tag the agent's run with this so judges can fetch its trace.
    pub conversation_id: &'a str,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct CaseRunResult {
    /// Saved for the judge phase, so it must be JSON.
    #[serde(default)]
    pub output: Option<Object>,
    /// The conversation ID the agent used, if it isn't the one eac sent.
    #[serde(default)]
    pub conversation_id: Option<String>,
    #[serde(default)]
    pub metrics: Option<Metrics>,
}

#[derive(Serialize, JsonSchema)]
pub struct CaseJudgeParams<'a> {
    pub dataset: &'a DatasetRef,
    /// With the runner's `output` and `conversation_id`.
    pub case: Case,
    /// Judges to use instead of the case's own, as in a comparison. Empty keeps
    /// the case's judges.
    #[serde(skip_serializing_if = "no_strings")]
    pub judges: &'a [String],
    /// Why the runner failed, in which case there's no output.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<&'a str>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(with = "BTreeMap<String, HandleSchema>")]
    pub seeds: BTreeMap<&'a str, &'a Handle>,
    /// --judge-args, by judge name.
    #[serde(skip_serializing_if = "no_object")]
    pub judge_args: &'a Object,
    /// The agent trace an earlier judge phase saved. Without one, the judges
    /// may fetch it by the case's conversation_id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<&'a Value>,
    /// The agent named in dataset.yml.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<&'a str>,
    /// When the runner started.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<DateTime<Utc>>,
}

/// What case.judge and online.judge return.
#[derive(Default, Deserialize, JsonSchema)]
pub struct CaseJudgeResult {
    #[serde(default, deserialize_with = "nullable")]
    pub scores: Vec<Score>,
    /// The agent trace a judge fetched, if eac didn't send one. eac saves it
    /// for later judge runs.
    #[serde(default)]
    pub trace: Value,
    /// The LLM usage recorded in the fetched trace. It replaces what the runner
    /// reported.
    #[serde(default)]
    pub trace_metrics: Option<Metrics>,
}

#[derive(Serialize, JsonSchema)]
pub struct OnlineExecuteParams<'a> {
    pub dataset: &'a DatasetRef,
    /// RFC 3339. Return runs from since up to, but not including, until.
    pub since: &'a str,
    pub until: &'a str,
    pub limit: usize,
    #[serde(skip_serializing_if = "no_object")]
    pub args: &'a Object,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct OnlineExecuteResult {
    /// One case per production run, each with its `output` and, if it has
    /// one, its `conversation_id`.
    #[serde(default, deserialize_with = "nullable")]
    pub cases: Vec<Case>,
}

#[derive(Serialize, JsonSchema)]
pub struct OnlineJudgeParams<'a> {
    pub dataset: &'a DatasetRef,
    /// A collected case, with its `output` and `conversation_id`.
    pub case: Case,
    /// The judges picked, by their YAML names.
    pub judges: &'a [String],
    /// --judge-args, by judge name.
    #[serde(skip_serializing_if = "no_object")]
    pub judge_args: &'a Object,
    /// As in case.judge. The case's conversation_id identifies the trace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<&'a Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<&'a str>,
}
