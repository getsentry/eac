//! Imports each dataset's code to learn its cases, and has its SDK check a
//! run's args.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use serde_json::Value;

use crate::eac::{Comparison, Dataset, Engine, OfflineDataset, OnlineDataset, Sharding};
use crate::schema::{
    ArgsValidateParams, ArgsValidateResult, Case, DatasetRef, DiscoverParams, DiscoverResult,
    Mode, Object,
};

/// A dataset as its dataset.yml defines it and its code describes it, before
/// any case selection. A dataset defined in both modes has both.
#[derive(Clone, Debug)]
pub struct Discovered {
    pub name: String,
    /// Its dataset.yml, relative to the project root.
    pub file: String,
    pub offline: Option<OfflineInfo>,
    pub online: Option<OnlineInfo>,
    /// JSON Schema of each judge's --judge-args, by judge name.
    pub judge_args_schemas: BTreeMap<String, Value>,
}

#[derive(Clone, Debug)]
pub struct OfflineInfo {
    pub runtime: String,
    pub agent: Option<String>,
    pub code: DatasetRef,
    pub cases: Vec<Case>,
    pub comparisons: Vec<Comparison>,
    pub shard_config: Sharding,
    /// JSON Schema of the runner's --args.
    pub args_schema: Option<Value>,
}

#[derive(Clone, Debug)]
pub struct OnlineInfo {
    pub runtime: String,
    pub agent: Option<String>,
    pub code: DatasetRef,
    /// Judges `eac online judge --judge` can pick from.
    pub judges: Vec<String>,
    pub args_schema: Option<Value>,
}

impl Discovered {
    /// The dataset for a run in mode, with the cases it picked. Panics if
    /// the dataset isn't defined in mode.
    pub fn to_dataset(&self, mode: Mode, cases: Vec<Case>) -> Dataset {
        let (runtime, agent, code) = match mode {
            Mode::Offline => {
                let o = self.offline.as_ref().expect("an offline dataset");
                (&o.runtime, &o.agent, &o.code)
            }
            Mode::Online => {
                let o = self.online.as_ref().expect("an online dataset");
                (&o.runtime, &o.agent, &o.code)
            }
        };
        Dataset {
            code: code.clone(),
            runtime: runtime.clone(),
            name: self.name.clone(),
            agent: agent.clone(),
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
    /// Imports each dataset's code. This is the only call that asks a worker
    /// what a dataset has, and later phases work from the manifest. Datasets
    /// come back in the order given, offline ones first.
    pub fn discover(
        &mut self,
        offline: &[OfflineDataset],
        online: &[OnlineDataset],
    ) -> Result<Vec<Discovered>> {
        let mut found: Vec<Discovered> = Vec::new();
        for d in offline {
            let code = d.code();
            let res = self.discover_one(&d.runtime, &code)?;
            found.push(Discovered {
                name: d.name.clone(),
                file: d.file.clone(),
                offline: Some(OfflineInfo {
                    runtime: d.runtime.clone(),
                    agent: d.agent.clone(),
                    code,
                    cases: res.cases,
                    comparisons: d.comparisons.clone(),
                    shard_config: d.shard_config,
                    args_schema: res.args_schema,
                }),
                online: None,
                judge_args_schemas: res.judge_args_schemas,
            });
        }
        for d in online {
            let code = d.code();
            let res = self.discover_one(&d.runtime, &code)?;
            let info = OnlineInfo {
                runtime: d.runtime.clone(),
                agent: d.agent.clone(),
                code,
                judges: d.judges.iter().map(|j| j.name.clone()).collect(),
                args_schema: res.args_schema,
            };
            match found.iter_mut().find(|f| f.name == d.name) {
                Some(f) => {
                    f.online = Some(info);
                    f.judge_args_schemas.extend(res.judge_args_schemas);
                }
                None => found.push(Discovered {
                    name: d.name.clone(),
                    file: d.file.clone(),
                    offline: None,
                    online: Some(info),
                    judge_args_schemas: res.judge_args_schemas,
                }),
            }
        }
        Ok(found)
    }

    fn discover_one(&mut self, runtime: &str, code: &DatasetRef) -> Result<DiscoverResult> {
        let mode = match code.mode {
            Mode::Offline => "offline",
            Mode::Online => "online",
        };
        self.call(
            runtime,
            "discover",
            DiscoverParams { dataset: code },
        )
        .with_context(|| format!("discovering {mode} dataset {}", code.name))
    }

    /// Has the dataset's SDK check args and judge args before any work
    /// starts, and stores the args with the runner's defaults filled in,
    /// along with what the runner and judges need.
    pub fn validate_args(&mut self, d: &mut Dataset, mode: Mode, args: &Object) -> Result<()> {
        let params = ArgsValidateParams {
            dataset: &d.code,
            mode,
            args,
            judges: &d.judges,
            judge_args: &d.judge_args,
        };
        let res: ArgsValidateResult = self
            .call(&d.runtime, "args.validate", params)
            .with_context(|| format!("invalid --args or --judge-args for {}", d.name))?;
        d.args = res.args.unwrap_or_else(|| args.clone());
        d.runner_credentials = res.runner_credentials;
        d.judge_credentials = res.judge_credentials;
        Ok(())
    }
}
