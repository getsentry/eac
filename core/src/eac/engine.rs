//! The engine owns the config, each runtime's SDK workers and the providers.
//! Each phase adds its methods in phases/.

use std::collections::{BTreeMap, HashMap};
use std::rc::Rc;
use std::sync::atomic::AtomicBool;
use std::thread;

use anyhow::Result;
use serde::de::DeserializeOwned;
use serde::Serialize;

use super::providers::Providers;
use super::report;
use super::{Config, Dataset};
use crate::schema::Mode;
use crate::worker::Worker;

/// Starts each worker and provider on first use and closes them on drop.
pub struct Engine {
    pub(super) cancel: &'static AtomicBool,
    pub(super) cfg: Rc<Config>,
    pub(super) workers: Workers,
    pub(super) providers: Providers,
    /// From --concurrency. Overrides every dataset's setting.
    concurrency: Option<usize>,
}

impl Engine {
    pub fn new(cfg: Config, cancel: &'static AtomicBool) -> Engine {
        let cfg = Rc::new(cfg);
        Engine {
            cancel,
            providers: Providers::new(Rc::clone(&cfg), cancel),
            workers: Workers::new(Rc::clone(&cfg), cancel),
            cfg,
            concurrency: None,
        }
    }

    /// Gives every process started from now on what a login returned, and
    /// closes the running ones so they restart with it.
    pub(super) fn add_login_env(&mut self, env: BTreeMap<String, String>) {
        let mut cfg = (*self.cfg).clone();
        cfg.credentials_env.extend(env);
        self.cfg = Rc::new(cfg);
        self.workers = Workers::new(Rc::clone(&self.cfg), self.cancel);
        self.providers = Providers::new(Rc::clone(&self.cfg), self.cancel);
    }

    pub fn config(&self) -> &Config {
        &self.cfg
    }

    /// Runs every dataset's cases n at a time, overriding dataset.yml.
    pub fn set_concurrency(&mut self, n: Option<usize>) {
        self.concurrency = n;
    }

    /// How many of d's cases run at once. --concurrency wins over dataset.yml's
    /// setting for the run's mode, and either is capped at the case count.
    pub(super) fn concurrency(&self, d: &Dataset) -> usize {
        let configured = match d.code.mode {
            Mode::Offline => (self.cfg.offline.datasets.iter())
                .find(|o| o.name == d.name)
                .map(|o| o.concurrency),
            Mode::Online => (self.cfg.online.datasets.iter())
                .find(|o| o.name == d.name)
                .map(|o| o.concurrency),
        };
        let n = self.concurrency.or(configured).unwrap_or(1);
        n.min(d.cases.len()).max(1)
    }

    /// Calls the runtime's first worker. Used for everything except running
    /// and judging cases.
    pub(super) fn call<T: DeserializeOwned + Default>(
        &mut self,
        runtime: &str,
        method: &str,
        params: impl Serialize,
    ) -> Result<T> {
        let cancel = self.cancel;
        self.workers.first(runtime, 1)?[0].call(cancel, method, params)
    }

    /// Starts every provider a run in mode can use, so a misconfigured one
    /// fails before the run starts.
    pub fn check_providers(&mut self, mode: Mode, uploading: bool) -> Result<()> {
        self.providers.check(mode, uploading)
    }
}

/// Each runtime's SDK workers. The first answers most calls, and phases run
/// cases on as many as the dataset's concurrency.
pub struct Workers {
    cancel: &'static AtomicBool,
    cfg: Rc<Config>,
    /// In the order they started.
    by_runtime: HashMap<String, Vec<Worker>>,
}

impl Workers {
    fn new(cfg: Rc<Config>, cancel: &'static AtomicBool) -> Workers {
        Workers {
            cancel,
            cfg,
            by_runtime: HashMap::new(),
        }
    }

    /// The runtime's first n workers, starting the ones it doesn't have yet.
    pub(super) fn first(&mut self, runtime: &str, n: usize) -> Result<&mut [Worker]> {
        let workers = self.by_runtime.entry(runtime.to_string()).or_default();
        while workers.len() < n {
            let label = match workers.len() {
                0 => format!("{runtime} worker"),
                i => format!("{runtime} worker {}", i + 1),
            };
            let cmd = self.cfg.worker_command(runtime)?;
            detail!("starting {label}");
            let worker =
                Worker::spawn(&label, cmd, &self.cfg.root, report::worker_log, self.cancel)?;
            workers.push(worker);
        }
        Ok(&mut workers[..n])
    }
}

impl Drop for Workers {
    /// Closes workers in parallel so slow exits don't add up.
    fn drop(&mut self) {
        thread::scope(|s| {
            for worker in self.by_runtime.drain().flat_map(|(_, workers)| workers) {
                s.spawn(move || drop(worker));
            }
        });
    }
}
