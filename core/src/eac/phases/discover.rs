use std::collections::BTreeMap;

use anyhow::{Context, Result};

use crate::eac::{Dataset, DatasetConfig, Engine};
use crate::schema::{
    ArgsValidateParams, ArgsValidateResult, Case, DiscoverParams, DiscoverResult, Mode, Object,
};

/// A dataset as its dataset.yml defines it and its code describes it, before
/// any case selection.
#[derive(Clone, Debug)]
pub struct Discovered {
    /// With only the sections of the modes discovered.
    pub config: DatasetConfig,
    /// Every offline case, enabled or not.
    pub cases: Vec<Case>,
}

impl Discovered {
    /// The dataset for a run in mode, with the cases it picked. Panics if
    /// the dataset isn't defined in mode.
    pub fn to_dataset(&self, mode: Mode, cases: Vec<Case>) -> Dataset {
        Dataset {
            code: self.config.code(mode),
            runtime: self.config.runtime.clone(),
            name: self.config.name.clone(),
            metadata: self.config.metadata.clone(),
            args: Object::new(),
            judges: vec![],
            judge_args: Object::new(),
            runner_credentials: vec![],
            judge_credentials: BTreeMap::new(),
            cases,
        }
    }
}

impl Engine {
    /// Imports each section of each dataset's code, so broken code fails
    /// early, and gets the offline cases. This is the only call that asks a
    /// worker what a dataset has; later phases work from the manifest.
    pub fn discover(&mut self, datasets: &[DatasetConfig]) -> Result<Vec<Discovered>> {
        let mut found = Vec::new();
        for config in datasets {
            let mut cases = vec![];
            if config.offline.is_some() {
                cases = self.discover_one(config, Mode::Offline)?.cases;
            }
            if config.online.is_some() {
                self.discover_one(config, Mode::Online)?;
            }
            found.push(Discovered { config: config.clone(), cases });
        }
        Ok(found)
    }

    fn discover_one(&mut self, config: &DatasetConfig, mode: Mode) -> Result<DiscoverResult> {
        let params = DiscoverParams { dataset: &config.code(mode) };
        (self.call(&config.runtime, "discover", params))
            .with_context(|| format!("discovering {} dataset {}", mode.as_str(), config.name))
    }

    /// Stores the run's args on d, along with what its runner and judges
    /// need, which the dataset's SDK reports. The SDK may reject the args
    /// before any work starts.
    pub fn validate_args(&mut self, d: &mut Dataset, args: &Object) -> Result<()> {
        let params = ArgsValidateParams {
            dataset: &d.code,
            mode: d.code.mode,
            args,
            judges: &d.judges,
            judge_args: &d.judge_args,
        };
        let res: ArgsValidateResult = (self.call(&d.runtime, "args.validate", params))
            .with_context(|| format!("invalid --args or --judge-args for {}", d.name))?;
        d.args = args.clone();
        d.runner_credentials = res.runner_credentials;
        d.judge_credentials = res.judge_credentials;
        Ok(())
    }
}
