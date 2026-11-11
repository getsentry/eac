//! Runtimes: which ones a dataset can declare, and the commands that start
//! their SDK workers and providers.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Result};
use serde::Deserialize;
use serde_json::Value;

use super::provider::Provider;
use super::project::Config;

/// The runtimes a dataset can declare. Python only, to start.
pub const RUNTIMES: &[&str] = &["python"];

/// An entry in eac.yml's `runtimes`.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Runtime {
    /// The interpreter and any arguments before eac's worker arguments, e.g.
    /// [uv, run, python].
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

impl Config {
    /// The command that starts runtime's SDK worker. EAC_PYTHON overrides the
    /// interpreter, then eac.yml's runtimes, then the defaults.
    pub fn worker_command(&self, runtime: &str) -> Result<Command> {
        let mut cmd = self.runtime_command(runtime, "eac.worker")?;
        cmd.env("EAC_WORKER", "1");
        Ok(cmd)
    }

    /// The command that starts a provider, in its runtime's environment. The
    /// SDK's provider host imports it from EAC_PROVIDER_PATH and builds it
    /// with EAC_PROVIDER_CONFIG.
    pub fn provider_command(&self, provider: &Provider) -> Result<Command> {
        let mut cmd = self.runtime_command(&provider.runtime, "eac.plugin")?;
        cmd.env("EAC_PROVIDER", provider.kind.capability())
            .env("EAC_PROVIDER_PATH", &provider.path)
            .env(
                "EAC_PROVIDER_CONFIG",
                Value::Object(provider.config.clone()).to_string(),
            )
            .env("EAC_ARTIFACTS", &self.artifacts);
        Ok(cmd)
    }

    /// Runs module with runtime's interpreter, with the environment eac.yml
    /// and ENV_FILE give it.
    fn runtime_command(&self, runtime: &str, module: &str) -> Result<Command> {
        let configured = self.runtimes.get(runtime).cloned().unwrap_or_default();
        let configured_command = Some(configured.command).filter(|c| !c.is_empty());
        let interpreter = match runtime {
            "python" => env_command("EAC_PYTHON")
                .or(configured_command)
                .unwrap_or_else(|| python_command(&self.root)),
            _ => bail!("no worker for runtime {runtime:?}"),
        };
        let mut cmd = Command::new(&interpreter[0]);
        // -u so user prints reach us unbuffered.
        cmd.args(&interpreter[1..]).args(["-u", "-m", module]);
        for (key, value) in &self.env_file {
            if std::env::var_os(key).is_none() {
                cmd.env(key, value);
            }
        }
        cmd.envs(&configured.env).env("EAC_ROOT", &self.root);
        Ok(cmd)
    }
}

pub fn check_runtime(runtime: &str) -> Result<()> {
    if !RUNTIMES.contains(&runtime) {
        bail!("{runtime:?} isn't a runtime; expected one of: {}", RUNTIMES.join(", "));
    }
    Ok(())
}

/// An entry's runtime: its own, which a dataset.yml's entry may leave to its
/// dataset's.
pub fn entry_runtime(own: Option<String>, dataset: Option<&str>) -> Result<String> {
    let runtime = match (own, dataset) {
        (Some(own), _) => own,
        (None, Some(dataset)) => dataset.to_string(),
        (None, None) => bail!(
            "runtime is required here, e.g. runtime: {}",
            RUNTIMES[0]
        ),
    };
    check_runtime(&runtime)?;
    Ok(runtime)
}

fn env_command(key: &str) -> Option<Vec<String>> {
    std::env::var(key)
        .ok()
        .filter(|v| !v.is_empty())
        .map(|v| vec![v])
}

/// The Python to run workers with when none is configured: the active
/// virtualenv, else the project's .venv, else uv for a uv project, else
/// python3.
pub fn python_command(root: &Path) -> Vec<String> {
    if let Some(venv) = std::env::var_os("VIRTUAL_ENV") {
        let python = PathBuf::from(venv).join("bin/python");
        if python.is_file() {
            return vec![python.to_string_lossy().into_owned()];
        }
    }
    project_python(root, on_path("uv"))
}

fn project_python(root: &Path, has_uv: bool) -> Vec<String> {
    let dirs = project_dirs(root);
    if let Some(python) = dirs
        .iter()
        .map(|d| d.join(".venv/bin/python"))
        .find(|p| p.is_file())
    {
        return vec![python.to_string_lossy().into_owned()];
    }
    if has_uv && dirs.iter().any(|d| d.join("uv.lock").is_file()) {
        return ["uv", "run", "python"].map(String::from).to_vec();
    }
    vec!["python3".to_string()]
}

/// root and its parents up to the enclosing git repository's root, or just
/// root outside one.
fn project_dirs(root: &Path) -> Vec<&Path> {
    let mut dirs = Vec::new();
    for dir in root.ancestors() {
        dirs.push(dir);
        if dir.join(".git").exists() {
            return dirs;
        }
    }
    vec![root]
}

fn on_path(program: &str) -> bool {
    std::env::var_os("PATH")
        .is_some_and(|path| std::env::split_paths(&path).any(|dir| dir.join(program).is_file()))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn python_prefers_the_project_venv_then_uv() {
        let write = |path: &Path| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, "").unwrap();
        };
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        fs::create_dir(repo.join(".git")).unwrap();
        let project = repo.join("evals");
        fs::create_dir(&project).unwrap();
        assert_eq!(project_python(&project, true), ["python3"]);

        write(&repo.join("uv.lock"));
        assert_eq!(project_python(&project, true), ["uv", "run", "python"]);
        assert_eq!(project_python(&project, false), ["python3"]);

        let venv = repo.join(".venv/bin/python");
        write(&venv);
        assert_eq!(project_python(&project, true), [venv.to_string_lossy()]);
    }
}
