//! The params and results of the methods an SDK worker answers.

use std::collections::BTreeMap;

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::atif::AtifTrajectoriesDocument;
use super::fields::{no_object, no_strings, nullable};
use super::types::{Case, Credential, DatasetRef, Fixture, Mode, Object, Phase, Score, Window};

#[derive(Serialize, JsonSchema)]
pub struct DiscoverParams<'a> {
    pub dataset: &'a DatasetRef,
}

/// What eac learns by importing the dataset's code.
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
    /// Online: the judges picked with --judge. Offline: judges that replace
    /// every case's. Empty keeps each case's judges.
    #[serde(skip_serializing_if = "no_strings")]
    pub judges: &'a [String],
    /// --judge-args, by judge name.
    #[serde(skip_serializing_if = "no_object")]
    pub judge_args: &'a Object,
}

#[derive(Serialize, JsonSchema)]
pub struct CredentialsCheckParams<'a> {
    pub dataset: &'a DatasetRef,
    /// The phases about to run. Setup needs the fixtures' credentials, execute
    /// the runner's and judge the judges'.
    pub phases: &'a [Phase],
    /// The run's cases. Only their fixtures and judges count. Offline only.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cases: Vec<&'a str>,
    /// Judges that replace the cases' own, as in args.validate.
    #[serde(skip_serializing_if = "no_strings")]
    pub judges: &'a [String],
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct CredentialsCheckResult {
    /// Each credential the phases need, once, with whether it works.
    #[serde(default, deserialize_with = "nullable")]
    pub credentials: Vec<Credential>,
}

#[derive(Serialize, JsonSchema)]
pub struct CredentialsLoginParams<'a> {
    /// The dataset that reported the credential.
    pub dataset: &'a DatasetRef,
    pub id: &'a str,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct CredentialsLoginResult {
    /// Environment variables the credential sets. eac saves them for later
    /// commands.
    #[serde(default, deserialize_with = "nullable")]
    pub env: BTreeMap<String, String>,
}

#[derive(Serialize, JsonSchema)]
pub struct FixtureSetupParams<'a> {
    pub dataset: &'a DatasetRef,
    pub fixture: &'a Fixture,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct FixtureSetupResult {
    /// What the fixture's setup returned. Saved for later phases, so it must be
    /// JSON.
    #[serde(default, deserialize_with = "nullable")]
    pub fixture_results: Object,
    /// The fixture's own cache had it, so nothing was set up.
    #[serde(default)]
    pub from_cache: bool,
}

#[derive(Serialize, JsonSchema)]
pub struct FixtureTeardownParams<'a> {
    pub dataset: &'a DatasetRef,
    pub fixture: &'a Fixture,
    /// What fixture.setup returned.
    pub fixture_results: &'a Object,
}

#[derive(Serialize, JsonSchema)]
pub struct CaseRunParams<'a> {
    pub dataset: &'a DatasetRef,
    pub case: &'a Case,
    /// Each fixture's results, by fixture name.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub fixture_results: BTreeMap<&'a str, &'a Object>,
    #[serde(skip_serializing_if = "no_object")]
    pub args: &'a Object,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct CaseRunResult {
    /// Saved for the judge phase, so it must be JSON.
    #[serde(default)]
    pub run_results: Option<Object>,
    /// The agent's run. Judges read it, and the case's LLM usage comes from it.
    #[schemars(with = "AtifTrajectoriesDocument")]
    pub atif: Value,
}

#[derive(Serialize, JsonSchema)]
pub struct CaseJudgeParams<'a> {
    pub dataset: &'a DatasetRef,
    pub case: Case,
    /// Judges to use instead of the case's own, from --judge online or a
    /// comparison. Empty uses the case's judges.
    #[serde(skip_serializing_if = "no_strings")]
    pub judges: &'a [String],
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub fixture_results: BTreeMap<&'a str, &'a Object>,
    /// --judge-args, by judge name.
    #[serde(skip_serializing_if = "no_object")]
    pub judge_args: &'a Object,
    #[schemars(with = "AtifTrajectoriesDocument")]
    pub atif: &'a Value,
}

/// What case.judge returns.
#[derive(Default, Deserialize, JsonSchema)]
pub struct CaseJudgeResult {
    #[serde(default, deserialize_with = "nullable")]
    pub judge_results: Vec<Score>,
}

#[derive(Serialize, JsonSchema)]
pub struct OnlineExecuteParams<'a> {
    pub dataset: &'a DatasetRef,
    pub window: &'a Window,
    #[serde(skip_serializing_if = "no_object")]
    pub args: &'a Object,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct OnlineExecuteResult {
    #[serde(default, deserialize_with = "nullable")]
    pub cases: Vec<CollectedCase>,
}

/// A production run: a case with its `run_results` and `conversation_id`,
/// and its ATIF document.
#[derive(Deserialize, JsonSchema)]
pub struct CollectedCase {
    #[serde(flatten)]
    pub case: Case,
    #[schemars(with = "AtifTrajectoriesDocument")]
    pub atif: Value,
}
