//! manifest.json: what a run discovered and selected, and where it came from.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::eac::{Shard, Source};
use crate::schema::{nullable, Case, DatasetRef, Object};

#[derive(Clone, Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct Manifest {
    #[serde(default)]
    pub id: String,
    pub created_at: DateTime<Utc>,
    /// Judges production records rather than running cases.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub online: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<Window>,
    /// Tells apart runs of the same dataset at the same commit.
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
    /// Where its code is, so a later phase imports what this one did.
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
    /// The online judges this run picked, or the judges scoring every offline
    /// case instead of its own (a comparison's), so a re-judge uses the same
    /// ones.
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Vec::is_empty"
    )]
    pub judges: Vec<String>,
    /// --judge-args, by judge name, so a re-judge uses the same ones.
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Object::is_empty"
    )]
    pub judge_args: Object,
    #[serde(default, deserialize_with = "nullable")]
    pub cases: Vec<Case>,
}
