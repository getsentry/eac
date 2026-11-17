//! The params and results of the methods an SDK worker answers.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::fields::{no_object, no_strings, nullable};
use super::types::{
    Case, Credential, DatasetRef, Handle, HandleSchema, Metrics, Mode, Object, Record, Score,
    Seed,
};

#[derive(Serialize, JsonSchema)]
pub struct DiscoverParams<'a> {
    pub dataset: &'a DatasetRef,
}

/// What only the dataset's code knows. Its dataset.yml says the rest.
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
    /// Online: the judges picked. Offline: judges that replace every case's
    /// own, as in a comparison. Empty keeps each case's judges.
    #[serde(skip_serializing_if = "no_strings")]
    pub judges: &'a [String],
    /// --judge-args, by judge name.
    #[serde(skip_serializing_if = "no_object")]
    pub judge_args: &'a Object,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct ArgsValidateResult {
    /// The args with defaults filled in. Absent keeps them as sent.
    #[serde(default)]
    pub args: Option<Object>,
    /// What the runner needs with these args.
    #[serde(default, deserialize_with = "nullable")]
    pub runner_credentials: Vec<Credential>,
    /// What each of the run's judges needs, by the name cases and --judge use.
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
    /// Environment variables the credential needs. eac gives them to every
    /// process it starts, and saves them for later commands once the
    /// credential checks out.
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

/// A cached seed is also removed from its own cache, before it's torn down.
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
    /// Handles by seed name.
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
    /// Must be JSON-serializable, since it's saved for the judge phase.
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
    /// Judges by name that replace the case's own, as in a comparison. Empty
    /// keeps the case's own.
    #[serde(skip_serializing_if = "no_strings")]
    pub judges: &'a [String],
    pub output: &'a Option<Object>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<&'a str>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(with = "BTreeMap<String, HandleSchema>")]
    pub seeds: BTreeMap<&'a str, &'a Handle>,
    /// --judge-args, by judge name.
    #[serde(skip_serializing_if = "no_object")]
    pub judge_args: &'a Object,
    /// The agent trace an earlier judge phase saved. Without one, the judges
    /// may fetch it by conversation_id.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<&'a Value>,
    /// The id the agent run was tagged with.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<&'a str>,
    /// The production agent, from dataset.yml.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<&'a str>,
    /// When the case ran.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<DateTime<Utc>>,
}

/// Also what online.judge returns.
#[derive(Default, Deserialize, JsonSchema)]
pub struct CaseJudgeResult {
    #[serde(default, deserialize_with = "nullable")]
    pub scores: Vec<Score>,
    /// The agent trace a judge fetched, if eac didn't send one. eac saves it,
    /// so judging again doesn't fetch it again.
    #[serde(default)]
    pub trace: Value,
    /// The LLM usage the fetched trace records. It replaces what the runner
    /// reported.
    #[serde(default)]
    pub trace_metrics: Option<Metrics>,
}

#[derive(Serialize, JsonSchema)]
pub struct OnlineFetchParams<'a> {
    pub dataset: &'a DatasetRef,
    /// RFC 3339. Only records in [since, until) are returned.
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
    /// As in case.judge. The record's conversation_id identifies its trace.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub trace: Option<&'a Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<&'a str>,
}
