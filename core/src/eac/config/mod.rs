//! Project config: an optional eac.yml at the project root, plus a dataset.yml
//! in each dataset's folder. `Config::load` reads and checks them.

mod dataset_yml;
mod paths;
mod runtime;

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};
use serde::de::DeserializeOwned;
use serde::Deserialize;

pub use dataset_yml::{Comparison, DatasetConfig};
use paths::clean;
use runtime::{Runtime, RUNTIMES};

use crate::report::join_or_none;
use crate::schema::Mode;

/// Optional. Marks the project root, and holds settings every dataset shares.
pub const CONFIG_FILE: &str = "eac.yml";

/// A dataset's definition, in the folder with its code. eac finds every one
/// under the project root.
pub const DATASET_FILE: &str = "dataset.yml";

/// Read next to eac.yml, for the environment of the processes eac starts. The
/// real environment wins.
pub const ENV_FILE: &str = ".env";

/// In the artifacts directory: what logging in to credentials returned, which
/// later commands load. Its directory has a .gitignore of its own, so nothing
/// in it is committed wherever the artifacts directory is.
pub const SAVED_CREDENTIALS: &str = "credentials/saved.json";

/// Never searched for dataset files. Hidden directories are skipped too.
const SKIP_DIRS: &[&str] =
    &["node_modules", "__pycache__", "site-packages", "venv", "target", "dist", "build"];

/// eac.yml as written.
#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct EacYml {
    artifacts: Option<String>,
    /// Folders and files not searched for dataset.yml, e.g. another tool's.
    #[serde(default)]
    exclude: Vec<String>,
    #[serde(default)]
    runtimes: BTreeMap<String, Runtime>,
}

#[derive(Clone, Debug)]
pub struct Config {
    /// Where eac.yml is, or else the git repository's root. Paths resolve
    /// against it, and workers run in it.
    pub root: PathBuf,
    pub artifacts: PathBuf,
    /// The directory eac was pointed at, if below root. Commands default to
    /// the datasets under it.
    pub scope: Option<PathBuf>,
    pub runtimes: BTreeMap<String, Runtime>,
    /// Every dataset.yml under root, in path order.
    pub datasets: Vec<DatasetConfig>,
    /// From ENV_FILE, for the variables the environment doesn't set.
    pub env_file: BTreeMap<String, String>,
    /// What logging in to credentials returned, from SAVED_CREDENTIALS and
    /// this command. It wins over the environment and ENV_FILE, which may hold
    /// stale values, since each was checked when saved.
    pub credentials_env: BTreeMap<String, String>,
}

impl Config {
    /// Loads the project dir is in, and the dataset.yml files under its root.
    /// The root is the nearest folder up from dir with an eac.yml, else the
    /// git repository's root, else dir itself.
    pub fn load(dir: &Path) -> Result<Config> {
        let start = clean(&std::path::absolute(dir)?);
        let has = |name: &str| start.ancestors().find(|d| d.join(name).exists());
        let root = has(CONFIG_FILE).or_else(|| has(".git")).unwrap_or(&start).to_path_buf();

        let path = root.join(CONFIG_FILE);
        let at = || path.display().to_string();
        let eac_yml: EacYml =
            if path.is_file() { read_yaml(&path)?.unwrap_or_default() } else { EacYml::default() };
        let artifacts = clean(&root.join(eac_yml.artifacts.as_deref().unwrap_or(".eac")));
        let mut skip = vec![artifacts.clone()];
        for p in &eac_yml.exclude {
            let excluded = clean(&root.join(p));
            if !excluded.exists() {
                return Err(anyhow!("exclude: {p} doesn't exist")).with_context(at);
            }
            skip.push(excluded);
        }
        if let Some(name) = eac_yml.runtimes.keys().find(|r| !RUNTIMES.contains(&r.as_str())) {
            let expected = RUNTIMES.join(", ");
            return Err(anyhow!("unknown runtime {name:?}; expected one of: {expected}"))
                .with_context(at);
        }

        let files = find_dataset_files(&root, &skip)?;
        if files.is_empty() {
            bail!(
                "no {DATASET_FILE} found under {}; give each dataset one in its folder, e.g.\n\n  \
                 name: chat\n  runtime: python\n  offline:\n    runner: ./runner.py:ChatRunner\n    \
                 cases: ./cases.py:CASES",
                root.display()
            );
        }
        let mut datasets: Vec<DatasetConfig> = Vec::new();
        for file in files {
            let d =
                DatasetConfig::load(&root, &file).with_context(|| file.display().to_string())?;
            if let Some(other) = datasets.iter().find(|o| o.name == d.name) {
                bail!("{} and {} both define a dataset named {:?}", other.file, d.file, d.name);
            }
            datasets.push(d);
        }

        Ok(Config {
            scope: (start != root && start.starts_with(&root)).then_some(start),
            env_file: read_env_file(&root.join(ENV_FILE))?,
            credentials_env: read_saved_credentials(&artifacts.join(SAVED_CREDENTIALS))?,
            runtimes: eac_yml.runtimes,
            root,
            artifacts,
            datasets,
        })
    }

    /// Picks the datasets that run in mode, with only that mode's section, or
    /// every dataset with both if mode is None. With no names, picks those
    /// under the scope directory, or all of them if none are.
    pub fn select(&self, names: &[String], mode: Option<Mode>) -> Result<Vec<DatasetConfig>> {
        let candidates: Vec<DatasetConfig> =
            self.datasets.iter().filter_map(|d| d.only(mode)).collect();
        if let Some(unknown) = names.iter().find(|n| !candidates.iter().any(|d| &d.name == *n)) {
            let mode = mode.map_or(String::new(), |m| format!("{} ", m.as_str()));
            let mut known: Vec<&str> = candidates.iter().map(|d| d.name.as_str()).collect();
            known.sort_unstable();
            bail!("unknown {mode}dataset {unknown:?}; try one of: {}", join_or_none(known));
        }
        if !names.is_empty() {
            return Ok(candidates.into_iter().filter(|d| names.contains(&d.name)).collect());
        }
        let in_scope: Vec<DatasetConfig> =
            candidates.iter().filter(|d| self.in_scope(d)).cloned().collect();
        Ok(if in_scope.is_empty() { candidates } else { in_scope })
    }

    /// Whether d's dataset.yml is under the scope directory, if there is one.
    fn in_scope(&self, d: &DatasetConfig) -> bool {
        self.scope.as_ref().is_none_or(|scope| self.root.join(&d.file).starts_with(scope))
    }

    /// Adds vars to the saved credentials, which later commands load, and
    /// returns the file's path. The file is readable only by its owner and
    /// replaced in one step, and its directory gets a .gitignore so it can't
    /// be committed.
    pub fn save_credentials(&self, vars: &BTreeMap<String, String>) -> Result<PathBuf> {
        let path = self.artifacts.join(SAVED_CREDENTIALS);
        let at = || path.display().to_string();
        let dir = path.parent().expect("saved credentials are in a directory");
        fs::create_dir_all(dir).with_context(|| dir.display().to_string())?;
        let ignore = dir.join(".gitignore");
        if !ignore.exists() {
            fs::write(
                &ignore,
                "# Written by eac. These are credentials, so none are committed.\n*\n",
            )
            .with_context(|| ignore.display().to_string())?;
        }
        let mut saved = read_saved_credentials(&path)?;
        saved.extend(vars.clone());
        let mut file = tempfile::NamedTempFile::new_in(dir).with_context(at)?;
        serde_json::to_writer_pretty(&mut file, &saved).with_context(at)?;
        file.persist(&path).map_err(|e| e.error).with_context(at)?;
        Ok(path)
    }
}

/// Parses a YAML file, or returns None if it's empty.
fn read_yaml<T: DeserializeOwned>(path: &Path) -> Result<Option<T>> {
    let at = || path.display().to_string();
    let raw = fs::read_to_string(path).with_context(at)?;
    if raw.trim().is_empty() {
        return Ok(None);
    }
    serde_yaml::from_str(&raw).map(Some).with_context(at)
}

/// Every dataset.yml under root, sorted. Skips hidden directories, SKIP_DIRS
/// and the `skip` paths.
fn find_dataset_files(root: &Path, skip: &[PathBuf]) -> Result<Vec<PathBuf>> {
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

/// Reads the .env file at path, and only it, not the environment. A missing
/// file is treated as empty. Values are taken as written, with no $VAR
/// expansion, so a secret or URL containing $ reaches workers intact.
fn read_env_file(path: &Path) -> Result<BTreeMap<String, String>> {
    if !path.is_file() {
        return Ok(BTreeMap::new());
    }
    let vars = dotenvy::EnvLoader::with_path(path)
        .sequence(dotenvy::EnvSequence::InputOnly)
        .substitution(false)
        .load()
        .with_context(|| path.display().to_string())?;
    Ok(vars.into_iter().collect())
}

/// Reads the saved credentials file at path. A missing file is treated as
/// empty.
fn read_saved_credentials(path: &Path) -> Result<BTreeMap<String, String>> {
    if !path.is_file() {
        return Ok(BTreeMap::new());
    }
    let at = || path.display().to_string();
    serde_json::from_str(&fs::read_to_string(path).with_context(at)?).with_context(at)
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use super::dataset_yml::Sharding;
    use super::*;

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Loads a temp project with the given eac.yml and dataset.yml files.
    fn load(eac_yml: &str, datasets: &[(&str, &str)]) -> Result<Config> {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(&root.join("evals/chat/runner.py"), "");
        write(&root.join(CONFIG_FILE), eac_yml);
        write(&root.join(ENV_FILE), "# for tests\nexport FROM_ENV_FILE='file value'\n");
        for (path, text) in datasets {
            write(&root.join(path), text);
        }
        Config::load(root)
    }

    fn err(eac_yml: &str, datasets: &[(&str, &str)]) -> String {
        format!("{:#}", load(eac_yml, datasets).unwrap_err())
    }

    const CHAT: &str = "
name: chat
agent: chat_agent
runtime: python
offline:
  runner: ./runner.py:Runner
  cases: evals.chat.cases:CASES
  shard_config: {cases_per_shard: 2}
  concurrency: 4
  comparisons:
    - name: models
      judges: [matches]
      arms:
        - name: small
        - name: big
          args: {model: big}
online:
  runner: ./runner.py:Prod
  judges:
    - {name: polite, path: \"evals.chat.judges:Polite\"}
";

    const FILE: &str = "evals/chat/dataset.yml";

    #[test]
    fn datasets_are_defined_in_their_folders() {
        let cfg = load("", &[(FILE, CHAT)]).unwrap();
        let d = &cfg.datasets[0];
        assert_eq!((d.name.as_str(), d.file.as_str()), ("chat", "evals/chat/dataset.yml"));
        assert_eq!(d.agent.as_deref(), Some("chat_agent"));
        let (offline, online) = (d.offline.as_ref().unwrap(), d.online.as_ref().unwrap());
        // ./ references are relative to the dataset.yml, and become relative
        // to the project root, where workers run.
        assert_eq!(offline.runner, "./evals/chat/runner.py:Runner");
        assert_eq!(offline.cases, "evals.chat.cases:CASES");
        assert_eq!(offline.shard_config, Sharding { cases_per_shard: 2, max_shards: 8 });
        assert_eq!(offline.concurrency, 4);
        // A section that doesn't say runs one case at a time.
        assert_eq!(online.concurrency, 1);
        assert_eq!(offline.comparisons[0].judges, ["matches"]);
        assert_eq!(online.runner, "./evals/chat/runner.py:Prod");

        let picked = cfg.select(&["chat".into(), "chat".into()], Some(Mode::Offline)).unwrap();
        assert_eq!(picked.len(), 1);
        assert!(picked[0].online.is_none(), "only the offline section");
        assert!(format!("{:#}", cfg.select(&["nope".into()], Some(Mode::Offline)).unwrap_err())
            .contains("unknown offline dataset \"nope\"; try one of: chat"));
    }

    #[test]
    fn hidden_and_vendored_folders_are_not_searched() {
        let search = [
            (FILE, CHAT),
            (".venv/lib/pkg/dataset.yml", "not: yaml we read"),
            ("node_modules/pkg/dataset.yml", "not: yaml we read"),
            (".eac/runs/dataset.yml", "not: yaml we read"),
        ];
        let cfg = load("", &search).unwrap();
        assert_eq!(cfg.datasets.len(), 1);
    }

    #[test]
    fn excluded_folders_and_files_are_not_searched() {
        let search = [
            (FILE, CHAT),
            ("legacy/chat/dataset.yml", "name: chat\nagent: theirs\n"),
            ("evals/old/dataset.yml", "not: yaml we read"),
        ];
        let cfg = load("exclude: [legacy/, ./evals/old/dataset.yml]\n", &search).unwrap();
        assert_eq!(cfg.datasets.len(), 1);
        assert!(
            err("exclude: [legacy]\n", &[(FILE, CHAT)]).contains("exclude: legacy doesn't exist")
        );
    }

    #[test]
    fn the_root_has_eac_yml_or_else_is_the_repository_root() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        write(&repo.join("evals/chat/runner.py"), "");
        write(&repo.join(FILE), CHAT);
        let chat = repo.join("evals/chat");
        // Outside a repository, it's the directory eac runs in.
        assert_eq!(Config::load(&chat).unwrap().root, chat);

        fs::create_dir(repo.join(".git")).unwrap();
        let cfg = Config::load(&chat).unwrap();
        assert_eq!(cfg.root, repo);
        assert_eq!(cfg.scope.as_deref(), Some(chat.as_path()));
        assert_eq!(cfg.datasets[0].file, FILE);

        write(&repo.join("evals/eac.yml"), "");
        assert_eq!(Config::load(&chat).unwrap().root, repo.join("evals"));
    }

    #[test]
    fn bad_configs_are_rejected() {
        assert!(err("", &[]).contains("no dataset.yml found under"));
        assert!(err("datasets: []\n", &[(FILE, CHAT)]).contains("unknown field `datasets`"));
        // eac.yml has no offline section: seed caches and agent traces are
        // code on seeds and judges.
        assert!(err("offline:\n  seed_cache_provider: []\n", &[(FILE, CHAT)])
            .contains("unknown field `offline`"));
        assert!(err("plugins: {}\n", &[(FILE, CHAT)]).contains("unknown field `plugins`"));
        let bad = |from: &str, to: &str| err("", &[(FILE, &CHAT.replace(from, to))]);
        assert!(bad("runtime: python\n", "").contains("missing field `runtime`"));
        assert!(bad("runtime: python", "runtime: typescript")
            .contains("\"typescript\" isn't a runtime; expected one of: python"));
        assert!(
            bad("name: chat", "name: Chat-1").contains("names are lowercase letters, digits and _")
        );
        assert!(bad("evals.chat.cases:CASES", "evals/chat/cases.py")
            .contains("isn't a reference to code"));
        assert!(
            bad("./runner.py:Runner", "./missing.py:Runner").contains("missing.py doesn't exist")
        );
        assert!(bad("./runner.py:Runner", "../../../outside.py:Runner").contains("doesn't exist"));
        assert!(bad("  shard_config:", "  sandbox: true\n  shard_config:")
            .contains("unknown field `sandbox`"));
        assert!(bad("  concurrency: 4", "  concurrency: 0")
            .contains("offline.concurrency: must be at least 1"));
        assert!(err("", &[("evals/chat/dataset.yml", "name: chat\nruntime: python\n")])
            .contains("needs an offline or online section"));
        assert!(err("", &[("evals/chat/dataset.yml", "")]).contains("dataset.yml is empty"));
        let again = CHAT.replace("./runner.py", "../chat/runner.py");
        let both = [(FILE, CHAT), ("evals/chat_again/dataset.yml", &again)];
        assert!(err("", &both).contains(
            "evals/chat/dataset.yml and evals/chat_again/dataset.yml both define a dataset named \"chat\""
        ));
        let no_judges = CHAT
            .replace("  judges:\n    - {name: polite, path: \"evals.chat.judges:Polite\"}\n", "");
        assert!(err("", &[(FILE, &no_judges)]).contains("no judges"));
        // Judges are only defined per dataset, and run in its worker.
        assert!(err("online:\n  judges: []\n", &[(FILE, CHAT)]).contains("unknown field `online`"));
        assert!(bad("Polite\"}", "Polite\", runtime: python}").contains("unknown field `runtime`"));
        assert!(bad("  shard_config:", "  agent_trace_provider: []\n  shard_config:")
            .contains("unknown field `agent_trace_provider`"));
    }

    #[test]
    fn env_file_values_are_taken_as_written() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(ENV_FILE);
        write(
            &path,
            "# secrets\nPASSWORD=abc$def\nexport URL=\"postgres://u:p$w0rd@h/db\"\nBRACED=x${UNSET}y\nQUOTE=\"a\\\"b\"\nLINES=\"one\ntwo\"\n",
        );
        let vars = read_env_file(&path).unwrap();
        assert_eq!(vars["PASSWORD"], "abc$def");
        assert_eq!(vars["URL"], "postgres://u:p$w0rd@h/db");
        assert_eq!(vars["BRACED"], "x${UNSET}y");
        assert_eq!(vars["QUOTE"], "a\"b");
        assert_eq!(vars["LINES"], "one\ntwo");
        // Only the file's own variables, not the environment's.
        assert_eq!(vars.len(), 5);
        write(&path, "A=1\nnot an assignment\n");
        let err = format!("{:#}", read_env_file(&path).unwrap_err());
        assert!(err.contains("'not an assignment'"), "{err}");
    }

    #[test]
    fn saved_credentials_are_merged_private_and_ignored() {
        let dir = tempfile::tempdir().unwrap();
        write(&dir.path().join(CONFIG_FILE), "");
        write(&dir.path().join("evals/chat/runner.py"), "");
        write(&dir.path().join(FILE), CHAT);
        let cfg = Config::load(dir.path()).unwrap();
        let tricky = "a \"quoted\" $HOME \\ # value\nsecond line";
        let first = [("A", "old"), ("B", tricky)];
        cfg.save_credentials(&first.map(|(k, v)| (k.to_string(), v.to_string())).into()).unwrap();
        let path =
            cfg.save_credentials(&BTreeMap::from([("A".to_string(), "new".to_string())])).unwrap();

        // A later command loads them, the newest value for each.
        let saved = Config::load(dir.path()).unwrap().credentials_env;
        assert_eq!(saved["A"], "new");
        assert_eq!(saved["B"], tricky);
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let ignore = fs::read_to_string(path.parent().unwrap().join(".gitignore")).unwrap();
        assert!(ignore.lines().any(|l| l == "*"), "{ignore}");
    }

    #[test]
    fn only_python_runtimes_can_be_configured() {
        assert!(load("runtimes:\n  python: {command: [python3]}\n", &[(FILE, CHAT)]).is_ok());
        assert!(err("runtimes:\n  typescript: {command: [node]}\n", &[(FILE, CHAT)])
            .contains("unknown runtime \"typescript\"; expected one of: python"));
    }
}
