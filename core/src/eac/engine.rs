//! The engine, which runs the phases. It holds the project's config, an SDK
//! worker for each runtime and the run's providers; each phase adds its
//! methods in phases/.

use std::collections::hash_map::Entry;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};

use anyhow::Result;
use serde::de::DeserializeOwned;
use serde::Serialize;

use super::providers::Providers;
use super::report;
use super::Config;
use crate::schema::Mode;
use crate::worker::{Interrupted, Worker};

/// Runs the phases. It starts each worker and provider on first use and
/// reuses it; dropping the engine closes them.
pub struct Engine {
    cancel: &'static AtomicBool,
    pub(super) cfg: Rc<Config>,
    /// Each runtime's SDK worker, by runtime.
    workers: HashMap<String, Worker>,
    pub(super) providers: Providers,
}

impl Engine {
    pub fn new(cfg: Config, cancel: &'static AtomicBool) -> Engine {
        let cfg = Rc::new(cfg);
        Engine {
            cancel,
            providers: Providers::new(Rc::clone(&cfg), cancel),
            cfg,
            workers: HashMap::new(),
        }
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// The runtime's SDK worker, started on first use.
    fn worker(&mut self, runtime: &str) -> Result<&mut Worker> {
        match self.workers.entry(runtime.to_string()) {
            Entry::Occupied(e) => Ok(e.into_mut()),
            Entry::Vacant(e) => {
                let label = format!("{runtime} worker");
                let cmd = self.cfg.worker_command(runtime)?;
                detail!("starting {label}");
                let worker =
                    Worker::spawn(&label, cmd, &self.cfg.root, report::worker_log, self.cancel)?;
                Ok(e.insert(worker))
            }
        }
    }

    pub(super) fn call<T: DeserializeOwned + Default>(
        &mut self,
        runtime: &str,
        method: &str,
        params: impl Serialize,
    ) -> Result<T> {
        let cancel = self.cancel;
        self.worker(runtime)?.call(cancel, method, params)
    }

    /// Starts every provider a run in mode can use, failing fast on a
    /// misconfigured one rather than midway through the run.
    pub fn check_providers(&mut self, mode: Mode, uploading: bool) -> Result<()> {
        self.providers.check(mode, uploading)
    }

    pub(super) fn check_interrupted(&self) -> Result<()> {
        if self.cancel.load(Ordering::Relaxed) {
            return Err(Interrupted.into());
        }
        Ok(())
    }
}
