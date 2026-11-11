//! Provider entries, in eac.yml and dataset.yml: what each is, how it's
//! checked, and which ones a dataset uses. `eac::providers` calls them.

use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::Value;

use super::paths::resolve_ref;
use super::runtime::entry_runtime;
use super::loader::Loader;
use super::project::Config;
use crate::schema::{capability, Mode, Object};

/// What a provider does, which picks the methods eac sends it.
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

/// A provider entry: code eac runs in its own process, in a runtime's worker
/// environment.
#[derive(Clone, Debug)]
pub struct Provider {
    pub kind: ProviderKind,
    /// The provider class, or a configured instance, as a reference relative
    /// to root.
    pub path: String,
    pub runtime: String,
    /// `config` with its ${VAR}s read, passed to the class's constructor.
    pub config: Object,
    /// Why it is off: a ${VAR} its config needs isn't set.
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
    /// Required in eac.yml; a dataset.yml's providers run in its runtime.
    #[serde(default)]
    runtime: Option<String>,
    #[serde(default)]
    config: Object,
}

impl Config {
    /// The providers of kind a dataset uses: its dataset.yml's, else
    /// eac.yml's for its mode.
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

    /// Every provider of kind in mode, from eac.yml and every dataset.yml,
    /// each once.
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
    /// Checked provider entries of kind, with their config's ${VAR}s read.
    /// `dir` is what their ./file references are relative to.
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
                match self
                    .interpolate(value)
                    .with_context(|| format!("{}: config.{key}", p.path))?
                {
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
