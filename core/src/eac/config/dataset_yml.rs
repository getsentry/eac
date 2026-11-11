//! Finding and checking dataset.yml files.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use super::paths::resolve_ref;
use super::provider::{Provider, ProviderFile, ProviderKind};
use super::runtime::{check_runtime, entry_runtime};
use super::loader::{read_yaml, Loader};
use super::project::DATASET_FILE;
use crate::schema::{nullable, DatasetRef, JudgeRef, Mode, Object};

/// Never searched for dataset files. Hidden directories are skipped too.
const SKIP_DIRS: &[&str] = &[
    "node_modules",
    "__pycache__",
    "site-packages",
    "venv",
    "target",
    "dist",
    "build",
];

/// A dataset.yml's `offline` section, plus the file's top-level fields.
#[derive(Clone, Debug)]
pub struct OfflineDataset {
    pub name: String,
    /// The dataset.yml, relative to root.
    pub file: String,
    /// The production agent it exercises, for trace attribution.
    pub agent: Option<String>,
    /// The SDK worker that runs it, one of RUNTIMES.
    pub runtime: String,
    /// The OfflineRunner reference, module:attr or ./file.py:attr relative
    /// to root.
    pub runner: String,
    /// The sequence of Cases, as a reference.
    pub cases: String,
    pub shard_config: Sharding,
    /// How many cases run at once, each on its own worker.
    pub concurrency: usize,
    pub comparisons: Vec<Comparison>,
    /// When set, replaces eac.yml's offline providers of that kind. An empty
    /// list turns the kind off.
    pub seed_cache_provider: Option<Vec<Provider>>,
    pub agent_trace_provider: Option<Vec<Provider>>,
    pub result_upload_provider: Option<Vec<Provider>>,
}

/// A dataset.yml's `online` section.
#[derive(Clone, Debug)]
pub struct OnlineDataset {
    pub name: String,
    pub file: String,
    pub agent: Option<String>,
    pub runtime: String,
    /// The OnlineRunner, as a reference.
    pub runner: String,
    /// What `--judge` picks from. The dataset's own judges come first, then
    /// eac.yml's online.judges that none of them shadow by name.
    pub judges: Vec<JudgeRef>,
    /// How many records are judged at once, each on its own worker.
    pub concurrency: usize,
    /// When set, replaces eac.yml's online providers of that kind. An empty
    /// list turns the kind off.
    pub agent_trace_provider: Option<Vec<Provider>>,
    pub result_upload_provider: Option<Vec<Provider>>,
}

impl OfflineDataset {
    /// Its dataset.yml's providers of kind, if it replaces eac.yml's.
    pub fn providers(&self, kind: ProviderKind) -> Option<&[Provider]> {
        match kind {
            ProviderKind::SeedCache => self.seed_cache_provider.as_deref(),
            ProviderKind::AgentTrace => self.agent_trace_provider.as_deref(),
            ProviderKind::ResultUpload => self.result_upload_provider.as_deref(),
        }
    }

    /// What workers import the dataset from.
    pub fn code(&self) -> DatasetRef {
        DatasetRef {
            name: self.name.clone(),
            mode: Mode::Offline,
            runner: self.runner.clone(),
            cases: Some(self.cases.clone()),
            judges: vec![],
        }
    }
}

impl OnlineDataset {
    /// Its dataset.yml's providers of kind, if it replaces eac.yml's. Online
    /// runs have no seeds, so no seed cache.
    pub fn providers(&self, kind: ProviderKind) -> Option<&[Provider]> {
        match kind {
            ProviderKind::SeedCache => None,
            ProviderKind::AgentTrace => self.agent_trace_provider.as_deref(),
            ProviderKind::ResultUpload => self.result_upload_provider.as_deref(),
        }
    }

    pub fn code(&self) -> DatasetRef {
        DatasetRef {
            name: self.name.clone(),
            mode: Mode::Online,
            runner: self.runner.clone(),
            cases: None,
            judges: self.judges.clone(),
        }
    }
}

/// Runs a dataset's cases once per arm, each with different args.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Comparison {
    pub name: String,
    /// Limits the comparison to the cases in this split.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub split: Option<String>,
    /// Judge names that replace each case's own judges in every arm. Empty
    /// keeps the cases' judges.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub judges: Vec<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub arms: Vec<Arm>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Arm {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sha: Option<String>,
    #[serde(
        default,
        deserialize_with = "nullable",
        skip_serializing_if = "Object::is_empty"
    )]
    pub args: Object,
}

/// How CI splits a full run: ceil(cases / cases_per_shard) shards, at least
/// one and at most max_shards.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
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

/// A dataset.yml as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DatasetFile {
    name: String,
    #[serde(default)]
    agent: Option<String>,
    runtime: String,
    #[serde(default)]
    offline: Option<DatasetOfflineFile>,
    #[serde(default)]
    online: Option<DatasetOnlineFile>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DatasetOfflineFile {
    runner: String,
    cases: String,
    #[serde(default)]
    shard_config: Sharding,
    #[serde(default)]
    concurrency: Option<usize>,
    #[serde(default)]
    comparisons: Vec<Comparison>,
    #[serde(default)]
    seed_cache_provider: Option<Vec<ProviderFile>>,
    #[serde(default)]
    agent_trace_provider: Option<Vec<ProviderFile>>,
    #[serde(default)]
    result_upload_provider: Option<Vec<ProviderFile>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DatasetOnlineFile {
    runner: String,
    #[serde(default)]
    judges: Vec<JudgeFile>,
    #[serde(default)]
    concurrency: Option<usize>,
    #[serde(default)]
    agent_trace_provider: Option<Vec<ProviderFile>>,
    #[serde(default)]
    result_upload_provider: Option<Vec<ProviderFile>>,
}

/// An online judge entry, in a dataset.yml or eac.yml's online.judges.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JudgeFile {
    /// What --judge and --judge-args name it by.
    name: String,
    path: String,
    /// Required in eac.yml. In a dataset.yml it defaults to the dataset's runtime.
    #[serde(default)]
    runtime: Option<String>,
}

impl Loader<'_> {
    /// Checks a dataset.yml into its offline and online datasets. `rel` is its
    /// path relative to root, and ./file references are relative to its folder.
    pub fn dataset(
        &self,
        path: &Path,
        rel: &str,
        shared_judges: &[(JudgeRef, String)],
    ) -> Result<(Option<OfflineDataset>, Option<OnlineDataset>)> {
        let Some(d) = read_yaml::<DatasetFile>(path)? else {
            bail!("{DATASET_FILE} is empty; it needs a name, a runtime and an offline or online section");
        };
        let dir = path.parent().expect("a dataset file has a folder");
        check_name(&d.name)?;
        check_runtime(&d.runtime).context("runtime")?;
        if d.offline.is_none() && d.online.is_none() {
            bail!("dataset {} needs an offline or online section", d.name);
        }

        let offline = match d.offline {
            None => None,
            Some(o) => {
                let mut comparisons = HashSet::new();
                for c in &o.comparisons {
                    if !comparisons.insert(&c.name) {
                        bail!("offline: more than one comparison is named {:?}", c.name);
                    }
                }
                let replace = |kind: ProviderKind, entries: Option<Vec<ProviderFile>>| {
                    entries
                        .map(|p| self.providers(kind, p, dir, Some(&d.runtime)))
                        .transpose()
                        .with_context(|| format!("offline.{}", kind.key()))
                };
                let seed_cache_provider = replace(ProviderKind::SeedCache, o.seed_cache_provider)?;
                let agent_trace_provider =
                    replace(ProviderKind::AgentTrace, o.agent_trace_provider)?;
                let result_upload_provider =
                    replace(ProviderKind::ResultUpload, o.result_upload_provider)?;
                Some(OfflineDataset {
                    name: d.name.clone(),
                    file: rel.to_string(),
                    agent: d.agent.clone(),
                    runtime: d.runtime.clone(),
                    runner: resolve_ref(self.root, dir, &o.runner).context("offline.runner")?,
                    cases: resolve_ref(self.root, dir, &o.cases).context("offline.cases")?,
                    shard_config: o.shard_config,
                    concurrency: concurrency(o.concurrency).context("offline.concurrency")?,
                    comparisons: o.comparisons,
                    seed_cache_provider,
                    agent_trace_provider,
                    result_upload_provider,
                })
            }
        };

        let online = match d.online {
            None => None,
            Some(o) => {
                let own = self
                    .judges(o.judges, dir, Some(&d.runtime))
                    .context("online.judges")?;
                // A dataset's own judges come first and replace shared ones of
                // the same name.
                let mut judges: Vec<JudgeRef> = own.iter().map(|(j, _)| j.clone()).collect();
                for (judge, runtime) in shared_judges {
                    if own.iter().any(|(j, _)| j.name == judge.name) {
                        continue;
                    }
                    if *runtime != d.runtime {
                        bail!(
                            "eac.yml's online.judges {} runs in {runtime}, but judges run in their dataset's worker, which is {}",
                            judge.name,
                            d.runtime
                        );
                    }
                    judges.push(judge.clone());
                }
                if judges.is_empty() {
                    bail!("online: no judges; give it judges, or add online.judges to eac.yml");
                }
                let replace = |kind: ProviderKind, entries: Option<Vec<ProviderFile>>| {
                    entries
                        .map(|p| self.providers(kind, p, dir, Some(&d.runtime)))
                        .transpose()
                        .with_context(|| format!("online.{}", kind.key()))
                };
                let agent_trace_provider =
                    replace(ProviderKind::AgentTrace, o.agent_trace_provider)?;
                let result_upload_provider =
                    replace(ProviderKind::ResultUpload, o.result_upload_provider)?;
                Some(OnlineDataset {
                    name: d.name.clone(),
                    file: rel.to_string(),
                    agent: d.agent.clone(),
                    runtime: d.runtime.clone(),
                    runner: resolve_ref(self.root, dir, &o.runner).context("online.runner")?,
                    judges,
                    concurrency: concurrency(o.concurrency).context("online.concurrency")?,
                    agent_trace_provider,
                    result_upload_provider,
                })
            }
        };
        Ok((offline, online))
    }

    /// Checks judge entries, pairing each with its runtime. `dir` is the base
    /// for ./file references.
    pub fn judges(
        &self,
        entries: Vec<JudgeFile>,
        dir: &Path,
        dataset_runtime: Option<&str>,
    ) -> Result<Vec<(JudgeRef, String)>> {
        let mut names = HashSet::new();
        let mut out = Vec::new();
        for j in entries {
            if !names.insert(j.name.clone()) {
                bail!("more than one judge is named {:?}", j.name);
            }
            let runtime = entry_runtime(j.runtime, dataset_runtime)
                .with_context(|| format!("judge {}", j.name))?;
            let path =
                resolve_ref(self.root, dir, &j.path).with_context(|| format!("judge {}", j.name))?;
            out.push((JudgeRef { name: j.name, path }, runtime));
        }
        Ok(out)
    }
}

/// Every dataset.yml under root, sorted. Skips hidden directories, SKIP_DIRS
/// and the `skip` paths.
pub fn find_dataset_files(root: &Path, skip: &[PathBuf]) -> Result<Vec<PathBuf>> {
    let mut found = Vec::new();
    let mut dirs = vec![root.to_path_buf()];
    while let Some(dir) = dirs.pop() {
        let entries = fs::read_dir(&dir).with_context(|| format!("searching {}", dir.display()))?;
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if skip.contains(&path) {
                continue;
            }
            let name = entry.file_name();
            let name = name.to_string_lossy();
            // Symlinks aren't followed, so the search can't loop.
            let kind = entry.file_type()?;
            if kind.is_dir() {
                if !name.starts_with('.') && !SKIP_DIRS.contains(&name.as_ref()) {
                    dirs.push(path);
                }
            } else if kind.is_file() && name == DATASET_FILE {
                found.push(path);
            }
        }
    }
    found.sort();
    Ok(found)
}

/// A section's concurrency, defaulting to 1.
fn concurrency(n: Option<usize>) -> Result<usize> {
    match n {
        Some(0) => bail!("must be at least 1"),
        n => Ok(n.unwrap_or(1)),
    }
}

/// Dataset names key run files and uploads, so they stay plain.
fn check_name(name: &str) -> Result<()> {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    if name.is_empty() || !name.chars().all(plain) {
        bail!("dataset name {name:?}: names are lowercase letters, digits and _");
    }
    Ok(())
}
