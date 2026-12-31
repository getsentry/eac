use std::collections::{BTreeMap, HashSet};

use anyhow::{bail, Result};
use serde_json::Value;

use crate::eac::{
    fixture_id, read_fixture_cache, write_fixture_cache, Dataset, Engine, FixtureEntry, Fixtures,
    Manifest,
};
use crate::schema::{
    Case, FixtureSetupParams, FixtureSetupResult, FixtureTeardownParams, Object, Phase,
};

impl Engine {
    /// Sets up every fixture the run's cases need, once per fixture id. Cached fixtures
    /// come from the fixture cache when it has them, and are added to it when
    /// it doesn't.
    pub fn setup(&mut self, m: &Manifest) -> Result<Fixtures> {
        let artifacts = self.cfg.artifacts.clone();
        let mut cache = read_fixture_cache(&artifacts)?;
        let mut out = Fixtures::default();

        let d = &m.dataset;
        for fixture in d.cases.iter().flat_map(|c| &c.fixtures) {
            let id = fixture_id(&d.runtime, fixture);
            if out.fixtures.contains_key(&id) {
                continue;
            }
            let short: String = fixture.key.chars().take(8).collect();
            if let Some(entry) = cache.fixtures.get(&id).filter(|_| fixture.cache) {
                info!("{} ({short}) cached", fixture.name);
                out.fixtures.insert(id, entry.clone());
                continue;
            }

            info!("{} ({short}){}", fixture.name, if fixture.cache { "" } else { " uncached" });
            let params = FixtureSetupParams { dataset: &d.code, fixture };
            let res: FixtureSetupResult = match self.call(&d.runtime, "fixture.setup", params) {
                Ok(res) => res,
                Err(e) => {
                    // Don't leak the uncached fixtures this run already set up.
                    let _ = self.teardown(out.fixtures.values().filter(|e| !e.cached));
                    return Err(e.context(format!("setting up {}", fixture.name)));
                }
            };
            if res.from_cache {
                detail!("{} came from its own cache", fixture.name);
            }
            let entry = FixtureEntry {
                fixture: fixture.clone(),
                runtime: d.runtime.clone(),
                dataset: d.name.clone(),
                code: d.code.clone(),
                fixture_results: res.fixture_results,
                cached: fixture.cache,
            };
            if fixture.cache {
                // Saved straight away, so a later failure can't lose track of it.
                cache.fixtures.insert(id.clone(), entry.clone());
                write_fixture_cache(&artifacts, &cache)?;
            }
            out.fixtures.insert(id, entry);
        }
        if out.fixtures.is_empty() {
            detail!("no fixtures");
        }
        Ok(out)
    }

    /// Tears down each fixture, best effort: one failure doesn't stop the rest,
    /// and the first is returned.
    pub fn teardown<'a>(
        &mut self,
        entries: impl IntoIterator<Item = &'a FixtureEntry>,
    ) -> Result<()> {
        let mut first_err = None;
        for entry in entries {
            if let Err(e) = self.teardown_one(entry) {
                first_err.get_or_insert(e);
            }
        }
        first_err.map_or(Ok(()), Err)
    }

    /// Tears down the dataset's locally cached fixtures whose ids aren't in
    /// `used`, or all of them if `used` is None. Fixtures that fail to tear down
    /// stay cached. Returns how many were removed.
    pub fn prune(&mut self, d: &Dataset, used: Option<&HashSet<String>>) -> Result<usize> {
        let artifacts = self.cfg.artifacts.clone();
        let mut cache = read_fixture_cache(&artifacts)?;
        let mut unused = cache.fixtures.clone();
        unused.retain(|id, e| e.dataset == d.name && used.is_none_or(|used| !used.contains(id)));
        if unused.is_empty() {
            return Ok(0);
        }
        self.check_credentials(d, &[Phase::Setup])?;

        let (mut removed, mut first_err) = (0, None);
        for (id, entry) in unused {
            match self.teardown_one(&entry) {
                Ok(()) => {
                    cache.fixtures.remove(&id);
                    removed += 1;
                }
                Err(e) => {
                    first_err.get_or_insert(e);
                }
            }
        }
        write_fixture_cache(&artifacts, &cache)?;
        first_err.map_or(Ok(removed), Err)
    }

    fn teardown_one(&mut self, entry: &FixtureEntry) -> Result<()> {
        let params = FixtureTeardownParams {
            dataset: &entry.code,
            fixture: &entry.fixture,
            fixture_results: &entry.fixture_results,
        };
        match self.call::<Value>(&entry.runtime, "fixture.teardown", params) {
            Ok(_) => detail!("tore down {} ({})", entry.fixture.name, entry.dataset),
            Err(e) => {
                warning!("tearing down {}: {e:#}", entry.fixture.name);
                return Err(e);
            }
        }
        Ok(())
    }
}

/// The case's fixture results by fixture name. Executing needs every one, but
/// judging makes do with what the run has.
pub(super) fn fixture_results_for<'a>(
    fixtures: &'a Fixtures,
    d: &Dataset,
    c: &'a Case,
    required: bool,
) -> Result<BTreeMap<&'a str, &'a Object>> {
    let mut fixture_results = BTreeMap::new();
    for fixture in &c.fixtures {
        match fixtures.fixtures.get(&fixture_id(&d.runtime, fixture)) {
            Some(entry) => {
                fixture_results.insert(fixture.name.as_str(), &entry.fixture_results);
            }
            None if required => bail!(
                "case {}/{} needs fixture {:?} but it is missing from fixtures.json: run 'eac offline setup' first",
                d.name,
                c.name,
                fixture.name
            ),
            None => {}
        }
    }
    Ok(fixture_results)
}
