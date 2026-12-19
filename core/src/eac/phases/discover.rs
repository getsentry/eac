use anyhow::{Context, Result};
use serde_json::Value;

use crate::eac::{Dataset, DatasetConfig, Engine};
use crate::schema::{ArgsValidateParams, Case, DiscoverParams, DiscoverResult, Mode, Object};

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

    /// Stores the run's args on d. The SDK can reject them, or judges it can't
    /// build, before anything runs.
    pub fn validate_args(&mut self, d: &mut Dataset, args: &Object) -> Result<()> {
        let params = ArgsValidateParams {
            dataset: &d.code,
            mode: d.code.mode,
            args,
            judges: &d.judges,
            judge_args: &d.judge_args,
        };
        (self.call::<Value>(&d.runtime, "args.validate", params))
            .with_context(|| format!("validating dataset {}", d.name))?;
        d.args = args.clone();
        Ok(())
    }
}
