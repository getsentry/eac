//! Provider processes start on first use and must declare their kind before
//! they're called.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;

use anyhow::{bail, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::eac::report;
use crate::eac::{Config, Provider, ProviderKind};
use crate::schema::{Credential, Mode};
use crate::worker::Worker;

/// Starts each provider on first use and closes them on drop.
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

    /// Starts every provider in eac.yml and dataset.yml that a run in mode can
    /// use, so a misconfigured one fails before the run starts. Each provider
    /// that's off says why once.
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

    /// What the dataset's providers of kind need, with the runtime each runs
    /// in. Starts them, since each declares its credentials when ready.
    pub fn credentials(
        &mut self,
        kind: ProviderKind,
        mode: Mode,
        dataset: &str,
    ) -> Result<Vec<(String, Credential)>> {
        let cfg = Rc::clone(&self.cfg);
        self.declared(on(cfg.providers(kind, mode, dataset)))
    }

    /// What every provider of kind in mode needs, across eac.yml and all
    /// dataset.yml files.
    pub fn all_credentials(
        &mut self,
        kind: ProviderKind,
        mode: Mode,
    ) -> Result<Vec<(String, Credential)>> {
        let cfg = Rc::clone(&self.cfg);
        let all: Vec<Provider> = cfg.all_providers(kind, mode).into_iter().cloned().collect();
        self.declared(on(&all))
    }

    fn declared(&mut self, providers: Vec<Provider>) -> Result<Vec<(String, Credential)>> {
        let mut out = Vec::new();
        for p in providers {
            self.require(&p)?;
            let worker = self.process(&p)?;
            out.extend(worker.credentials().iter().map(|c| (p.runtime.clone(), c.clone())));
        }
        Ok(out)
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

pub(super) fn on(providers: &[Provider]) -> Vec<Provider> {
    providers.iter().filter(|p| p.off.is_none()).cloned().collect()
}
