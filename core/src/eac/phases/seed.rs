use std::collections::{BTreeMap, HashSet};

use anyhow::{bail, Result};
use serde_json::Value;

use crate::eac::{
    read_seed_cache, seed_id, write_seed_cache, Dataset, Engine, Manifest, SeedEntry, Seeds,
};
use crate::schema::{Case, Object, SeedSetupParams, SeedSetupResult, SeedTeardownParams};

impl Engine {
    /// Sets up every seed the run's cases need, once per seed id. Cached seeds
    /// come from the seed cache when it has them, and are added to it when
    /// it doesn't.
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
                if let Some(entry) = cache.seeds.get(&id).filter(|_| seed.cache) {
                    info!("{} ({short}) cached", seed.name);
                    out.seeds.insert(id, entry.clone());
                    continue;
                }

                info!("{} ({short}){}", seed.name, if seed.cache { "" } else { " uncached" });
                let params = SeedSetupParams { dataset: &d.code, seed };
                let res: SeedSetupResult = match self.call(&d.runtime, "seed.setup", params) {
                    Ok(res) => res,
                    Err(e) => {
                        // Don't leak the uncached seeds this run already set up.
                        let _ = self.teardown(out.seeds.values().filter(|e| !e.cached));
                        return Err(e.context(format!("seeding {}", seed.name)));
                    }
                };
                if res.from_cache {
                    detail!("{} came from its own cache", seed.name);
                }
                let entry = SeedEntry {
                    seed: seed.clone(),
                    runtime: d.runtime.clone(),
                    dataset: d.name.clone(),
                    code: d.code.clone(),
                    seed_results: res.seed_results,
                    cached: seed.cache,
                };
                if seed.cache {
                    // Saved straight away, so a later failure can't lose track of it.
                    cache.seeds.insert(id.clone(), entry.clone());
                    write_seed_cache(&artifacts, &cache)?;
                }
                out.seeds.insert(id, entry);
            }
        }
        if out.seeds.is_empty() {
            detail!("no seeds");
        }
        Ok(out)
    }

    /// Tears down each seed, best effort: one failure doesn't stop the rest,
    /// and the first is returned.
    pub fn teardown<'a>(&mut self, entries: impl IntoIterator<Item = &'a SeedEntry>) -> Result<()> {
        let mut first_err = None;
        for entry in entries {
            if let Err(e) = self.teardown_one(entry) {
                first_err.get_or_insert(e);
            }
        }
        first_err.map_or(Ok(()), Err)
    }

    /// Tears down the locally cached seeds whose ids aren't in `used`, or all
    /// of them if `used` is None. Seeds that fail to tear down stay cached.
    /// Returns how many were removed.
    pub fn prune(&mut self, used: Option<&HashSet<String>>) -> Result<usize> {
        let artifacts = self.cfg.artifacts.clone();
        let mut cache = read_seed_cache(&artifacts)?;
        let mut unused = cache.seeds.clone();
        unused.retain(|id, _| used.is_none_or(|used| !used.contains(id)));
        self.check_seed_credentials(unused.values())?;

        let (mut removed, mut first_err) = (0, None);
        for (id, entry) in unused {
            match self.teardown_one(&entry) {
                Ok(()) => {
                    cache.seeds.remove(&id);
                    removed += 1;
                }
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        write_seed_cache(&artifacts, &cache)?;
        first_err.map_or(Ok(removed), Err)
    }

    fn teardown_one(&mut self, entry: &SeedEntry) -> Result<()> {
        let params = SeedTeardownParams {
            dataset: &entry.code,
            seed: &entry.seed,
            seed_results: &entry.seed_results,
        };
        match self.call::<Value>(&entry.runtime, "seed.teardown", params) {
            Ok(_) => detail!("tore down {} ({})", entry.seed.name, entry.dataset),
            Err(e) => {
                warning!("tearing down {}: {e:#}", entry.seed.name);
                return Err(e);
            }
        }
        Ok(())
    }
}

/// The case's seed results by seed name. Executing needs every one, but
/// judging makes do with what the run has.
pub(super) fn seed_results_for<'a>(
    seeds: &'a Seeds,
    d: &Dataset,
    c: &'a Case,
    required: bool,
) -> Result<BTreeMap<&'a str, &'a Object>> {
    let mut seed_results = BTreeMap::new();
    for seed in &c.seeds {
        match seeds.seeds.get(&seed_id(&d.runtime, seed)) {
            Some(entry) => {
                seed_results.insert(seed.name.as_str(), &entry.seed_results);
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
    Ok(seed_results)
}
