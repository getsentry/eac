//! eac.yml as written. `Config::load` checks it.

use std::collections::BTreeMap;

use serde::Deserialize;

use super::dataset_yml::JudgeFile;
use super::runtime::Runtime;

/// eac.yml: what every dataset shares.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct File {
    pub artifacts: Option<String>,
    /// Folders and files not searched for dataset.yml, e.g. another tool's.
    #[serde(default)]
    pub exclude: Vec<String>,
    #[serde(default)]
    pub runtimes: BTreeMap<String, Runtime>,
    #[serde(default)]
    pub online: OnlineFile,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OnlineFile {
    /// Judges every online dataset offers.
    #[serde(default)]
    pub judges: Vec<JudgeFile>,
}
