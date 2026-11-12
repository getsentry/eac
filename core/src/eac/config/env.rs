//! The .env file and ${VAR} expansion in provider config.

use std::collections::BTreeMap;
use std::fs;
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use serde_json::Value;

use super::loader::Loader;
use crate::schema::Object;

impl Loader<'_> {
    /// Expands the ${VAR}s in every string in value. The inner Err names the
    /// first unset variable.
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

/// Expands ${VAR} and ${VAR:-default}, treating an empty variable as unset.
/// The inner Err names the first unset variable without a default.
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

/// Parses KEY=VALUE lines, allowing # comments, a leading `export ` and
/// quoted values. A missing file is treated as empty.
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

/// Sets vars in the .env file at path, replacing the line a variable already
/// has. A new file is readable only by its owner, since it holds credentials.
pub fn write_env_file(path: &Path, vars: &BTreeMap<String, String>) -> Result<()> {
    let text = if path.is_file() {
        fs::read_to_string(path).with_context(|| path.display().to_string())?
    } else {
        String::new()
    };
    let mut lines: Vec<String> = text.lines().map(String::from).collect();
    for (key, value) in vars {
        let line = format!("{key}={}", quote(value));
        let existing = lines.iter().position(|l| {
            let l = l.trim();
            let l = l.strip_prefix("export ").unwrap_or(l);
            l.split_once('=').is_some_and(|(k, _)| k.trim() == key)
        });
        match existing {
            Some(i) => lines[i] = line,
            None => lines.push(line),
        }
    }
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .with_context(|| path.display().to_string())?;
    file.write_all((lines.join("\n") + "\n").as_bytes())
        .with_context(|| path.display().to_string())
}

/// Quotes a value that read_env_file would otherwise trim or unquote.
fn quote(value: &str) -> String {
    let quoted = ['"', '\''].iter().any(|q| {
        value.len() >= 2 && value.starts_with(*q) && value.ends_with(*q)
    });
    if quoted || value.trim() != value {
        format!("\"{value}\"")
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn written_variables_read_back_and_replace_their_line() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(".env");
        fs::write(&path, "# tokens\nexport A=old\nB=keep\n").unwrap();
        let vars = BTreeMap::from([
            ("A".to_string(), "new".to_string()),
            ("C".to_string(), " padded ".to_string()),
            ("D".to_string(), "'quoted'".to_string()),
        ]);
        write_env_file(&path, &vars).unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(text.starts_with("# tokens\nA=new\nB=keep\n"), "{text}");
        let read = read_env_file(&path).unwrap();
        assert_eq!(read["A"], "new");
        assert_eq!(read["B"], "keep");
        assert_eq!(read["C"], " padded ");
        assert_eq!(read["D"], "'quoted'");
    }

    #[test]
    fn variables_need_a_value_or_a_default() {
        let var = |name: &str| (name == "SET").then(|| "x".to_string());
        assert_eq!(interpolate("a${SET}b", &var).unwrap(), Ok("axb".into()));
        assert_eq!(interpolate("${UNSET:-d}", &var).unwrap(), Ok("d".into()));
        assert_eq!(interpolate("${UNSET}", &var).unwrap(), Err("UNSET".into()));
        assert!(interpolate("${1-2}", &var).is_err());
    }
}
