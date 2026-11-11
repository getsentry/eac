//! Reading config files, and the loader that checks what they say.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{Context, Result};

/// Turns eac.yml's sections and the dataset.yml files into checked config.
/// Each file it checks a part of adds that part's methods.
pub struct Loader<'a> {
    pub root: &'a Path,
    pub env_file: &'a BTreeMap<String, String>,
}

/// The file's contents as T, or None if it's empty.
pub fn read_yaml<T: serde::de::DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let raw = fs::read_to_string(path).with_context(|| path.display().to_string())?;
    if raw.trim().is_empty() {
        return Ok(None);
    }
    serde_yaml::from_str(&raw)
        .map(Some)
        .with_context(|| path.display().to_string())
}
