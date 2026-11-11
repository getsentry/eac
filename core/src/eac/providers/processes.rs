//! The run's provider processes: each started on first use, checked for the
//! kind it declares, then called.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

use anyhow::{bail, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::eac::report;
use crate::eac::{Config, Provider, ProviderKind};
use crate::schema::Mode;
use crate::worker::Worker;

/// A run's providers. It starts each on first use and reuses it; dropping it
/// closes them.
pub struct Providers {
    cancel: &'static AtomicBool,
    pub(super) cfg: Rc<Config>,
    /// By Provider::key, so entries with the same code and config share one.
    processes: HashMap<String, Worker>,
}

impl Providers {
    pub fn new(cfg: Rc<Config>, cancel: &'static AtomicBool) -> Providers {
        Providers {
            cancel,
            cfg,
            processes: HashMap::new(),
        }
    }

    /// Starts every provider a run in mode can use, from eac.yml and the
    /// dataset.yml files, failing fast on a misconfigured one rather than
    /// midway through the run. Providers that are off say why, once.
    pub fn check(&mut self, mode: Mode, uploading: bool) -> Result<()> {
        let cfg = Rc::clone(&self.cfg);
        let mut kinds = vec![ProviderKind::SeedCache, ProviderKind::AgentTrace];
        if uploading {
            kinds.push(ProviderKind::ResultUpload);
        }
        let mut seen = HashSet::new();
        for kind in kinds {
            for p in cfg.all_providers(kind, mode) {
                if !seen.insert(p.label()) {
                    continue;
                }
                match &p.off {
                    Some(why) => detail!("{} is off: {why}", p.label()),
                    None => self.require(p)?,
                }
            }
        }
        Ok(())
    }

    pub(super) fn call<T: DeserializeOwned + Default>(
        &mut self,
        provider: &Provider,
        method: &str,
        params: impl Serialize,
    ) -> Result<T> {
        self.require(provider)?;
        let cancel = self.cancel;
        self.process(provider)?.call(cancel, method, params)
    }

    /// Starts the provider if needed and fails unless it declared its kind.
    fn require(&mut self, provider: &Provider) -> Result<()> {
        let capability = provider.kind.capability();
        let worker = self.process(provider)?;
        if !worker.capabilities().iter().any(|c| c == capability) {
            let declared = worker.capabilities().join(", ");
            let declared = if declared.is_empty() {
                "nothing".to_string()
            } else {
                declared
            };
            bail!(
                "{} doesn't provide {capability}; it declares {declared}",
                worker.label()
            );
        }
        Ok(())
    }

    fn process(&mut self, provider: &Provider) -> Result<&mut Worker> {
        match self.processes.entry(provider.key()) {
            Entry::Occupied(e) => Ok(e.into_mut()),
            Entry::Vacant(e) => {
                let label = provider.label();
                let cmd = self.cfg.provider_command(provider)?;
                detail!("starting {label}");
                let worker =
                    Worker::spawn(&label, cmd, &self.cfg.root, report::worker_log, self.cancel)?;
                Ok(e.insert(worker))
            }
        }
    }
}

/// The providers that are on.
pub(super) fn on(providers: &[Provider]) -> Vec<Provider> {
    providers.iter().filter(|p| p.off.is_none()).cloned().collect()
}
