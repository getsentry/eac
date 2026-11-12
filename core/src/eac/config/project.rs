//! Loading the project config and selecting datasets by name or directory.

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, bail, Context, Result};

use super::dataset_yml::{find_dataset_files, OfflineDataset, OnlineDataset};
use super::eac_yml::File;
use super::loader::{read_yaml, Loader};
use super::paths::{clean, relative};
use super::provider::{Provider, ProviderKind};
use super::runtime::{Runtime, RUNTIMES};

pub const CONFIG_FILE: &str = "eac.yml";

/// A dataset's definition, in the folder with its code. eac finds every one
/// under the project root.
pub const DATASET_FILE: &str = "dataset.yml";

/// Read next to eac.yml, for ${VAR}s and the environment of the processes eac
/// starts. The real environment wins.
pub const ENV_FILE: &str = ".env";

/// In the artifacts directory: what logging in to credentials returned, which
/// later commands load. Its directory has a .gitignore of its own, so nothing
/// in it is committed wherever the artifacts directory is.
pub const SAVED_CREDENTIALS: &str = "credentials/saved.json";

#[derive(Clone, Debug)]
pub struct Config {
    /// The directory eac.yml was found in; paths resolve against it.
    pub root: PathBuf,
    pub artifacts: PathBuf,
    /// The directory eac was pointed at, if below root. Commands default to
    /// the datasets under it.
    pub scope: Option<PathBuf>,
    pub runtimes: BTreeMap<String, Runtime>,
    pub offline: Offline,
    pub online: Online,
    /// From ENV_FILE, for the variables the environment doesn't set.
    pub env_file: BTreeMap<String, String>,
    /// What logging in to credentials returned, from SAVED_CREDENTIALS and
    /// this command. It wins over the environment and ENV_FILE, which may hold
    /// stale values, since each was checked when saved.
    pub credentials_env: BTreeMap<String, String>,
}

/// The datasets that run offline, and eac.yml's `offline` providers.
#[derive(Clone, Debug, Default)]
pub struct Offline {
    pub datasets: Vec<OfflineDataset>,
    pub seed_cache_provider: Vec<Provider>,
    pub agent_trace_provider: Vec<Provider>,
    pub result_upload_provider: Vec<Provider>,
}

/// The datasets that run online, and eac.yml's `online` providers.
#[derive(Clone, Debug, Default)]
pub struct Online {
    pub datasets: Vec<OnlineDataset>,
    pub agent_trace_provider: Vec<Provider>,
    pub result_upload_provider: Vec<Provider>,
}

impl Config {
    /// Finds eac.yml in dir or the nearest parent, and the dataset.yml files
    /// under it.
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

        let file: File = read_yaml(&path)?.unwrap_or_default();
        let root = path.parent().expect("eac.yml has a parent").to_path_buf();
        let artifacts = clean(&root.join(file.artifacts.as_deref().unwrap_or(".eac")));
        let mut skip = vec![artifacts.clone()];
        for p in &file.exclude {
            let excluded = clean(&root.join(p));
            if !excluded.exists() {
                return Err(at(anyhow!("exclude: {p} doesn't exist")));
            }
            skip.push(excluded);
        }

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
        let env_file = read_env_file(&root.join(ENV_FILE))?;
        let credentials_env = read_saved_credentials(&artifacts.join(SAVED_CREDENTIALS))?;
        let loader = Loader {
            root: &root,
            env_file: &env_file,
            credentials: &credentials_env,
        };
        let shared_judges = loader
            .judges(file.online.judges, &root, None)
            .context("online.judges")
            .map_err(at)?;
        let check = |kind, entries, key: &str| {
            loader
                .providers(kind, entries, &root, None)
                .with_context(|| key.to_string())
                .map_err(at)
        };
        let mut offline = Offline {
            datasets: vec![],
            seed_cache_provider: check(
                ProviderKind::SeedCache,
                file.offline.seed_cache_provider,
                "offline.seed_cache_provider",
            )?,
            agent_trace_provider: check(
                ProviderKind::AgentTrace,
                file.offline.agent_trace_provider,
                "offline.agent_trace_provider",
            )?,
            result_upload_provider: check(
                ProviderKind::ResultUpload,
                file.offline.result_upload_provider,
                "offline.result_upload_provider",
            )?,
        };
        let mut online = Online {
            datasets: vec![],
            agent_trace_provider: check(
                ProviderKind::AgentTrace,
                file.online.agent_trace_provider,
                "online.agent_trace_provider",
            )?,
            result_upload_provider: check(
                ProviderKind::ResultUpload,
                file.online.result_upload_provider,
                "online.result_upload_provider",
            )?,
        };

        let files = find_dataset_files(&root, &skip)?;
        if files.is_empty() {
            bail!(
                "no {DATASET_FILE} found under {}; give each dataset one in its folder, e.g.\n\n  \
                 name: chat\n  runtime: python\n  offline:\n    runner: ./runner.py:ChatRunner\n    \
                 cases: ./cases.py:CASES",
                root.display()
            );
        }
        let mut defined: HashMap<String, String> = HashMap::new();
        for dataset_file in files {
            let rel = relative(&root, &dataset_file);
            let (o, n) = loader
                .dataset(&dataset_file, &rel, &shared_judges)
                .with_context(|| dataset_file.display().to_string())?;
            let name = o.as_ref().map(|d| &d.name).or(n.as_ref().map(|d| &d.name));
            if let Some(name) = name {
                if let Some(other) = defined.insert(name.clone(), rel.clone()) {
                    bail!("{other} and {rel} both define a dataset named {name:?}");
                }
            }
            offline.datasets.extend(o);
            online.datasets.extend(n);
        }
        let scope = (start != root && start.starts_with(&root)).then_some(start);

        Ok(Config {
            root,
            artifacts,
            scope,
            runtimes: file.runtimes,
            offline,
            online,
            env_file,
            credentials_env,
        })
    }

    /// Picks offline datasets by name. With no names, picks those under the
    /// scope directory, or all of them if none are.
    pub fn select_offline(&self, names: &[String]) -> Result<Vec<OfflineDataset>> {
        let datasets = &self.offline.datasets;
        self.select(datasets, names, "offline", |d| (&d.name, &d.file))
    }

    pub fn select_online(&self, names: &[String]) -> Result<Vec<OnlineDataset>> {
        let datasets = &self.online.datasets;
        self.select(datasets, names, "online", |d| (&d.name, &d.file))
    }

    /// Both modes' datasets, for commands that show them all. A name only
    /// needs to be defined in one of them.
    pub fn select_all(&self, names: &[String]) -> Result<(Vec<OfflineDataset>, Vec<OnlineDataset>)> {
        let known = |name: &String| {
            self.offline.datasets.iter().any(|d| &d.name == name)
                || self.online.datasets.iter().any(|d| &d.name == name)
        };
        if let Some(unknown) = names.iter().find(|n| !known(n)) {
            let mut all: Vec<&str> = self.offline.datasets.iter().map(|d| d.name.as_str()).collect();
            all.extend(self.online.datasets.iter().map(|d| d.name.as_str()));
            all.sort_unstable();
            all.dedup();
            bail!("unknown dataset {unknown:?}; try one of: {}", all.join(", "));
        }
        let pick = |name: &str| names.is_empty() || names.iter().any(|n| n == name);
        let in_scope = |file: &str| self.in_scope(file);
        let mut offline: Vec<OfflineDataset> = (self.offline.datasets.iter())
            .filter(|d| pick(&d.name))
            .cloned()
            .collect();
        let mut online: Vec<OnlineDataset> = (self.online.datasets.iter())
            .filter(|d| pick(&d.name))
            .cloned()
            .collect();
        if names.is_empty() && self.scope.is_some() {
            let scoped = |o: &[OfflineDataset], n: &[OnlineDataset]| {
                o.iter().any(|d| in_scope(&d.file)) || n.iter().any(|d| in_scope(&d.file))
            };
            if scoped(&offline, &online) {
                offline.retain(|d| in_scope(&d.file));
                online.retain(|d| in_scope(&d.file));
            }
        }
        Ok((offline, online))
    }

    fn select<D: Clone>(
        &self,
        datasets: &[D],
        names: &[String],
        mode: &str,
        key: impl Fn(&D) -> (&String, &String),
    ) -> Result<Vec<D>> {
        if names.is_empty() {
            if self.scope.is_some() {
                let under: Vec<D> = (datasets.iter())
                    .filter(|d| self.in_scope(key(d).1))
                    .cloned()
                    .collect();
                if !under.is_empty() {
                    return Ok(under);
                }
            }
            return Ok(datasets.to_vec());
        }
        let mut out: Vec<D> = Vec::new();
        for want in names {
            let Some(d) = datasets.iter().find(|d| key(d).0 == want) else {
                let known: Vec<&str> = datasets.iter().map(|d| key(d).0.as_str()).collect();
                let known = if known.is_empty() {
                    "(none)".to_string()
                } else {
                    known.join(", ")
                };
                bail!("unknown {mode} dataset {want:?}; try one of: {known}");
            };
            if !out.iter().any(|o| key(o).0 == want) {
                out.push(d.clone());
            }
        }
        Ok(out)
    }

    /// Whether a dataset.yml, relative to root, is under the scope directory.
    fn in_scope(&self, file: &str) -> bool {
        self.scope
            .as_ref()
            .is_none_or(|scope| self.root.join(file).starts_with(scope))
    }
}

impl Config {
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
            fs::write(&ignore, "# Written by eac. These are credentials, so none are committed.\n*\n")
                .with_context(|| ignore.display().to_string())?;
        }
        let mut saved = read_saved_credentials(&path)?;
        saved.extend(vars.iter().map(|(k, v)| (k.clone(), v.clone())));
        let mut file = tempfile::NamedTempFile::new_in(dir).with_context(at)?;
        serde_json::to_writer_pretty(&mut file, &saved).with_context(at)?;
        file.persist(&path).map_err(|e| e.error).with_context(at)?;
        Ok(path)
    }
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

    use super::*;
    use crate::eac::Sharding;
    use crate::schema::Mode;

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
        let d = &cfg.offline.datasets[0];
        assert_eq!((d.name.as_str(), d.file.as_str()), ("chat", "evals/chat/dataset.yml"));
        assert_eq!(d.agent.as_deref(), Some("chat_agent"));
        // ./ references are relative to the dataset.yml, and become relative
        // to the project root, where workers run.
        assert_eq!(d.runner, "./evals/chat/runner.py:Runner");
        assert_eq!(d.cases, "evals.chat.cases:CASES");
        assert_eq!(d.shard_config, Sharding { cases_per_shard: 2, max_shards: 8 });
        assert_eq!(d.concurrency, 4);
        // A section that doesn't say runs one case at a time.
        assert_eq!(cfg.online.datasets[0].concurrency, 1);
        assert_eq!(d.comparisons[0].judges, ["matches"]);
        assert_eq!(cfg.online.datasets[0].runner, "./evals/chat/runner.py:Prod");

        assert_eq!(cfg.select_offline(&["chat".into(), "chat".into()]).unwrap().len(), 1);
        assert!(format!("{:#}", cfg.select_offline(&["nope".into()]).unwrap_err())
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
        assert_eq!(cfg.offline.datasets.len(), 1);
    }

    #[test]
    fn excluded_folders_and_files_are_not_searched() {
        let search = [
            (FILE, CHAT),
            ("legacy/chat/dataset.yml", "name: chat\nagent: theirs\n"),
            ("evals/old/dataset.yml", "not: yaml we read"),
        ];
        let cfg = load("exclude: [legacy/, ./evals/old/dataset.yml]\n", &search).unwrap();
        assert_eq!(cfg.offline.datasets.len(), 1);
        assert!(err("exclude: [legacy]\n", &[(FILE, CHAT)]).contains("exclude: legacy doesn't exist"));
    }

    #[test]
    fn online_datasets_offer_their_judges_then_the_shared_ones() {
        let cfg = load(
            "online:\n  judges:\n    - {name: llm_judge, path: \"eac.judges:LlmJudge\", runtime: python}\n    - {name: polite, path: \"eac.judges:Polite\", runtime: python}\n",
            &[(FILE, CHAT)],
        )
        .unwrap();
        let judges: Vec<(&str, &str)> = (cfg.online.datasets[0].judges.iter())
            .map(|j| (j.name.as_str(), j.path.as_str()))
            .collect();
        assert_eq!(judges, [("polite", "evals.chat.judges:Polite"), ("llm_judge", "eac.judges:LlmJudge")]);
    }

    #[test]
    fn providers_read_variables_and_are_off_without_them() {
        std::env::set_var("EAC_CONFIG_TEST_TOKEN", "t0k");
        let cfg = load(
            "
offline:
  seed_cache_provider:
    - path: eac.providers.gcs:GCSSeedCacheProvider
      runtime: python
      config: {bucket: \"gs://${FROM_ENV_FILE}\", token: \"${EAC_CONFIG_TEST_TOKEN}\", region: \"${EAC_CONFIG_TEST_UNSET:-us}\", saved: \"${EAC_CONFIG_TEST_SAVED}\"}
  result_upload_provider:
    - path: eac.providers.sentry_evals:Upload
      runtime: python
      config: {token: \"${EAC_CONFIG_TEST_UNSET}\"}
",
            &[
                (FILE, CHAT),
                (".eac/credentials/saved.json", r#"{"EAC_CONFIG_TEST_SAVED": "logged in"}"#),
            ],
        )
        .unwrap();
        let cache = &cfg.offline.seed_cache_provider[0];
        assert_eq!(cache.kind, ProviderKind::SeedCache);
        assert_eq!(cache.config["bucket"], "gs://file value");
        assert_eq!(cache.config["token"], "t0k");
        assert_eq!(cache.config["region"], "us");
        assert_eq!(cache.config["saved"], "logged in");
        assert_eq!(cache.off, None);
        let upload = &cfg.offline.result_upload_provider[0];
        assert_eq!(upload.off.as_deref(), Some("EAC_CONFIG_TEST_UNSET isn't set"));
    }

    #[test]
    fn a_dataset_can_replace_any_of_its_modes_providers() {
        let eac_yml = "
offline:
  seed_cache_provider:
    - {path: \"eac.providers.gcs:Cache\", runtime: python}
  agent_trace_provider:
    - {path: \"eac.providers.sentry:SentryTraces\", runtime: python}
  result_upload_provider:
    - {path: \"eac.providers.sentry_evals:Upload\", runtime: python}
online:
  result_upload_provider:
    - {path: \"eac.providers.sentry_evals:Upload\", runtime: python}
";
        let own = CHAT
            .replace(
                "  shard_config:",
                "  seed_cache_provider: []\n  result_upload_provider:\n    - path: ./runner.py:Upload\n      config: {team: chat}\n  shard_config:",
            )
            .replace(
                "  runner: ./runner.py:Prod",
                "  runner: ./runner.py:Prod\n  agent_trace_provider:\n    - path: ./runner.py:Traces",
            );
        let other = "name: other\nruntime: python\noffline:\n  runner: ../chat/runner.py:Runner\n  cases: evals.chat.cases:CASES\n";
        let cfg = load(eac_yml, &[(FILE, &own), ("evals/other/dataset.yml", other)]).unwrap();

        let paths = |kind, mode, dataset| -> Vec<String> {
            (cfg.providers(kind, mode, dataset).iter())
                .map(|p| format!("{} {}", p.path, p.runtime))
                .collect()
        };
        // chat replaces two offline kinds, one with nothing, and keeps the third.
        assert!(paths(ProviderKind::SeedCache, Mode::Offline, "chat").is_empty());
        assert_eq!(
            paths(ProviderKind::ResultUpload, Mode::Offline, "chat"),
            ["./evals/chat/runner.py:Upload python"]
        );
        assert_eq!(
            paths(ProviderKind::AgentTrace, Mode::Offline, "chat"),
            ["eac.providers.sentry:SentryTraces python"]
        );
        // Online, it replaces only its agent trace provider.
        assert_eq!(
            paths(ProviderKind::AgentTrace, Mode::Online, "chat"),
            ["./evals/chat/runner.py:Traces python"]
        );
        assert_eq!(
            paths(ProviderKind::ResultUpload, Mode::Online, "chat"),
            ["eac.providers.sentry_evals:Upload python"]
        );
        // A dataset that replaces nothing uses eac.yml's.
        assert_eq!(
            paths(ProviderKind::SeedCache, Mode::Offline, "other"),
            ["eac.providers.gcs:Cache python"]
        );
        assert_eq!(cfg.all_providers(ProviderKind::ResultUpload, Mode::Offline).len(), 2);
        assert_eq!(cfg.all_providers(ProviderKind::SeedCache, Mode::Offline).len(), 1);
        // Online runs have no seeds.
        assert!(err("", &[(FILE, &CHAT.replace("  runner: ./runner.py:Prod", "  runner: ./runner.py:Prod\n  seed_cache_provider: []"))])
            .contains("unknown field `seed_cache_provider`"));
    }

    #[test]
    fn bad_configs_are_rejected() {
        assert!(err("", &[]).contains("no dataset.yml found under"));
        assert!(err("datasets: []\n", &[(FILE, CHAT)]).contains("unknown field `datasets`"));
        assert!(err("offline:\n  datasets: []\n", &[(FILE, CHAT)]).contains("unknown field `datasets`"));
        assert!(err("plugins: {}\n", &[(FILE, CHAT)]).contains("unknown field `plugins`"));
        let bad = |from: &str, to: &str| err("", &[(FILE, &CHAT.replace(from, to))]);
        assert!(bad("runtime: python\n", "").contains("missing field `runtime`"));
        assert!(bad("runtime: python", "runtime: typescript")
            .contains("\"typescript\" isn't a runtime; expected one of: python"));
        assert!(bad("name: chat", "name: Chat-1").contains("names are lowercase letters, digits and _"));
        assert!(bad("evals.chat.cases:CASES", "evals/chat/cases.py").contains("isn't a reference to code"));
        assert!(bad("./runner.py:Runner", "./missing.py:Runner").contains("missing.py doesn't exist"));
        assert!(bad("./runner.py:Runner", "../../../outside.py:Runner").contains("doesn't exist"));
        assert!(bad("  shard_config:", "  sandbox: true\n  shard_config:").contains("unknown field `sandbox`"));
        assert!(bad("  concurrency: 4", "  concurrency: 0").contains("offline.concurrency: must be at least 1"));
        assert!(err("", &[("evals/chat/dataset.yml", "name: chat\nruntime: python\n")])
            .contains("needs an offline or online section"));
        assert!(err("", &[("evals/chat/dataset.yml", "")]).contains("dataset.yml is empty"));
        let again = CHAT.replace("./runner.py", "../chat/runner.py");
        let both = [(FILE, CHAT), ("evals/chat_again/dataset.yml", &again)];
        assert!(err("", &both).contains(
            "evals/chat/dataset.yml and evals/chat_again/dataset.yml both define a dataset named \"chat\""
        ));
        let no_judges = CHAT.replace("  judges:\n    - {name: polite, path: \"evals.chat.judges:Polite\"}\n", "");
        assert!(err("", &[(FILE, &no_judges)]).contains("no judges"));
        assert!(err(
            "offline:\n  seed_cache_provider:\n    - {path: \"eac.providers:Cache\"}\n",
            &[(FILE, CHAT)]
        )
        .contains("runtime is required here"));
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
        cfg.save_credentials(&first.map(|(k, v)| (k.to_string(), v.to_string())).into())
            .unwrap();
        let path = cfg
            .save_credentials(&BTreeMap::from([("A".to_string(), "new".to_string())]))
            .unwrap();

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
