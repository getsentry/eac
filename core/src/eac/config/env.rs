//! Variables: the .env next to eac.yml, and the ${VAR}s in provider config.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;

use super::loader::Loader;
use crate::schema::Object;

impl Loader<'_> {
    /// The value with the ${VAR}s in its strings read, or the name of the
    /// first one that isn't set.
    pub fn interpolate(&self, value: Value) -> Result<Result<Value, String>> {
        let var = |name: &str| {
            std::env::var(name)
                .ok()
                .or_else(|| self.env_file.get(name).cloned())
        };
        Ok(Ok(match value {
            Value::String(s) => match interpolate(&s, &var)? {
                Ok(s) => Value::String(s),
                Err(missing) => return Ok(Err(missing)),
            },
            Value::Array(items) => {
                let mut out = Vec::new();
                for item in items {
                    match self.interpolate(item)? {
                        Ok(item) => out.push(item),
                        Err(missing) => return Ok(Err(missing)),
                    }
                }
                Value::Array(out)
            }
            Value::Object(map) => {
                let mut out = Object::new();
                for (key, item) in map {
                    match self.interpolate(item)? {
                        Ok(item) => {
                            out.insert(key, item);
                        }
                        Err(missing) => return Ok(Err(missing)),
                    }
                }
                Value::Object(out)
            }
            other => other,
        }))
    }
}

/// Reads ${VAR} and ${VAR:-default} in s. An empty variable counts as unset.
/// Returns the name of the first unset one without a default.
fn interpolate(s: &str, var: &dyn Fn(&str) -> Option<String>) -> Result<Result<String, String>> {
    let mut out = String::new();
    let mut rest = s;
    while let Some(start) = rest.find("${") {
        out.push_str(&rest[..start]);
        let after = &rest[start + 2..];
        let end = after
            .find('}')
            .ok_or_else(|| anyhow!("{s:?} opens a ${{ that isn't closed"))?;
        let expr = &after[..end];
        let (name, default) = match expr.split_once(":-") {
            Some((name, default)) => (name, Some(default)),
            None => (expr, None),
        };
        if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            bail!("{s:?} has ${{{expr}}}, which doesn't name an environment variable");
        }
        match var(name)
            .filter(|v| !v.is_empty())
            .or(default.map(String::from))
        {
            Some(value) => out.push_str(&value),
            None => return Ok(Err(name.to_string())),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    Ok(Ok(out))
}

/// KEY=VALUE lines; blank lines, # comments and a leading `export ` are
/// skipped, and quotes around a value dropped. Missing is the same as empty.
pub fn read_env_file(path: &Path) -> Result<BTreeMap<String, String>> {
    let mut vars = BTreeMap::new();
    if !path.is_file() {
        return Ok(vars);
    }
    let text = fs::read_to_string(path).with_context(|| path.display().to_string())?;
    for (i, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        let Some((key, value)) = line.split_once('=') else {
            bail!("{}:{}: expected KEY=VALUE", path.display(), i + 1);
        };
        let value = value.trim();
        let unquoted = ['"', '\'']
            .iter()
            .find_map(|q| value.strip_prefix(*q)?.strip_suffix(*q))
            .unwrap_or(value);
        vars.insert(key.trim().to_string(), unquoted.to_string());
    }
    Ok(vars)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn variables_need_a_value_or_a_default() {
        let var = |name: &str| (name == "SET").then(|| "x".to_string());
        assert_eq!(interpolate("a${SET}b", &var).unwrap(), Ok("axb".into()));
        assert_eq!(interpolate("${UNSET:-d}", &var).unwrap(), Ok("d".into()));
        assert_eq!(interpolate("${UNSET}", &var).unwrap(), Err("UNSET".into()));
        assert!(interpolate("${1-2}", &var).is_err());
    }
}
