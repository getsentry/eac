//! Paths in the project, and the references to code that config holds.

use std::path::{Component, Path, PathBuf};

use anyhow::{anyhow, bail, Result};

/// Checks a reference to code, `specifier:attr`, and makes it relative to
/// root, where workers run. A specifier starting with ./ or ../ is a file
/// relative to dir, which must exist; any other is a module path, which only
/// the runtime can resolve.
pub fn resolve_ref(root: &Path, dir: &Path, reference: &str) -> Result<String> {
    let bad = || {
        anyhow!("{reference:?} isn't a reference to code; write module.path:attr or ./file.py:attr")
    };
    let (specifier, attr) = reference.rsplit_once(':').ok_or_else(bad)?;
    let word = |s: &str| !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '_');
    if !word(attr) {
        return Err(bad());
    }
    if specifier.starts_with("./") || specifier.starts_with("../") {
        let file = clean(&dir.join(specifier));
        if !file.is_file() {
            bail!("{reference:?}: {} doesn't exist", file.display());
        }
        if !file.starts_with(root) {
            bail!("{reference:?}: {} is outside the project, {}", file.display(), root.display());
        }
        return Ok(format!("./{}:{attr}", relative(root, &file)));
    }
    if !specifier.split('.').all(word) {
        return Err(bad());
    }
    Ok(reference.to_string())
}

/// path relative to root, with / separators.
pub fn relative(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .components()
        .map(|c| c.as_os_str().to_string_lossy())
        .collect::<Vec<_>>()
        .join("/")
}

/// Resolves "." and ".." lexically.
pub fn clean(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            c => out.push(c),
        }
    }
    out
}
