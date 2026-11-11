//! Flag groups shared across commands, with helpers to load what they point at.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use clap::Args;

use super::parse::{parse_count, parse_duration, parse_meta, parse_object};
use crate::eac::{report, Config, Discovered, Engine, Manifest, Run, Selection, Shard, LATEST};
use crate::schema::Object;

#[derive(Args)]
pub struct Project {
    /// Directory to find eac.yml from. Below the root, it also limits datasets to
    /// those under it
    #[arg(short = 'C', value_name = "DIR", default_value = ".")]
    pub dir: PathBuf,
}

#[derive(Args)]
pub struct Scope {
    #[command(flatten)]
    pub project: Project,
    /// Limit to a dataset (repeatable)
    #[arg(long = "dataset", value_name = "NAME")]
    pub datasets: Vec<String>,
}

#[derive(Args)]
pub struct Select {
    /// Limit to a case (repeatable)
    #[arg(long = "case", value_name = "NAME")]
    pub cases: Vec<String>,
    /// Limit to cases in a split (repeatable)
    #[arg(long = "split", value_name = "NAME")]
    pub splits: Vec<String>,
}

#[derive(Args)]
pub struct ShardArgs {
    /// Run only this shard of the selected cases (0-based)
    #[arg(long, value_name = "N")]
    pub shard_index: Option<usize>,
    /// Override the planned number of shards
    #[arg(long, value_name = "N", requires = "shard_index")]
    pub shard_count: Option<usize>,
}

/// What a new run records: its runner args, variant and metadata.
#[derive(Args)]
pub struct RunArgs {
    /// JSON args for the runner, checked by the dataset's SDK
    #[arg(long, value_name = "JSON", value_parser = parse_object)]
    pub args: Option<Object>,
    /// Label telling this run apart from others at the same commit
    #[arg(long)]
    pub variant: Option<String>,
    /// Extra metadata for results and uploads (repeatable)
    #[arg(long = "meta", value_name = "KEY=VALUE", value_parser = parse_meta)]
    pub meta: Vec<(String, String)>,
}

#[derive(Args)]
pub struct JudgeArgs {
    /// JSON args for the judges, by judge name, e.g.
    /// '{"llm_judge": {"rubric_file": "rubric.md"}}'
    #[arg(long, value_name = "JSON", value_parser = parse_object)]
    pub judge_args: Option<Object>,
}

/// A new run's args, and the judge args it's judged with.
#[derive(Args)]
pub struct JudgedRunArgs {
    #[command(flatten)]
    pub run: RunArgs,
    #[command(flatten)]
    pub judge: JudgeArgs,
}

/// The window of production records an online run collects.
#[derive(Args)]
pub struct WindowArgs {
    /// How far back from --window-end to fetch records, e.g. 30m, 24h
    #[arg(long, visible_alias = "lookback", value_name = "DURATION", default_value = "1h", value_parser = parse_duration)]
    pub since: Duration,
    /// End of the window, as an RFC 3339 time (default: now)
    #[arg(long, value_name = "TIME")]
    pub window_end: Option<String>,
    /// Most records to fetch per dataset
    #[arg(long, default_value_t = 500, allow_negative_numbers = true)]
    pub limit: i64,
}

#[derive(Args)]
pub struct Concurrency {
    /// Cases to run at once per dataset, each on its own worker. Overrides
    /// dataset.yml (default: its concurrency, or 1)
    #[arg(long, value_name = "N", value_parser = parse_count)]
    pub concurrency: Option<usize>,
}

#[derive(Args)]
pub struct RunRef {
    /// Run id to operate on
    #[arg(long = "run", value_name = "ID", default_value = LATEST)]
    pub id: String,
}

#[derive(Args)]
pub struct KeepSeeds {
    /// Leave uncached seeds in place after the run
    #[arg(long)]
    pub keep_seeds: bool,
}

#[derive(Args)]
pub struct NoUpload {
    /// Don't upload the judged run
    #[arg(long)]
    pub no_upload: bool,
}

impl Project {
    /// Loads eac.yml and starts an engine, which closes its workers on drop.
    pub fn engine(&self) -> Result<Engine> {
        Ok(Engine::new(Config::load(&self.dir)?, &crate::INTERRUPTED))
    }
}

impl Scope {
    /// Imports the selected offline datasets' code.
    pub fn discover_offline(&self, engine: &mut Engine) -> Result<Vec<Discovered>> {
        let datasets = engine.config().select_offline(&self.datasets)?;
        report::phase("discover");
        engine.discover(&datasets, &[])
    }

    pub fn discover_online(&self, engine: &mut Engine) -> Result<Vec<Discovered>> {
        let datasets = engine.config().select_online(&self.datasets)?;
        report::phase("discover");
        engine.discover(&[], &datasets)
    }

    pub fn discover_all(&self, engine: &mut Engine) -> Result<Vec<Discovered>> {
        let (offline, online) = engine.config().select_all(&self.datasets)?;
        report::phase("discover");
        engine.discover(&offline, &online)
    }
}

impl Select {
    pub fn selection(&self, shard: Option<&ShardArgs>) -> Selection {
        Selection {
            cases: self.cases.clone(),
            splits: self.splits.clone(),
            shard: shard.and_then(|s| {
                Some(Shard {
                    index: s.shard_index?,
                    count: s.shard_count,
                })
            }),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.cases.is_empty() && self.splits.is_empty()
    }
}

impl RunRef {
    pub fn open(&self, engine: &Engine) -> Result<(Run, Manifest)> {
        let run = Run::open(&engine.config().artifacts, &self.id)?;
        let m = run.read_manifest()?;
        Ok((run, m))
    }
}
