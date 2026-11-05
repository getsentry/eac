use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;

use anyhow::{anyhow, bail, Context, Result};
use serde::Deserialize;
use serde_json::Value;

pub const CONFIG_FILE: &str = "eve.yml";

const RUNTIMES: &[&str] = &["python", "typescript"];

#[derive(Clone, Debug)]
pub struct Config {
    /// The directory eve.yml was found in; paths resolve against it.
    pub root: PathBuf,
    pub artifacts: PathBuf,
    /// The datasets eve.yml defines, in its order.
    pub datasets: Vec<DatasetDefinition>,
    /// The directory eve was pointed at, when it is below root: commands
    /// default to the datasets under it.
    pub scope: Option<PathBuf>,
    pub runtimes: BTreeMap<String, Runtime>,
    pub plugins: BTreeMap<String, Plugin>,
    /// Plugins each judged run is uploaded to.
    pub upload: Vec<String>,
    /// The plugin that fetches agent traces for judges.
    pub agent_trace_provider: Option<String>, // TODO: 
    /// The plugin that shares cached seeds between machines.
    pub seed_store: Option<String>,
}

/// A dataset under `datasets` in eve.yml.
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DatasetDefinition {
    /// What --dataset picks it by. The file must define a dataset of the
    /// same name.
    pub name: String,
    /// The file that defines it, relative to eve.yml. Its extension picks
    /// the runtime.
    pub path: String,
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Runtime {
    /// The interpreter and any arguments before eve's worker arguments, e.g.
    /// [uv, run, python].
    #[serde(default)]
    pub command: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Plugin {
    pub command: Vec<String>,
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// Passed to the plugin as JSON in EVE_PLUGIN_CONFIG.
    #[serde(default)]
    pub config: Value,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    artifacts: Option<String>,
    #[serde(default)]
    datasets: Vec<DatasetDefinition>,
    #[serde(default)]
    runtimes: BTreeMap<String, Runtime>,
    #[serde(default)]
    plugins: BTreeMap<String, Plugin>,
    upload: Option<Names>,
    traces: Option<String>,
    seed_store: Option<String>,
}

/// One plugin name or a list of them.
#[derive(Deserialize)]
#[serde(untagged)]
enum Names {
    One(String),
    Many(Vec<String>),
}

/// Infers a dataset's worker from its file extension.
pub fn runtime_for(path: &str) -> Result<&'static str> {
    let ext = Path::new(path)
        .extension()
        .map(|e| e.to_string_lossy().to_lowercase())
        .unwrap_or_default();
    match ext.as_str() {
        "py" => Ok("python"),
        "ts" | "mts" | "js" | "mjs" => Ok("typescript"),
        _ => bail!("cannot infer runtime for {path:?}: expected a .py or .ts dataset file"),
    }
}

impl Config {
    /// Finds eve.yml in dir or the nearest parent.
    pub fn load(dir: &Path) -> Result<Config> {
        let start = clean(&std::path::absolute(dir)?);
        let mut search = start.as_path();
        let path = loop {
            let candidate = search.join(CONFIG_FILE);
            if candidate.is_file() {
                break candidate;
            }
            search = search.parent().ok_or_else(|| {
                anyhow!(
                    "no {CONFIG_FILE} found in {} or any parent directory",
                    dir.display()
                )
            })?;
        };
        let at = |e: anyhow::Error| e.context(path.display().to_string());

        let raw = fs::read_to_string(&path).with_context(|| path.display().to_string())?;
        let file: File = if raw.trim().is_empty() {
            File::default()
        } else {
            serde_yaml::from_str(&raw).with_context(|| path.display().to_string())?
        };
        let root = path.parent().expect("eve.yml has a parent").to_path_buf();
        let artifacts = clean(&root.join(file.artifacts.as_deref().unwrap_or(".eve")));

        if let Some(name) = file
            .runtimes
            .keys()
            .find(|r| !RUNTIMES.contains(&r.as_str()))
        {
            return Err(at(anyhow!(
                "unknown runtime {name:?}; expected one of: {}",
                RUNTIMES.join(", ")
            )));
        }
        if let Some((name, _)) = file.plugins.iter().find(|(_, p)| p.command.is_empty()) {
            return Err(at(anyhow!("plugin {name} has no command")));
        }
        let upload = match file.upload {
            None => vec![],
            Some(Names::One(name)) => vec![name],
            Some(Names::Many(names)) => names,
        };
        let uses = upload.iter().map(|n| ("upload", n));
        let uses = uses.chain(file.traces.iter().map(|n| ("traces", n)));
        for (field, name) in uses.chain(file.seed_store.iter().map(|n| ("seed_store", n))) {
            if !file.plugins.contains_key(name) {
                return Err(at(anyhow!(
                    "{field} names plugin {name:?}, which isn't under plugins"
                )));
            }
        }

        let datasets = check_datasets(&root, file.datasets).map_err(at)?;
        let scope = (start != root && start.starts_with(&root)).then_some(start);

        Ok(Config {
            root,
            artifacts,
            datasets,
            scope,
            runtimes: file.runtimes,
            plugins: file.plugins,
            upload,
            agent_trace_provider: file.traces,
            seed_store: file.seed_store,
        })
    }

    /// Picks datasets by name or path. Empty selects the datasets under the
    /// scope directory, or everything.
    pub fn select(&self, names: &[String]) -> Result<Vec<DatasetDefinition>> {
        if names.is_empty() {
            if let Some(scope) = &self.scope {
                let under: Vec<DatasetDefinition> = self
                    .datasets
                    .iter()
                    .filter(|d| clean(&self.root.join(&d.path)).starts_with(scope))
                    .cloned()
                    .collect();
                if !under.is_empty() {
                    return Ok(under);
                }
            }
            return Ok(self.datasets.clone());
        }

        let mut out: Vec<DatasetDefinition> = Vec::new();
        for want in names {
            let path = want.trim_start_matches("./");
            let Some(d) = self
                .datasets
                .iter()
                .find(|d| d.name == *want || d.path == path)
            else {
                let known: Vec<&str> = self.datasets.iter().map(|d| d.name.as_str()).collect();
                bail!("unknown dataset {want:?}; try one of: {}", known.join(", "));
            };
            if !out.iter().any(|o| o.name == d.name) {
                out.push(d.clone());
            }
        }
        Ok(out)
    }

    /// The command that starts runtime's SDK worker. EVE_PYTHON / EVE_NODE
    /// override the interpreter, then eve.yml's runtimes, then the defaults.
    pub fn worker_command(&self, runtime: &str) -> Result<Command> {
        let configured = self.runtimes.get(runtime).cloned().unwrap_or_default();
        let configured_command = Some(configured.command).filter(|c| !c.is_empty());
        let (interpreter, worker_args): (Vec<String>, &[&str]) = match runtime {
            "python" => (
                env_command("EVE_PYTHON")
                    .or(configured_command)
                    .unwrap_or_else(|| python_command(&self.root)),
                // -u so user prints reach us unbuffered.
                &["-u", "-m", "eve.worker"],
            ),
            "typescript" => (
                env_command("EVE_NODE")
                    .or(configured_command)
                    .unwrap_or_else(|| vec!["node".to_string()]),
                // Resolved like any import, so a workspace-hoisted @eve/sdk is found.
                &["--input-type=module", "-e", r#"import("@eve/sdk/worker")"#],
            ),
            _ => bail!("no worker for runtime {runtime:?}"),
        };
        let mut cmd = Command::new(&interpreter[0]);
        cmd.args(&interpreter[1..])
            .args(worker_args)
            .envs(&configured.env)
            .env("EVE_WORKER", "1")
            .env("EVE_ROOT", &self.root);
        Ok(cmd)
    }

    /// The command that starts a plugin, with its config in
    /// EVE_PLUGIN_CONFIG.
    pub fn plugin_command(&self, name: &str) -> Result<Command> {
        let plugin = self
            .plugins
            .get(name)
            .ok_or_else(|| anyhow!("no plugin named {name:?} under plugins in {CONFIG_FILE}"))?;
        let config = match &plugin.config {
            Value::Null => "{}".to_string(),
            config => config.to_string(),
        };
        let mut cmd = Command::new(&plugin.command[0]);
        cmd.args(&plugin.command[1..])
            .envs(&plugin.env)
            .env("EVE_PLUGIN", name)
            .env("EVE_PLUGIN_CONFIG", config)
            .env("EVE_ROOT", &self.root)
            .env("EVE_ARTIFACTS", &self.artifacts);
        Ok(cmd)
    }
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

/// Checks that eve.yml defines at least one dataset, that names and files are
/// unique, and that each file exists with a runtime eve knows.
fn check_datasets(
    root: &Path,
    datasets: Vec<DatasetDefinition>,
) -> Result<Vec<DatasetDefinition>> {
    if datasets.is_empty() {
        bail!(
            "no datasets defined; list each one under datasets, e.g.\n\n  \
             datasets:\n    - name: chat\n      path: evals/chat/dataset.py"
        );
    }
    let mut names = HashSet::new();
    let mut paths = HashSet::new();
    let mut out = Vec::new();
    for d in datasets {
        if d.name.trim().is_empty() {
            bail!("the dataset at {} has an empty name", d.path);
        }
        let path = d.path.trim_start_matches("./").to_string();
        runtime_for(&path)?;
        if !root.join(&path).is_file() {
            bail!("dataset {} is at {path}, which does not exist", d.name);
        }
        if !names.insert(d.name.clone()) {
            bail!("more than one dataset is named {:?}", d.name);
        }
        if !paths.insert(path.clone()) {
            bail!("more than one dataset is at {path}");
        }
        out.push(DatasetDefinition { name: d.name, path });
    }
    Ok(out)
}

/// Resolves "." and ".." lexically.
fn clean(path: &Path) -> PathBuf {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(path: &Path) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "").unwrap();
    }

    fn load(yml: &str) -> Result<Config> {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join("chat/dataset.py"));
        touch(&dir.path().join("search/dataset.eval.ts"));
        touch(&dir.path().join("notes.txt"));
        fs::write(dir.path().join(CONFIG_FILE), yml).unwrap();
        Config::load(dir.path())
    }

    fn err(yml: &str) -> String {
        format!("{:#}", load(yml).unwrap_err())
    }

    #[test]
    fn datasets_are_defined_by_name_and_path() {
        let cfg = load(
            "datasets:\n  - {name: chat, path: ./chat/dataset.py}\n  - {name: search, path: search/dataset.eval.ts}\n",
        )
        .unwrap();
        let names: Vec<&str> = cfg.datasets.iter().map(|d| d.name.as_str()).collect();
        assert_eq!(names, ["chat", "search"]);
        assert_eq!(cfg.datasets[0].path, "chat/dataset.py");

        let picked = cfg.select(&["search".into(), "chat/dataset.py".into(), "search".into()]);
        let picked: Vec<String> = picked.unwrap().into_iter().map(|d| d.name).collect();
        assert_eq!(picked, ["search", "chat"]);
        assert!(cfg.select(&["nope".into()]).is_err());
    }

    #[test]
    fn bad_dataset_definitions_are_rejected() {
        assert!(err("artifacts: .eve\n").contains("no datasets defined"));
        assert!(err("datasets: [{name: chat}]\n").contains("missing field `path`"));
        assert!(err("datasets: [chat/dataset.py]\n").contains("expected struct DatasetDefinition"));
        assert!(err("datasets: [{name: chat, path: missing.py}]\n").contains("does not exist"));
        assert!(err("datasets: [{name: notes, path: notes.txt}]\n").contains("cannot infer runtime"));
        assert!(err(
            "datasets:\n  - {name: chat, path: chat/dataset.py}\n  - {name: chat, path: search/dataset.eval.ts}\n"
        )
        .contains("more than one dataset is named \"chat\""));
        assert!(err(
            "datasets:\n  - {name: a, path: chat/dataset.py}\n  - {name: b, path: ./chat/dataset.py}\n"
        )
        .contains("more than one dataset is at chat/dataset.py"));
    }

    #[test]
    fn python_prefers_the_project_venv_then_uv() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        fs::create_dir(repo.join(".git")).unwrap();
        let project = repo.join("evals");
        fs::create_dir(&project).unwrap();
        assert_eq!(project_python(&project, true), ["python3"]);

        touch(&repo.join("uv.lock"));
        assert_eq!(project_python(&project, true), ["uv", "run", "python"]);
        assert_eq!(project_python(&project, false), ["python3"]);

        let venv = repo.join(".venv/bin/python");
        touch(&venv);
        assert_eq!(project_python(&project, true), [venv.to_string_lossy()]);
    }
}
