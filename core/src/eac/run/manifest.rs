//! manifest.json: what a run discovered and selected, and where it came from.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::eac::{Shard, Source};
use crate::schema::{nullable, Case, Credential, DatasetRef, Object};

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct Manifest {
    #[serde(default)]
    pub id: String,
    pub created_at: DateTime<Utc>,
    /// Judges production records instead of running cases.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub online: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<Window>,
    /// Distinguishes runs of the same dataset at the same commit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub variant: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub comparison: Option<ArmRef>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shard: Option<Shard>,
    /// From --meta, passed through to results and uploads.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub metadata: BTreeMap<String, String>,
    #[serde(default)]
    pub source: Source,
    #[serde(default, deserialize_with = "nullable")]
    pub datasets: Vec<Dataset>,
}

/// The production records an online run fetched.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Window {
    pub since: String,
    pub until: String,
    pub limit: usize,
}

/// Which comparison arm a run is.
#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct ArmRef {
    pub comparison: String,
    pub arm: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, JsonSchema)]
pub struct Dataset {
    /// Where the dataset's code is, so later phases import the same code.
    pub code: DatasetRef,
    pub runtime: String,
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub agent: Option<String>,
    /// Validated --args, with the runner's defaults filled in.
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Object::is_empty"
    )]
    pub args: Object,
    /// The online judges this run picked, or a comparison's judges, which
    /// replace each offline case's own. Kept so a re-judge uses the same ones.
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub judges: Vec<String>,
    /// --judge-args by judge name, kept so a re-judge uses the same ones.
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Object::is_empty"
    )]
    pub judge_args: Object,
    /// What the runner needs with these args, checked before collecting.
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub runner_credentials: Vec<Credential>,
    /// What each judge needs, by judge name, checked before judging.
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "BTreeMap::is_empty"
    )]
    pub judge_credentials: BTreeMap<String, Vec<Credential>>,
    #[serde(default, deserialize_with = "nullable")]
    pub cases: Vec<Case>,
}
