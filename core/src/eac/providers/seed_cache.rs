//! Seed cache providers, which share cached seeds between machines. The local
//! seed cache, <artifacts>/seed-cache.json, is the engine's.

use anyhow::{Context, Result};
use serde_json::Value;

use super::processes::{on, Providers};
use crate::eac::{seed_id, Provider, ProviderKind, SeedEntry, DATASET_FILE};
use crate::schema::{
    Handle, Mode, Seed, SeedCacheGetResult, SeedCacheListParams, SeedCacheListResult,
    SeedCacheParams,
};
use crate::worker::Interrupted;

impl Providers {
    /// The seed cache providers a dataset uses that are on.
    fn seed_caches(&self, dataset: &str) -> Vec<Provider> {
        on(self.cfg.providers(ProviderKind::SeedCache, Mode::Offline, dataset))
    }

    /// Every seed cache provider that's on, for finding and forgetting seeds
    /// across datasets.
    fn all_seed_caches(&self) -> Vec<Provider> {
        let all = self.cfg.all_providers(ProviderKind::SeedCache, Mode::Offline);
        all.into_iter().filter(|p| p.off.is_none()).cloned().collect()
    }

    /// The first handle a seed cache provider has for the seed, and which
    /// provider had it. A provider that fails is skipped with a warning.
    pub fn cache_get(&mut self, dataset: &str, seed: &Seed) -> Result<Option<(Handle, String)>> {
        for p in self.seed_caches(dataset) {
            let params = SeedCacheParams {
                dataset,
                seed,
                handle: None,
            };
            match self.call::<SeedCacheGetResult>(&p, "seed_cache.get", params) {
                Ok(SeedCacheGetResult {
                    handle: Some(handle),
                }) => return Ok(Some((handle, p.label()))),
                Ok(_) => {}
                Err(e) if e.is::<Interrupted>() => return Err(e),
                Err(e) => warning!("reading {} from {}: {e:#}", seed.name, p.label()),
            }
        }
        Ok(None)
    }

    /// Saves the seed to every seed cache provider its dataset uses; failures
    /// are warnings.
    pub fn cache_put(&mut self, entry: &SeedEntry) {
        for p in self.seed_caches(&entry.dataset) {
            let params = SeedCacheParams {
                dataset: &entry.dataset,
                seed: &entry.seed,
                handle: Some(&entry.handle),
            };
            if let Err(e) = self.call::<Value>(&p, "seed_cache.put", params) {
                warning!("saving {} to {}: {e:#}", entry.seed.name, p.label());
            }
        }
    }

    /// Every seed the seed cache providers have, as entries the CLI can tear
    /// down. Seeds of a dataset no dataset.yml defines anymore are left alone.
    pub fn cache_list(&mut self) -> Result<Vec<SeedEntry>> {
        let mut entries: Vec<SeedEntry> = Vec::new();
        for p in self.all_seed_caches() {
            let res: SeedCacheListResult = self
                .call(&p, "seed_cache.list", SeedCacheListParams {})
                .with_context(|| format!("listing {}", p.label()))?;
            for cached in res.seeds {
                let Some(d) = self
                    .cfg
                    .offline
                    .datasets
                    .iter()
                    .find(|d| d.name == cached.dataset)
                else {
                    warning!(
                        "{} has {} for dataset {:?}, which no {DATASET_FILE} defines offline; leaving it",
                        p.label(),
                        cached.seed.name,
                        cached.dataset
                    );
                    continue;
                };
                let entry = SeedEntry {
                    runtime: d.runtime.clone(),
                    code: d.code(),
                    dataset: cached.dataset,
                    seed: cached.seed,
                    handle: cached.handle,
                    cached: true,
                };
                let id = seed_id(&entry.runtime, &entry.seed);
                if !entries
                    .iter()
                    .any(|e| seed_id(&e.runtime, &e.seed) == id && e.dataset == entry.dataset)
                {
                    entries.push(entry);
                }
            }
        }
        Ok(entries)
    }

    /// Forgets the seed in every seed cache provider; failures are warnings.
    /// Forgetting a seed a provider doesn't have is a no-op.
    pub fn cache_delete(&mut self, entry: &SeedEntry) {
        for p in self.all_seed_caches() {
            let params = SeedCacheParams {
                dataset: &entry.dataset,
                seed: &entry.seed,
                handle: None,
            };
            if let Err(e) = self.call::<Value>(&p, "seed_cache.delete", params) {
                warning!("removing {} from {}: {e:#}", entry.seed.name, p.label());
            }
        }
    }
}
