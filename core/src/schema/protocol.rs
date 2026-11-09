//! The worker protocol, v1. SDK workers and plugins speak it; PROTOCOL.md
//! describes each method.

use std::collections::BTreeMap;
use std::path::Path;

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Map, Value};

use crate::eval::{Manifest, RunResult, Summary};

/// Workers and plugins must report exactly this in their ready line.
pub const VERSION: i64 = 1;

pub type Object = Map<String, Value>;

/// What a plugin can declare in its ready line.
pub mod capability {
    use schemars::{json_schema, Schema, SchemaGenerator};

    pub const SEEDS: &str = "seeds";
    pub const SEED_STORE: &str = "seed_store";
    pub const TRACES: &str = "traces";
    pub const UPLOAD: &str = "upload";

    /// Lists the capabilities, so generated types can check a ready line.
    pub fn schema(_: &mut SchemaGenerator) -> Schema {
        json_schema!({
            "type": "array",
            "items": {"enum": [SEEDS, SEED_STORE, TRACES, UPLOAD]}
        })
    }
}

/// Reads null as the default value.
pub fn nullable<'de, D, T>(d: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(d)?.unwrap_or_default())
}

/// Leaves out a missing or empty object.
pub fn is_empty(o: &Option<Object>) -> bool {
    o.as_ref().is_none_or(Map::is_empty)
}

fn is_true(b: &bool) -> bool {
    *b
}

fn yes() -> bool {
    true
}

fn no_object(o: &&Object) -> bool {
    o.is_empty()
}

fn no_strings(v: &&[String]) -> bool {
    v.is_empty()
}

#[derive(Serialize, JsonSchema)]
#[schemars(rename = "Request", bound = "")]
pub struct Request<'a, P> {
    pub id: u64,
    pub method: &'a str,
    #[schemars(with = "Object")]
    pub params: P,
}

#[derive(Deserialize, JsonSchema)]
pub struct Response {
    pub id: u64,
    #[serde(default)]
    pub result: Value,
    #[serde(default)]
    pub error: Option<Error>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct Error {
    pub message: String,
    #[serde(default, deserialize_with = "nullable")]
    pub traceback: String,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.traceback.is_empty() {
            f.write_str(&self.message)
        } else {
            write!(f, "{}\n{}", self.message, self.traceback)
        }
    }
}

impl std::error::Error for Error {}

/// The first line a worker or plugin sends.
#[derive(Deserialize, JsonSchema)]
pub struct Ready {
    #[schemars(extend("const" = VERSION))]
    pub protocol: i64,
    /// What a plugin provides; see `capability`. Workers leave it empty.
    #[serde(default, deserialize_with = "nullable")]
    #[schemars(schema_with = "capability::schema")]
    pub capabilities: Vec<String>,
}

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

/// A fixture. `key` is a content hash: seeds sharing one are set up once and
/// shared.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Seed {
    pub name: String,
    pub key: String,
    /// Cached seeds are reused across runs while their key matches. Uncached
    /// ones are torn down after the run, e.g. because the agent mutates them.
    #[serde(default = "yes", skip_serializing_if = "is_true")]
    pub cache: bool,
    /// Set up by this plugin instead of the dataset's worker.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub plugin: Option<String>,
    /// For a plugin seed: what to set up.
    #[serde(default, skip_serializing_if = "is_empty")]
    pub params: Option<Object>,
}

/// What a seed's setup returned. Must be JSON-serializable: written to
/// seeds.json, read back by a later phase.
pub type Handle = Object;

// An alias can't derive JsonSchema, so fields holding a Handle take their
// schema from this, which keeps the name in the generated types.
/// What a seed's setup returned. Must be JSON-serializable: written to
/// seeds.json, read back by a later phase.
#[derive(JsonSchema)]
#[schemars(rename = "Handle")]
struct HandleSchema(#[allow(dead_code)] Object);

/// One thing the system already did, observed in production.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Record {
    pub id: String,
    /// The production run's agent trace, for the traces plugin.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(default, skip_serializing_if = "is_empty")]
    pub input: Option<Object>,
    #[serde(default, skip_serializing_if = "is_empty")]
    pub output: Option<Object>,
}

/// 0..1. null is a diagnostic and does not gate the verdict.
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

/// Runs a dataset's cases once per arm, each with different args.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Comparison {
    pub name: String,
    /// Limits the comparison to the cases in this split.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub arms: Vec<Arm>,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Arm {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Map::is_empty"
    )]
    pub args: Object,
}

/// How CI splits a full run: ceil(cases / cases_per_shard) shards, at least
/// one and at most max_shards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(default)]
pub struct Sharding {
    pub cases_per_shard: usize,
    pub max_shards: usize,
}

impl Default for Sharding {
    fn default() -> Self {
        Sharding {
            cases_per_shard: 20,
            max_shards: 8,
        }
    }
}

impl Sharding {
    pub fn shard_count(&self, cases: usize) -> usize {
        cases
            .div_ceil(self.cases_per_shard.max(1))
            .clamp(1, self.max_shards.max(1))
    }
}

#[derive(Serialize, JsonSchema)]
pub struct DiscoverParams<'a> {
    /// Dataset file, relative to the worker cwd.
    pub path: &'a str,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct DiscoverResult {
    pub name: String,
    /// The production agent the dataset exercises, for trace attribution.
    #[serde(default)]
    pub agent: Option<String>,
    /// Absent if the dataset has no offline runner.
    #[serde(default)]
    pub offline: Option<OfflineInfo>,
    /// Absent if the dataset has no online runner.
    #[serde(default)]
    pub online: Option<OnlineInfo>,
    /// JSON Schema of each judge's --judge-args, by judge name, for the
    /// judges that take any.
    #[serde(default, deserialize_with = "nullable")]
    pub judge_args_schemas: BTreeMap<String, Value>,
}

#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
pub struct OfflineInfo {
    #[serde(default, deserialize_with = "nullable")]
    pub cases: Vec<Case>,
    #[serde(default, deserialize_with = "nullable")]
    pub comparisons: Vec<Comparison>,
    #[serde(default, deserialize_with = "nullable")]
    pub sharding: Sharding,
    /// JSON Schema of the runner's --args.
    #[serde(default)]
    pub args_schema: Option<Value>,
}

#[derive(Clone, Debug, Default, Deserialize, JsonSchema)]
pub struct OnlineInfo {
    /// Judges `eac online judge --judge` can pick from.
    #[serde(default, deserialize_with = "nullable")]
    pub judges: Vec<String>,
    #[serde(default)]
    pub args_schema: Option<Value>,
}

#[derive(Clone, Copy, Serialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Offline,
    Online,
}

#[derive(Serialize, JsonSchema)]
pub struct ArgsValidateParams<'a> {
    pub dataset: &'a str,
    pub mode: Mode,
    pub args: &'a Object,
    /// The online judges picked; offline runs use the cases' judges.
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
    pub dataset: &'a str,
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
    pub dataset: &'a str,
    pub seed: &'a Seed,
    #[schemars(with = "HandleSchema")]
    pub handle: &'a Handle,
}

/// For seed_store.get, .put (with a handle) and .delete.
#[derive(Serialize, JsonSchema)]
pub struct SeedStoreParams<'a> {
    /// The dataset's name in eac.yml.
    pub dataset: &'a str,
    pub seed: &'a Seed,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<HandleSchema>")]
    pub handle: Option<&'a Handle>,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct SeedStoreGetResult {
    #[serde(default)]
    #[schemars(with = "Option<HandleSchema>")]
    pub handle: Option<Handle>,
}

/// seed_store.list takes no params.
#[derive(Serialize, JsonSchema)]
pub struct SeedStoreListParams {}

#[derive(Default, Deserialize, JsonSchema)]
pub struct SeedStoreListResult {
    /// Every seed in the store.
    #[serde(default, deserialize_with = "nullable")]
    pub seeds: Vec<StoredSeed>,
}

/// A seed in the seed store.
#[derive(Deserialize, JsonSchema)]
pub struct StoredSeed {
    /// The dataset's name in eac.yml.
    pub dataset: String,
    pub seed: Seed,
    #[serde(default, deserialize_with = "nullable")]
    #[schemars(with = "HandleSchema")]
    pub handle: Handle,
}

#[derive(Serialize, JsonSchema)]
pub struct CaseExecuteParams<'a> {
    pub dataset: &'a str,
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
    pub dataset: &'a str,
    pub case: &'a Case,
    pub output: &'a Option<Object>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<&'a str>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    #[schemars(with = "BTreeMap<String, HandleSchema>")]
    pub seeds: BTreeMap<&'a str, &'a Handle>,
    /// The agent trace from the traces plugin.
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
    pub dataset: &'a str,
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
    pub dataset: &'a str,
    pub record: Record,
    pub judges: &'a [String],
    /// --judge-args, by judge name.
    #[serde(skip_serializing_if = "no_object")]
    pub judge_args: &'a Object,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conversation: Option<&'a Value>,
}

#[derive(Serialize, JsonSchema)]
pub struct TraceFetchParams<'a> {
    pub conversation_id: &'a str,
    pub dataset: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub agent: Option<&'a str>,
    pub case: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_at: Option<DateTime<Utc>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<DateTime<Utc>>,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct TraceFetchResult {
    /// null if the plugin has no trace for the conversation.
    #[serde(default)]
    pub trace: Value,
    #[serde(default)]
    pub metrics: Option<Metrics>,
}

/// What a judged run's upload plugins receive.
#[derive(Serialize, JsonSchema)]
pub struct UploadParams<'a> {
    pub run_id: &'a str,
    pub run_dir: &'a Path,
    pub manifest: &'a Manifest,
    pub summary: &'a Summary,
    pub results: &'a [RunResult],
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct UploadResult {
    /// Where the uploaded run can be seen, if anywhere.
    #[serde(default)]
    pub url: Option<String>,
}
