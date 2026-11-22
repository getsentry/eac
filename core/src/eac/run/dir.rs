//! A run's directory, <artifacts>/runs/<id>, and the files in it.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use chrono::Utc;
use serde::de::DeserializeOwned;
use serde::Serialize;

use super::cases::{Output, Scored, TraceFile};
use super::manifest::Manifest;
use super::results::RunResult;
use super::seeds::Seeds;
use super::summary::Summary;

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

    /// What the seed phase saved: each seed's handle.
    pub fn seeds_file(&self) -> PathBuf {
        self.dir.join("seeds.json")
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

    pub fn write_seeds(&self, s: &Seeds) -> Result<()> {
        write_json(&self.seeds_file(), s)
    }

    pub fn write_summary(&self, s: &Summary) -> Result<()> {
        write_json(&self.dir.join("summary.json"), s)
    }

    pub fn write_output(&self, o: &Output) -> Result<()> {
        write_json(&self.case_path("outputs", &o.dataset, &o.case), o)
    }

    pub fn write_trace(&self, dataset: &str, case: &str, t: &TraceFile) -> Result<()> {
        write_json(&self.case_path("traces", dataset, case), t)
    }

    pub fn write_scored(&self, s: &Scored) -> Result<()> {
        write_json(&self.case_path("scores", &s.dataset, &s.case), s)
    }

    pub fn write_results(&self, results: &[RunResult]) -> Result<()> {
        for r in results {
            write_json(&self.results_file(&r.dataset_name), r)?;
        }
        Ok(())
    }

    pub fn read_manifest(&self) -> Result<Manifest> {
        read_json(&self.dir.join("manifest.json"))
            .with_context(|| format!("run {} has no manifest", self.id))
    }

    /// Returns no seeds if the run was never seeded.
    pub fn read_seeds(&self) -> Result<Seeds> {
        read_json_or_default(&self.seeds_file())
    }

    pub fn read_output(&self, dataset: &str, case: &str) -> Result<Output> {
        read_json(&self.case_path("outputs", dataset, case))
    }

    /// None if the trace was never fetched.
    pub fn read_trace(&self, dataset: &str, case: &str) -> Option<TraceFile> {
        read_json(&self.case_path("traces", dataset, case)).ok()
    }

    pub fn read_scores(&self) -> Result<Vec<Scored>> {
        let mut out = read_all::<Scored>(&self.dir.join("scores"))?;
        out.sort_by(|a, b| (&a.dataset, &a.case).cmp(&(&b.dataset, &b.case)));
        Ok(out)
    }
}

/// Reads every .json file under dir, which may not exist.
fn read_all<T: DeserializeOwned>(dir: &Path) -> Result<Vec<T>> {
    let mut paths = Vec::new();
    find_json(dir, &mut paths);
    paths.iter().map(|p| read_json(p)).collect()
}

fn find_json(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            find_json(&path, out);
        } else if path.extension().is_some_and(|ext| ext == "json") {
            out.push(path);
        }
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
