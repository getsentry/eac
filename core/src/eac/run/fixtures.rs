//! fixtures.json lists every fixture a run used. The fixture cache in
//! <artifacts>/fixture-cache.json outlives runs.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::dir::{read_json_or_default, write_json};
use crate::schema::{nullable, DatasetRef, Fixture, Object};

/// Keyed by fixture_id, so cases needing the same fixture share one entry.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Fixtures {
    #[serde(default, deserialize_with = "nullable")]
    pub fixtures: BTreeMap<String, FixtureEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FixtureEntry {
    pub fixture: Fixture,
    /// The worker that set it up.
    pub runtime: String,
    /// The dataset's name, from its dataset.yml.
    #[serde(default)]
    pub dataset: String,
    /// Where the fixture's code is, for tearing it down.
    pub code: DatasetRef,
    #[serde(default, deserialize_with = "nullable")]
    pub fixture_results: Object,
    /// Kept in the fixture cache instead of torn down with the run.
    #[serde(default)]
    pub cached: bool,
}

/// A fixture belongs to the runtime whose worker sets it up.
pub fn fixture_id(runtime: &str, fixture: &Fixture) -> String {
    format!("{runtime}:{}", fixture.key)
}

const FIXTURE_CACHE: &str = "fixture-cache.json";

pub fn read_fixture_cache(artifacts: &Path) -> Result<Fixtures> {
    read_json_or_default(&artifacts.join(FIXTURE_CACHE))
}

pub fn write_fixture_cache(artifacts: &Path, fixtures: &Fixtures) -> Result<()> {
    write_json(&artifacts.join(FIXTURE_CACHE), fixtures)
}
