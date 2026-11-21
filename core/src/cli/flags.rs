//! Groups of flags that several commands share.

use std::path::PathBuf;
use std::time::Duration;

use anyhow::Result;
use clap::Args;

use super::parse::{parse_duration, parse_meta, parse_object, parse_sample_rate};
use crate::eac::{Config, Discovered, Engine, Selection};
use crate::report;
use crate::schema::{Mode, Object};

/// TODO: Rename
#[derive(Args)]
pub struct Project {
    #[arg(short = 'C', value_name = "DIR", default_value = ".")]
    pub dir: PathBuf,
}

/// TODO
#[derive(Args)]
pub struct Scope {
    #[command(flatten)]
    pub project: Project,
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

/// What a new run records: its runner args and metadata.
#[derive(Args)]
pub struct RunFlags {
    /// JSON args for the runner, checked by the dataset's SDK
    #[arg(long, value_name = "JSON", value_parser = parse_object)]
    pub args: Option<Object>,
    /// Extra metadata for results (repeatable)
    #[arg(long = "meta", value_name = "KEY=VALUE", value_parser = parse_meta)]
    pub meta: Vec<(String, String)>,
}

/// The window of production runs an online run collects.
#[derive(Args)]
pub struct WindowFlags {
    /// How far back from --window-end to collect, e.g. 30m, 24h
    #[arg(long, visible_alias = "lookback", value_name = "DURATION", default_value = "1h", value_parser = parse_duration)]
    pub since: Duration,
    /// End of the window, as an RFC 3339 time (default: now)
    #[arg(long, value_name = "TIME")]
    pub window_end: Option<String>,
    /// Most cases to collect per dataset
    #[arg(long, default_value_t = 500, allow_negative_numbers = true)]
    pub limit: i64,
    /// Fraction of the window's production runs to collect, e.g. 0.1
    #[arg(long, value_name = "RATE", default_value_t = 1.0, value_parser = parse_sample_rate, allow_negative_numbers = true)]
    pub sample_rate: f64,
}

impl Project {
    /// Loads eac.yml and starts an engine, which closes its workers on drop.
    pub fn engine(&self) -> Result<Engine> {
        Ok(Engine::new(Config::load(&self.dir)?))
    }
}

impl Scope {
    /// Imports the code of the selected datasets that run in mode, or of
    /// every selected dataset in both modes if mode is None.
    pub fn discover(&self, engine: &mut Engine, mode: Option<Mode>) -> Result<Vec<Discovered>> {
        let datasets = engine.config().select(&self.datasets, mode)?;
        report::phase("discover");
        engine.discover(&datasets)
    }
}

impl Select {
    pub fn selection(&self) -> Selection {
        Selection { cases: self.cases.clone(), splits: self.splits.clone() }
    }

    pub fn is_empty(&self) -> bool {
        self.cases.is_empty() && self.splits.is_empty()
    }
}
