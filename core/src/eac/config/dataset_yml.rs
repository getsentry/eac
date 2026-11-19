use std::collections::HashSet;
use std::path::Path;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};

use super::paths::{relative, resolve_ref};
use super::runtime::check_runtime;
use super::{read_yaml, DATASET_FILE};
use crate::schema::{nullable, DatasetRef, JudgeRef, Mode, Object};

/// A dataset.yml: a dataset's code and how it runs offline, online or both.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatasetConfig {
    pub name: String,
    /// The dataset.yml, relative to root.
    #[serde(skip)]
    pub file: String,
    /// The production agent it exercises, for trace attribution.
    #[serde(default)]
    pub agent: Option<String>,
    /// The SDK worker that runs it, one of RUNTIMES.
    pub runtime: String,
    #[serde(default)]
    pub offline: Option<OfflineConfig>,
    #[serde(default)]
    pub online: Option<OnlineConfig>,
}

/// A dataset.yml's `offline` section.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OfflineConfig {
    /// The OfflineRunner, as a code reference. Code references are
    /// module:attr or ./file.py:attr, made relative to root when loaded.
    pub runner: String,
    /// The sequence of Cases, as a code reference.
    pub cases: String,
    #[serde(default)]
    pub shard_config: Sharding,
    /// How many cases run at once, each on its own worker.
    #[serde(default = "default_concurrency")]
    pub concurrency: usize,
    #[serde(default)]
    pub comparisons: Vec<Comparison>,
}

/// A dataset.yml's `online` section.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OnlineConfig {
    /// The OnlineRunner, as a code reference.
    pub runner: String,
    /// What `--judge` picks from.
    #[serde(default)]
    pub judges: Vec<JudgeEntry>,
    /// How many records are judged at once, each on its own worker.
    #[serde(default = "default_concurrency")]
    pub concurrency: usize,
}

/// An online judge. It runs in the dataset's worker.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct JudgeEntry {
    /// What --judge and --judge-args name it by.
    pub name: String,
    pub path: String,
}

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
    pub arms: Vec<ComparisonArm>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ComparisonArm {
    pub name: String,
    #[serde(default, deserialize_with = "nullable", skip_serializing_if = "Object::is_empty")]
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
        Sharding { cases_per_shard: 20, max_shards: 8 }
    }
}

impl Sharding {
    pub fn shard_count(&self, cases: usize) -> usize {
        cases.div_ceil(self.cases_per_shard.max(1)).clamp(1, self.max_shards.max(1))
    }
}

impl DatasetConfig {
    /// Reads and checks the dataset.yml at path. Its ./file references are
    /// relative to its folder, and are made relative to root, where workers
    /// run.
    pub fn load(root: &Path, path: &Path) -> Result<DatasetConfig> {
        let Some(mut d) = read_yaml::<DatasetConfig>(path)? else {
            bail!("{DATASET_FILE} is empty; it needs a name, a runtime and an offline or online section");
        };
        d.file = relative(root, path);
        check_name(&d.name)?;
        check_runtime(&d.runtime).context("runtime")?;
        if d.offline.is_none() && d.online.is_none() {
            bail!("dataset {} needs an offline or online section", d.name);
        }

        let dir = path.parent().expect("a dataset file has a folder");
        let resolve = |reference: &mut String, what: &str| -> Result<()> {
            *reference = resolve_ref(root, dir, reference).context(what.to_string())?;
            Ok(())
        };
        if let Some(o) = &mut d.offline {
            resolve(&mut o.runner, "offline.runner")?;
            resolve(&mut o.cases, "offline.cases")?;
            if o.concurrency == 0 {
                bail!("offline.concurrency: must be at least 1");
            }
            if let Some(name) = first_duplicate(o.comparisons.iter().map(|c| &c.name)) {
                bail!("offline: more than one comparison is named {name:?}");
            }
        }
        if let Some(o) = &mut d.online {
            resolve(&mut o.runner, "online.runner")?;
            if let Some(name) = first_duplicate(o.judges.iter().map(|j| &j.name)) {
                bail!("online.judges: more than one judge is named {name:?}");
            }
            for j in &mut o.judges {
                resolve(&mut j.path, &format!("online.judges: judge {}", j.name))?;
            }
            if o.judges.is_empty() {
                bail!("online: no judges; give it at least one under online.judges");
            }
            if o.concurrency == 0 {
                bail!("online.concurrency: must be at least 1");
            }
        }
        Ok(d)
    }

    /// A copy with only mode's section, or None if it doesn't have one. A
    /// mode of None keeps both.
    pub fn only(&self, mode: Option<Mode>) -> Option<DatasetConfig> {
        let mut d = self.clone();
        match mode {
            Some(Mode::Offline) => d.online = None,
            Some(Mode::Online) => d.offline = None,
            None => {}
        }
        (d.offline.is_some() || d.online.is_some()).then_some(d)
    }

    /// Where workers import the dataset's code from for mode. Panics if it
    /// has no section for mode.
    pub fn code(&self, mode: Mode) -> DatasetRef {
        let (runner, cases, judges) = match mode {
            Mode::Offline => {
                let o = self.offline.as_ref().expect("an offline dataset");
                (o.runner.clone(), Some(o.cases.clone()), vec![])
            }
            Mode::Online => {
                let o = self.online.as_ref().expect("an online dataset");
                let judges = o
                    .judges
                    .iter()
                    .map(|j| JudgeRef { name: j.name.clone(), path: j.path.clone() });
                (o.runner.clone(), None, judges.collect())
            }
        };
        DatasetRef { name: self.name.clone(), mode, runner, cases, judges }
    }

    /// The configured concurrency for mode, if it has a section for it.
    pub fn concurrency(&self, mode: Mode) -> Option<usize> {
        match mode {
            Mode::Offline => self.offline.as_ref().map(|o| o.concurrency),
            Mode::Online => self.online.as_ref().map(|o| o.concurrency),
        }
    }
}

/// A section that doesn't say runs one case at a time.
fn default_concurrency() -> usize {
    1
}

/// Dataset names key run files, so they stay plain.
fn check_name(name: &str) -> Result<()> {
    let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
    if name.is_empty() || !name.chars().all(plain) {
        bail!("dataset name {name:?}: names are lowercase letters, digits and _");
    }
    Ok(())
}

fn first_duplicate<'a>(names: impl IntoIterator<Item = &'a String>) -> Option<&'a String> {
    let mut seen = HashSet::new();
    names.into_iter().find(|name| !seen.insert(*name))
}
