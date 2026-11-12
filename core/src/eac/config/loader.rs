use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

/// Checks parsed eac.yml and dataset.yml contents. Each config module adds
/// its own methods in an `impl Loader` block.
pub struct Loader<'a> {
    pub root: &'a Path,
    pub env_file: &'a BTreeMap<String, String>,
    /// The saved credentials, which win over the environment and .env.
    pub credentials: &'a BTreeMap<String, String>,
}

/// None if the file is empty.
pub fn read_yaml<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let raw = fs::read_to_string(path).with_context(|| path.display().to_string())?;
    if raw.trim().is_empty() {
        return Ok(None);
    }
    serde_yaml::from_str(&raw)
        .map(Some)
        .with_context(|| path.display().to_string())
}
