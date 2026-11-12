//! Sets up each fixture once, reuses cached ones, and tears down and prunes
//! them.

use std::collections::{BTreeMap, HashSet};

use anyhow::{bail, Result};
use serde_json::Value;

use crate::eac::{read_seed_cache, seed_id, write_seed_cache, Dataset, Engine, Manifest, SeedEntry, Seeds};
use crate::schema::{Case, Handle, Seed, SeedSetupParams, SeedSetupResult, SeedTeardownParams};

impl Engine {
    /// Sets up each distinct fixture once. Cached seeds come from the local
    /// seed cache, then the seed cache providers, before being set up afresh.
    pub fn seed(&mut self, m: &Manifest) -> Result<Seeds> {
        let artifacts = self.cfg.artifacts.clone();
        let mut cache = read_seed_cache(&artifacts)?;
        let mut out = Seeds::default();
        for d in &m.datasets {
            for seed in d.cases.iter().flat_map(|c| &c.seeds) {
                let id = seed_id(&d.runtime, seed);
                if out.seeds.contains_key(&id) {
                    continue;
                }
                let short: String = seed.key.chars().take(8).collect();
                if seed.cache {
                    if let Some(entry) = cache.seeds.get(&id) {
                        info!("{} ({short}) cached", seed.name);
                        out.seeds.insert(id, entry.clone());
                        continue;
                    }
                    if let Some((handle, from)) = self.providers.cache_get(&d.name, seed)? {
                        info!("{} ({short}) from {from}", seed.name);
                        let entry = new_entry(d, seed, handle);
                        cache.seeds.insert(id.clone(), entry.clone());
                        write_seed_cache(&artifacts, &cache)?;
                        out.seeds.insert(id, entry);
                        continue;
                    }
                }

                info!(
                    "{} ({short}){}",
                    seed.name,
                    if seed.cache { "" } else { " uncached" }
                );
                let params = SeedSetupParams {
                    dataset: &d.code,
                    seed,
                };
                let res =
                    self.call::<SeedSetupResult>(&d.runtime, "seed.setup", params);
                let res = match res {
                    Ok(res) => res,
                    Err(e) => {
                        // Don't leak the uncached seeds this run already set up.
                        let fresh: Vec<SeedEntry> =
                            out.seeds.values().filter(|e| !e.cached).cloned().collect();
                        let _ = self.teardown(&fresh);
                        return Err(e.context(format!("seeding {}", seed.name)));
                    }
                };
                let entry = new_entry(d, seed, res.handle);
                if seed.cache {
                    // Saved straight away, so a later failure can't lose track of it.
                    cache.seeds.insert(id.clone(), entry.clone());
                    write_seed_cache(&artifacts, &cache)?;
                    self.providers.cache_put(&entry);
                }
                out.seeds.insert(id, entry);
            }
        }
        if out.seeds.is_empty() {
            detail!("no seeds");
        }
        Ok(out)
    }

    /// Best effort. One failure doesn't stop the rest.
    pub fn teardown<'a>(&mut self, entries: impl IntoIterator<Item = &'a SeedEntry>) -> Result<()> {
        let mut first_err = None;
        for entry in entries {
            match self.teardown_one(entry) {
                Ok(()) => detail!("tore down {}", entry.seed.name),
                Err(e) => {
                    warning!("tearing down {}: {e:#}", entry.seed.name);
                    first_err.get_or_insert(e);
                }
            }
        }
        first_err.map_or(Ok(()), Err)
    }

    fn teardown_one(&mut self, entry: &SeedEntry) -> Result<()> {
        let params = SeedTeardownParams {
            dataset: &entry.code,
            seed: &entry.seed,
            handle: &entry.handle,
        };
        self.call::<Value>(&entry.runtime, "seed.teardown", params)?;
        Ok(())
    }

    /// Tears down cached seeds whose ids aren't in `used`, or all of them if
    /// `used` is None. Covers the local seed cache and the seed cache
    /// providers. Seeds that fail to tear down stay cached. Returns how many
    /// were removed.
    pub fn prune(&mut self, used: Option<&HashSet<String>>) -> Result<usize> {
        let artifacts = self.cfg.artifacts.clone();
        let mut cache = read_seed_cache(&artifacts)?;
        let unused = |id: &String| used.is_none_or(|used| !used.contains(id));
        // Listing calls the seed cache providers, so their credentials are
        // checked first, with what tearing down the local seeds needs.
        let local = cache.seeds.iter().filter(|(id, _)| unused(id));
        self.check_prune_credentials(local.map(|(_, e)| e))?;
        // The providers also have seeds other machines set up.
        let mut candidates = cache.seeds.clone();
        for entry in self.providers.cache_list()? {
            candidates
                .entry(seed_id(&entry.runtime, &entry.seed))
                .or_insert(entry);
        }
        candidates.retain(|id, _| unused(id));
        let listed = candidates.iter().filter(|(id, _)| !cache.seeds.contains_key(*id));
        self.check_seed_credentials(listed.map(|(_, e)| e))?;
        let mut first_err = None;
        let mut removed = 0;
        for (id, entry) in candidates {
            if let Err(e) = self.teardown_one(&entry) {
                warning!("tearing down {}: {e:#}", entry.seed.name);
                first_err.get_or_insert(e);
                continue;
            }
            detail!("tore down {} ({})", entry.seed.name, entry.dataset);
            cache.seeds.remove(&id);
            removed += 1;
            self.providers.cache_delete(&entry);
        }
        write_seed_cache(&artifacts, &cache)?;
        first_err.map_or(Ok(removed), Err)
    }
}

fn new_entry(d: &Dataset, seed: &Seed, handle: Handle) -> SeedEntry {
    SeedEntry {
        seed: seed.clone(),
        runtime: d.runtime.clone(),
        dataset: d.name.clone(),
        code: d.code.clone(),
        handle,
        cached: seed.cache,
    }
}

/// The case's seed handles by seed name. Executing needs every one, but
/// judging makes do with what the run has.
pub(super) fn handles_for<'a>(
    seeds: &'a Seeds,
    d: &Dataset,
    c: &'a Case,
    required: bool,
) -> Result<BTreeMap<&'a str, &'a Handle>> {
    let mut handles = BTreeMap::new();
    for seed in &c.seeds {
        match seeds.seeds.get(&seed_id(&d.runtime, seed)) {
            Some(entry) => {
                handles.insert(seed.name.as_str(), &entry.handle);
            }
            None if required => bail!(
                "case {}/{} needs seed {:?} but it is missing from seeds.json: run 'eac offline seed' first",
                d.name,
                c.name,
                seed.name
            ),
            None => {}
        }
    }
    Ok(handles)
}
