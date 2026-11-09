// A run directory holds the files that connect the phases, so each phase can
// run as a separate command:
//
//	manifest.json             what was discovered and selected
//	seeds.json                seed id -> handle, for every seed the run used
//	outputs/<ds>/<case>.json  raw output, no scores
//	traces/<ds>/<case>.json   agent traces from the traces plugin
//	scores/<ds>/<case>.json   scores and status
//	results/<ds>.json         each dataset's results, for uploading
//	summary.json              totals
//
// Cached seeds outlive runs, in <artifacts>/seed-cache.json.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use chrono::{DateTime, Utc};
use schemars::JsonSchema;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{RunResult, Shard, Source};
use crate::schema::{is_empty, nullable, Case, Handle, Metrics, Object, Score, Seed};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Passed,
    Failed,
    Error,
}

impl Status {
    pub fn as_str(self) -> &'static str {
        match self {
            Status::Passed => "passed",
            Status::Failed => "failed",
            Status::Error => "error",
        }
    }
}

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
    pub path: String,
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
    /// The online judges this run picked, so a re-judge uses the same ones.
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

/// Keyed by seed_id, so cases needing the same fixture share one entry.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Seeds {
    #[serde(default, deserialize_with = "nullable")]
    pub seeds: BTreeMap<String, SeedEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SeedEntry {
    pub seed: Seed,
    /// The worker that set it up, unless seed.plugin did.
    pub runtime: String,
    /// The dataset's name in eac.yml, for the seed store.
    #[serde(default)]
    pub dataset: String,
    pub dataset_path: String,
    #[serde(default, deserialize_with = "nullable")]
    pub handle: Handle,
    /// Lives in the seed cache rather than being torn down with the run.
    #[serde(default)]
    pub cached: bool,
}

/// Plugin seeds are shared across runtimes; the rest belong to their worker.
pub fn seed_id(runtime: &str, seed: &Seed) -> String {
    match &seed.plugin {
        Some(plugin) => format!("plugin:{plugin}:{}", seed.key),
        None => format!("{runtime}:{}", seed.key),
    }
}

#[derive(Debug, Default, Serialize, Deserialize)]
pub struct Output {
    pub dataset: String,
    pub case: String,
    #[serde(default, skip_serializing_if = "is_empty")]
    pub input: Option<Object>,
    #[serde(default)]
    pub output: Option<Object>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "String::is_empty"
    )]
    pub error: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conversation_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metrics: Option<Metrics>,
    /// Absent for fetched production records.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<DateTime<Utc>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ended_at: Option<DateTime<Utc>>,
    #[serde(default)]
    pub duration_seconds: f64,
}

/// An agent trace, saved so a re-judge doesn't fetch it again.
#[derive(Debug, Serialize, Deserialize)]
pub struct TraceFile {
    pub conversation_id: String,
    pub trace: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metrics: Option<Metrics>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Scored {
    pub dataset: String,
    pub case: String,
    pub status: Status,
    #[serde(default, deserialize_with = "nullable")]
    pub scores: Vec<Score>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "String::is_empty"
    )]
    pub error: String,
    #[serde(default)]
    pub duration_seconds: f64,
}

#[derive(Debug, Default, Serialize, Deserialize, JsonSchema)]
pub struct Summary {
    pub run_id: String,
    pub total: usize,
    pub passed: usize,
    pub failed: usize,
    pub errors: usize,
    pub duration_seconds: f64,
    pub created_at: DateTime<Utc>,
    /// Online runs report each judge's mean instead of a verdict.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub online: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub judges: Vec<JudgeStat>,
    /// Every scored case, in judge order, for printing.
    #[serde(skip)]
    pub results: Vec<Scored>,
}

impl Summary {
    /// The mean of every non-null score.
    pub fn mean_score(&self) -> Option<f64> {
        let scores: Vec<f64> = self
            .results
            .iter()
            .flat_map(|r| &r.scores)
            .filter_map(|s| s.score)
            .collect();
        (!scores.is_empty()).then(|| scores.iter().sum::<f64>() / scores.len() as f64)
    }
}

#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct JudgeStat {
    pub name: String,
    pub mean: f64,
    pub count: usize,
}

pub fn aggregate(scored: &[Scored]) -> Vec<JudgeStat> {
    let mut stats: Vec<JudgeStat> = Vec::new();
    let mut index: HashMap<&str, usize> = HashMap::new();
    for s in scored {
        for sc in &s.scores {
            let Some(score) = sc.score else { continue };
            let i = *index.entry(&sc.name).or_insert_with(|| {
                stats.push(JudgeStat {
                    name: sc.name.clone(),
                    mean: 0.0,
                    count: 0,
                });
                stats.len() - 1
            });
            stats[i].mean += score;
            stats[i].count += 1;
        }
    }
    for stat in &mut stats {
        stat.mean /= stat.count as f64;
    }
    stats
}

/// An error always wins, otherwise there must be at least one non-null score
/// and all of them must be 1.0.
pub fn status_for(scores: &[Score], exec_err: &str) -> Status {
    if !exec_err.is_empty() {
        return Status::Error;
    }
    let mut scored = 0;
    for score in scores.iter().filter_map(|s| s.score) {
        scored += 1;
        if score != 1.0 {
            return Status::Failed;
        }
    }
    if scored == 0 {
        return Status::Failed;
    }
    Status::Passed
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

    /// Resolves an existing run; id may be "latest".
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
                    "no runs yet in {}: run 'eac offline seed' or 'eac offline execute' first",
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
                "run {} hasn't been judged: run 'eac offline judge' first",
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

fn write_json(path: &Path, value: &impl Serialize) -> Result<()> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
    }
    let mut raw = serde_json::to_vec_pretty(value)?;
    raw.push(b'\n');
    fs::write(path, raw).with_context(|| format!("writing {}", path.display()))
}

fn read_json<T: DeserializeOwned>(path: &Path) -> Result<T> {
    let raw = fs::read(path).with_context(|| path.display().to_string())?;
    serde_json::from_slice(&raw).with_context(|| path.display().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn score(value: Option<f64>) -> Score {
        Score {
            name: "j".into(),
            score: value,
            ..Default::default()
        }
    }

    #[test]
    fn status() {
        assert_eq!(status_for(&[score(Some(1.0))], ""), Status::Passed);
        assert_eq!(
            status_for(&[score(Some(1.0)), score(None)], ""),
            Status::Passed
        );
        assert_eq!(status_for(&[score(Some(0.5))], ""), Status::Failed);
        assert_eq!(status_for(&[score(None)], ""), Status::Failed);
        assert_eq!(status_for(&[], ""), Status::Failed);
        assert_eq!(status_for(&[score(Some(1.0))], "boom"), Status::Error);
    }

    #[test]
    fn aggregates_means_skipping_nulls() {
        let scored = |values: &[Option<f64>]| Scored {
            dataset: "d".into(),
            case: "c".into(),
            status: Status::Passed,
            scores: values.iter().map(|v| score(*v)).collect(),
            error: String::new(),
            duration_seconds: 0.0,
        };
        let stats = aggregate(&[scored(&[Some(1.0)]), scored(&[Some(0.0), None])]);
        assert_eq!(stats.len(), 1);
        assert_eq!(stats[0].mean, 0.5);
        assert_eq!(stats[0].count, 2);
    }
}
