//! Provider entries from eac.yml and dataset.yml. `eac::providers` calls them.

use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::Value;

use super::paths::resolve_ref;
use super::runtime::entry_runtime;
use super::loader::Loader;
use super::project::Config;
use crate::schema::{capability, Mode, Object};

/// Decides which protocol methods eac sends a provider.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    SeedCache,
    AgentTrace,
    ResultUpload,
}

impl ProviderKind {
    /// Its key in eac.yml and dataset.yml.
    pub fn key(self) -> &'static str {
        match self {
            ProviderKind::SeedCache => "seed_cache_provider",
            ProviderKind::AgentTrace => "agent_trace_provider",
            ProviderKind::ResultUpload => "result_upload_provider",
        }
    }

    /// The capability its process declares, and the prefix of its methods.
    pub fn capability(self) -> &'static str {
        match self {
            ProviderKind::SeedCache => capability::SEED_CACHE,
            ProviderKind::AgentTrace => capability::AGENT_TRACE,
            ProviderKind::ResultUpload => capability::RESULT_UPLOAD,
        }
    }
}

/// Code eac runs in its own process, in its runtime's worker environment.
#[derive(Clone, Debug)]
pub struct Provider {
    pub kind: ProviderKind,
    /// The provider class, or a configured instance, as a reference relative
    /// to root.
    pub path: String,
    pub runtime: String,
    /// `config` with its ${VAR}s read, passed to the class's constructor.
    pub config: Object,
    /// Set when the provider is off because a ${VAR} in its config isn't set.
    pub off: Option<String>,
}

impl Provider {
    pub fn label(&self) -> String {
        format!("{} {}", self.kind.key(), self.path)
    }

    /// Entries with the same code and config are the same provider, run in
    /// one process.
    pub fn key(&self) -> String {
        format!(
            "{}:{}:{}",
            self.kind.capability(),
            self.path,
            Value::Object(self.config.clone())
        )
    }
}

/// A provider entry as written.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderFile {
    path: String,
    /// Required in eac.yml. In a dataset.yml it defaults to the dataset's runtime.
    #[serde(default)]
    runtime: Option<String>,
    #[serde(default)]
    config: Object,
}

impl Config {
    /// A dataset's providers of kind. Its dataset.yml's override eac.yml's.
    pub fn providers(&self, kind: ProviderKind, mode: Mode, dataset: &str) -> &[Provider] {
        let own = match mode {
            Mode::Offline => (self.offline.datasets.iter())
                .find(|d| d.name == dataset)
                .and_then(|d| d.providers(kind)),
            Mode::Online => (self.online.datasets.iter())
                .find(|d| d.name == dataset)
                .and_then(|d| d.providers(kind)),
        };
        own.unwrap_or_else(|| self.mode_providers(kind, mode))
    }

    /// eac.yml's providers of kind for mode.
    pub fn mode_providers(&self, kind: ProviderKind, mode: Mode) -> &[Provider] {
        match (mode, kind) {
            (Mode::Offline, ProviderKind::SeedCache) => &self.offline.seed_cache_provider,
            (Mode::Offline, ProviderKind::AgentTrace) => &self.offline.agent_trace_provider,
            (Mode::Offline, ProviderKind::ResultUpload) => &self.offline.result_upload_provider,
            (Mode::Online, ProviderKind::SeedCache) => &[],
            (Mode::Online, ProviderKind::AgentTrace) => &self.online.agent_trace_provider,
            (Mode::Online, ProviderKind::ResultUpload) => &self.online.result_upload_provider,
        }
    }

    /// Every distinct provider of kind in mode, across eac.yml and all
    /// dataset.yml files.
    pub fn all_providers(&self, kind: ProviderKind, mode: Mode) -> Vec<&Provider> {
        let overrides: Vec<&[Provider]> = match mode {
            Mode::Offline => (self.offline.datasets.iter())
                .filter_map(|d| d.providers(kind))
                .collect(),
            Mode::Online => (self.online.datasets.iter())
                .filter_map(|d| d.providers(kind))
                .collect(),
        };
        let mut out: Vec<&Provider> = Vec::new();
        for p in self.mode_providers(kind, mode).iter().chain(overrides.into_iter().flatten()) {
            if !out.iter().any(|o| o.key() == p.key()) {
                out.push(p);
            }
        }
        out
    }
}

impl Loader<'_> {
    /// Expands the $VARs, ${VAR}s and ${VAR:-default}s in every string in
    /// value, from the saved credentials, the environment, then .env. An
    /// empty variable counts as unset, and $$ is a literal $. Err names the
    /// first unset variable without a default.
    pub fn interpolate(&self, value: Value) -> Result<Value, String> {
        Ok(match value {
            Value::String(s) => {
                let var = |name: &str| {
                    let value = (self.credentials.get(name).cloned())
                        .or_else(|| std::env::var(name).ok())
                        .or_else(|| self.env_file.get(name).cloned());
                    value.filter(|v| !v.is_empty()).map(Some).ok_or(())
                };
                let expanded = shellexpand::env_with_context(&s, var).map_err(|e| e.var_name)?;
                Value::String(expanded.into_owned())
            }
            Value::Array(items) => Value::Array(
                (items.into_iter())
                    .map(|item| self.interpolate(item))
                    .collect::<Result<_, _>>()?,
            ),
            Value::Object(map) => Value::Object(
                (map.into_iter())
                    .map(|(key, item)| Ok((key, self.interpolate(item)?)))
                    .collect::<Result<_, String>>()?,
            ),
            other => other,
        })
    }

    /// Checks provider entries and expands the ${VAR}s in their config. `dir`
    /// is the base for ./file references.
    pub fn providers(
        &self,
        kind: ProviderKind,
        entries: Vec<ProviderFile>,
        dir: &Path,
        dataset_runtime: Option<&str>,
    ) -> Result<Vec<Provider>> {
        let mut out = Vec::new();
        for p in entries {
            let runtime =
                entry_runtime(p.runtime, dataset_runtime).with_context(|| p.path.clone())?;
            let path = resolve_ref(self.root, dir, &p.path)?;
            let mut off = None;
            let mut config = Object::new();
            for (key, value) in p.config {
                match self.interpolate(value) {
                    Ok(value) => {
                        config.insert(key, value);
                    }
                    Err(var) => {
                        off.get_or_insert(format!("{var} isn't set"));
                    }
                }
            }
            out.push(Provider {
                kind,
                path,
                runtime,
                config,
                off,
            });
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use super::*;

    #[test]
    fn variables_need_a_value_or_a_default() {
        let env_file = BTreeMap::from([
            ("EAC_ENV_TEST_SET".to_string(), "x".to_string()),
            ("EAC_ENV_TEST_EMPTY".to_string(), String::new()),
        ]);
        let loader = Loader {
            root: Path::new("."),
            env_file: &env_file,
            credentials: &BTreeMap::new(),
        };
        let expand = |s: &str| loader.interpolate(Value::String(s.to_string()));
        assert_eq!(expand("a${EAC_ENV_TEST_SET}b"), Ok("axb".into()));
        assert_eq!(expand("$EAC_ENV_TEST_SET/$$"), Ok("x/$".into()));
        assert_eq!(expand("${EAC_ENV_TEST_UNSET:-d}"), Ok("d".into()));
        assert_eq!(expand("${EAC_ENV_TEST_EMPTY:-d}"), Ok("d".into()));
        assert_eq!(expand("${EAC_ENV_TEST_UNSET}"), Err("EAC_ENV_TEST_UNSET".into()));
        assert_eq!(expand("${EAC_ENV_TEST_EMPTY}"), Err("EAC_ENV_TEST_EMPTY".into()));
    }
}
