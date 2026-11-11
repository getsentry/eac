//! seeds.json, every seed a run used, and the seed cache that outlives runs
//! in <artifacts>/seed-cache.json.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::dir::{read_json, write_json};
use crate::schema::{nullable, DatasetRef, Handle, Seed};

/// Keyed by seed_id, so cases needing the same fixture share one entry.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Seeds {
    #[serde(default, deserialize_with = "nullable")]
    pub seeds: BTreeMap<String, SeedEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SeedEntry {
    pub seed: Seed,
    /// The worker that set it up.
    pub runtime: String,
    /// The dataset's name in eac.yml, for the seed cache providers.
    #[serde(default)]
    pub dataset: String,
    /// Where the seed's code is, for tearing it down.
    pub code: DatasetRef,
    #[serde(default, deserialize_with = "nullable")]
    pub handle: Handle,
    /// Lives in the seed cache rather than being torn down with the run.
    #[serde(default)]
    pub cached: bool,
}

/// A seed belongs to the runtime whose worker sets it up.
pub fn seed_id(runtime: &str, seed: &Seed) -> String {
    format!("{runtime}:{}", seed.key)
}

const SEED_CACHE: &str = "seed-cache.json";

pub fn read_seed_cache(artifacts: &Path) -> Result<Seeds> {
    let path = artifacts.join(SEED_CACHE);
    if !path.exists() {
        return Ok(Seeds::default());
    }
    read_json(&path)
}

pub fn write_seed_cache(artifacts: &Path, seeds: &Seeds) -> Result<()> {
    write_json(&artifacts.join(SEED_CACHE), seeds)
}
