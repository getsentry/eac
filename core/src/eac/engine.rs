use std::collections::{BTreeMap, HashMap};
use std::thread;

use anyhow::Result;
use serde::de::DeserializeOwned;
use serde::Serialize;

use super::{Config, Dataset};
use crate::worker::Worker;

/// Runs the phases on each runtime's SDK workers, starting them on first use
/// and closing them on drop.
pub struct Engine {
    pub(super) cfg: Config,
    /// From --concurrency, overrides every dataset's setting.
    concurrency: Option<usize>,
    /// Each runtime's workers, in the order they started.
    workers: HashMap<String, Vec<Worker>>,
}

impl Engine {
    pub fn new(cfg: Config) -> Engine {
        Engine { cfg, concurrency: None, workers: HashMap::new() }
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
        let configured = self.cfg.datasets.iter().find(|c| c.name == d.name);
        let configured = configured.and_then(|c| c.concurrency(d.code.mode));
        let n = self.concurrency.or(configured).unwrap_or(1);
        n.min(d.cases.len()).max(1)
    }

    /// The runtime's first n workers, starting the ones it doesn't have yet.
    pub(super) fn workers(&mut self, runtime: &str, n: usize) -> Result<&mut [Worker]> {
        let workers = self.workers.entry(runtime.to_string()).or_default();
        while workers.len() < n {
            let label = match workers.len() {
                0 => format!("{runtime} worker"),
                i => format!("{runtime} worker {}", i + 1),
            };
            detail!("starting {label}");
            workers.push(Worker::spawn(&label, self.cfg.worker_command(runtime)?)?);
        }
        Ok(&mut workers[..n])
    }

    /// Calls the runtime's first worker. Used for everything except running
    /// and judging cases, which spread over several.
    pub(super) fn call<T: DeserializeOwned + Default>(
        &mut self,
        runtime: &str,
        method: &str,
        params: impl Serialize,
    ) -> Result<T> {
        self.workers(runtime, 1)?[0].call(method, params)
    }

    /// Gives every process started from now on what a login returned, and
    /// closes the running ones so they restart with it.
    pub(super) fn add_login_env(&mut self, env: BTreeMap<String, String>) {
        self.cfg.credentials_env.extend(env);
        self.close_workers();
    }

    /// Closes workers in parallel so slow exits don't add up.
    fn close_workers(&mut self) {
        thread::scope(|s| {
            for worker in self.workers.drain().flat_map(|(_, workers)| workers) {
                s.spawn(move || drop(worker));
            }
        });
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.close_workers();
    }
}
