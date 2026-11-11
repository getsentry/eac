//! The params and results of the methods a provider answers, for the
//! capability it declares.

use std::path::Path;

use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::fields::nullable;
use super::types::{Handle, HandleSchema, Metrics, Seed};
use crate::eac::{Manifest, RunResult, Summary};

/// Params for seed_cache.get, .put and .delete. Only .put sends a handle.
#[derive(Serialize, JsonSchema)]
pub struct SeedCacheParams<'a> {
    /// The dataset's name, from its dataset.yml.
    pub dataset: &'a str,
    pub seed: &'a Seed,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schemars(with = "Option<HandleSchema>")]
    pub handle: Option<&'a Handle>,
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct SeedCacheGetResult {
    #[serde(default)]
    #[schemars(with = "Option<HandleSchema>")]
    pub handle: Option<Handle>,
}

/// seed_cache.list takes no params.
#[derive(Serialize, JsonSchema)]
pub struct SeedCacheListParams {}

#[derive(Default, Deserialize, JsonSchema)]
pub struct SeedCacheListResult {
    /// Every seed the provider has saved.
    #[serde(default, deserialize_with = "nullable")]
    pub seeds: Vec<CachedSeed>,
}

/// A seed a seed cache provider has saved.
#[derive(Deserialize, JsonSchema)]
pub struct CachedSeed {
    /// The dataset's name, from its dataset.yml.
    pub dataset: String,
    pub seed: Seed,
    #[serde(default, deserialize_with = "nullable")]
    #[schemars(with = "HandleSchema")]
    pub handle: Handle,
}

#[derive(Serialize, JsonSchema)]
pub struct AgentTraceFetchParams<'a> {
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
pub struct AgentTraceFetchResult {
    /// null if the provider has no trace for the conversation.
    #[serde(default)]
    pub trace: Value,
    #[serde(default)]
    pub metrics: Option<Metrics>,
}

/// What a judged run's result upload providers receive.
#[derive(Serialize, JsonSchema)]
pub struct ResultUploadParams<'a> {
    pub run_id: &'a str,
    pub run_dir: &'a Path,
    pub manifest: &'a Manifest,
    pub summary: &'a Summary,
    pub results: &'a [RunResult],
}

#[derive(Default, Deserialize, JsonSchema)]
pub struct ResultUploadResult {
    /// Where the uploaded run can be seen, if anywhere.
    #[serde(default)]
    pub url: Option<String>,
}
