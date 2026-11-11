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
        let id = dir
            .file_name()
            .expect("run dir has a name")
            .to_string_lossy()
            .into_owned();
        Ok(Run { id, dir })
    }

    /// Opens an existing run. An id of "latest" or "" opens the most recent.
    pub fn open(artifacts: &Path, id: &str) -> Result<Run> {
        let root = artifacts.join("runs");
        let id = if id.is_empty() || id == LATEST {
            let mut ids: Vec<String> = fs::read_dir(&root)
                .into_iter()
                .flatten()
                .flatten()
                .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect();
            // Ids are timestamps, so the last in order is the latest.
            ids.sort();
            ids.pop().ok_or_else(|| {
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

    fn path(&self, parts: &[&str]) -> PathBuf {
        parts.iter().fold(self.dir.clone(), |p, part| p.join(part))
    }

    fn case_path(&self, kind: &str, dataset: &str, case: &str) -> PathBuf {
        self.path(&[kind, dataset, &format!("{case}.json")])
    }

    pub fn write_manifest(&self, m: &Manifest) -> Result<()> {
        write_json(&self.path(&["manifest.json"]), m)
    }

    pub fn write_seeds(&self, s: &Seeds) -> Result<()> {
        write_json(&self.path(&["seeds.json"]), s)
    }

    pub fn write_summary(&self, s: &Summary) -> Result<()> {
        write_json(&self.path(&["summary.json"]), s)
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
            write_json(
                &self.path(&["results", &format!("{}.json", r.dataset_name)]),
                r,
            )?;
        }
        Ok(())
    }

    pub fn read_manifest(&self) -> Result<Manifest> {
        read_json(&self.path(&["manifest.json"]))
            .with_context(|| format!("run {} has no manifest", self.id))
    }

    /// Returns no seeds if the run was never seeded.
    pub fn read_seeds(&self) -> Result<Seeds> {
        let path = self.path(&["seeds.json"]);
        if !path.exists() {
            return Ok(Seeds::default());
        }
        read_json(&path)
    }

    pub fn read_summary(&self) -> Result<Summary> {
        read_json(&self.path(&["summary.json"])).with_context(|| {
            format!(
                "run {} hasn't been judged: judge it with 'eac offline judge' or 'eac online judge'",
                self.id
            )
        })
    }

    pub fn read_output(&self, dataset: &str, case: &str) -> Result<Output> {
        read_json(&self.case_path("outputs", dataset, case))
    }

    /// None if the trace was never fetched.
    pub fn read_trace(&self, dataset: &str, case: &str) -> Option<TraceFile> {
        read_json(&self.case_path("traces", dataset, case)).ok()
    }

    pub fn read_scores(&self) -> Result<Vec<Scored>> {
        let mut out = read_all::<Scored>(&self.path(&["scores"]))?;
        out.sort_by(|a, b| (&a.dataset, &a.case).cmp(&(&b.dataset, &b.case)));
        Ok(out)
    }

    pub fn read_results(&self) -> Result<Vec<RunResult>> {
        let mut out = read_all::<RunResult>(&self.path(&["results"]))?;
        out.sort_by(|a, b| a.dataset_name.cmp(&b.dataset_name));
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
