//! A run's directory, <artifacts>/runs/<id>, and the files in it.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use serde::de::DeserializeOwned;
use serde::Serialize;

use super::cases::Output;
use super::fixtures::Fixtures;
use super::manifest::Manifest;
use super::results::RunResult;

pub struct Run {
    pub id: String,
    pub dir: PathBuf,
}

/// The run id that opens the most recent run.
pub const LATEST: &str = "latest";

impl Run {
    pub fn create(artifacts: &Path) -> Result<Run> {
        let id = Utc::now().format("%Y%m%d-%H%M%S").to_string();
        let runs = artifacts.join("runs");
        let mut dir = runs.join(&id);
        // Same-second runs would collide.
        let mut i = 1;
        while dir.exists() {
            dir = runs.join(format!("{id}-{i}"));
            i += 1;
        }
        fs::create_dir_all(&dir).with_context(|| format!("creating {}", dir.display()))?;
        let id = dir.file_name().expect("run dir has a name").to_string_lossy().into_owned();
        Ok(Run { id, dir })
    }

    /// Opens an existing run. An id of "latest" or "" opens the most recent.
    pub fn open(artifacts: &Path, id: &str) -> Result<Run> {
        let root = artifacts.join("runs");
        let id = if id.is_empty() || id == LATEST {
            let entries = fs::read_dir(&root).into_iter().flatten().flatten();
            let dirs = entries.filter(|e| e.file_type().is_ok_and(|t| t.is_dir()));
            // Ids are timestamps, so the last in order is the latest.
            let latest = dirs.map(|e| e.file_name().to_string_lossy().into_owned()).max();
            latest.ok_or_else(|| {
                anyhow!(
                    "no runs yet in {}: start one with 'eac offline run' or 'eac online run'",
                    root.display()
                )
            })?
        } else {
            id.to_string()
        };
        let dir = root.join(&id);
        if !dir.exists() {
            bail!("no such run {id:?} in {}", root.display());
        }
        Ok(Run { id, dir })
    }

    /// What the setup phase saved: each fixture's results.
    pub fn fixtures_file(&self) -> PathBuf {
        self.dir.join("fixtures.json")
    }

    /// What the execute phase saved: outputs/<dataset>/<case>.json.
    pub fn outputs_dir(&self) -> PathBuf {
        self.dir.join("outputs")
    }

    /// What the judge phase saved for a dataset: its cases and their scores.
    pub fn results_file(&self, dataset: &str) -> PathBuf {
        self.dir.join("results").join(format!("{dataset}.json"))
    }

    /// <kind>/<dataset>/<case>.json, e.g. outputs/chat/greets.json.
    fn case_path(&self, kind: &str, dataset: &str, case: &str) -> PathBuf {
        self.dir.join(kind).join(dataset).join(format!("{case}.json"))
    }

    pub fn write_manifest(&self, m: &Manifest) -> Result<()> {
        write_json(&self.dir.join("manifest.json"), m)
    }

    pub fn write_fixtures(&self, s: &Fixtures) -> Result<()> {
        write_json(&self.fixtures_file(), s)
    }

    pub fn write_output(&self, o: &Output) -> Result<()> {
        write_json(&self.case_path("outputs", &o.dataset, &o.case), o)
    }

    pub fn write_results(&self, results: &RunResult) -> Result<()> {
        write_json(&self.results_file(&results.dataset_name), results)
    }

    pub fn read_manifest(&self) -> Result<Manifest> {
        read_json(&self.dir.join("manifest.json"))
            .with_context(|| format!("run {} has no manifest", self.id))
    }

    /// Returns no fixtures if the run never set any up.
    pub fn read_fixtures(&self) -> Result<Fixtures> {
        read_json_or_default(&self.fixtures_file())
    }

    pub fn read_output(&self, dataset: &str, case: &str) -> Result<Output> {
        read_json(&self.case_path("outputs", dataset, case))
    }
}

pub(super) fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let mut raw = serde_json::to_vec_pretty(value)?;
    raw.push(b'\n');
    fs::write(path, raw).with_context(|| format!("writing {}", path.display()))
}

pub(super) fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let raw = fs::read(path).with_context(|| path.display().to_string())?;
    serde_json::from_slice(&raw).with_context(|| path.display().to_string())
}

/// Like read_json, but a missing file reads as the default.
pub(super) fn read_json_or_default<T: DeserializeOwned + Default>(path: &Path) -> Result<T> {
    if !path.exists() {
        return Ok(T::default());
    }
    read_json(path)
}
