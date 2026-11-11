//! The commands and the flags each takes.

use std::path::PathBuf;
use std::time::Duration;

use clap::{Parser, Subcommand};

use super::flags::{
    Concurrency, KeepSeeds, NoUpload, Project, RunArgs, RunRef, Scope, Select, ShardArgs,
};
use super::parse::{parse_duration, parse_meta, parse_object};
use crate::schema::Object;

#[derive(Parser)]
#[command(
    name = "eac",
    about = "Run evals defined in code",
    after_help = "exit codes: 0 all passed, 1 failures or errors, 2 eac itself failed"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Show the datasets and cases eac can see
    List {
        #[command(flatten)]
        scope: Scope,
        #[command(flatten)]
        select: Select,
    },
    /// Print each dataset's cases, splits, comparisons and args schemas as JSON
    Catalog {
        #[command(flatten)]
        scope: Scope,
        /// Write the catalog to a file instead of stdout
        #[arg(long, value_name = "FILE")]
        output: Option<PathBuf>,
    },
    /// Run the system on your own cases and score it
    #[command(subcommand)]
    Offline(Offline),
    /// Score records fetched from production
    #[command(subcommand)]
    Online(Online),
    /// Re-upload a judged run to its mode's result upload providers
    Upload {
        #[command(flatten)]
        project: Project,
        #[command(flatten)]
        run: RunRef,
    },
    /// Print the worker protocol's JSON Schema, for `make generate`
    #[command(hide = true)]
    Schema,
}

#[derive(Subcommand)]
pub enum Offline {
    /// Set up fixtures -> seeds.json, printing the new run's id
    Seed {
        #[command(flatten)]
        scope: Scope,
        #[command(flatten)]
        select: Select,
        #[command(flatten)]
        shard: ShardArgs,
        #[command(flatten)]
        run_args: RunArgs,
        /// Tear down an existing run's uncached seeds instead
        #[arg(long)]
        teardown: bool,
        #[command(flatten)]
        run: RunRef,
    },
    /// Run the system under test -> outputs/
    Run {
        #[command(flatten)]
        project: Project,
        #[command(flatten)]
        run: RunRef,
        #[command(flatten)]
        concurrency: Concurrency,
    },
    /// Score recorded outputs -> scores/, results/, summary.json
    Judge {
        #[command(flatten)]
        project: Project,
        #[command(flatten)]
        run: RunRef,
        #[command(flatten)]
        concurrency: Concurrency,
        #[command(flatten)]
        upload: NoUpload,
    },
    /// Seed, run and judge in one go
    Execute {
        #[command(flatten)]
        scope: Scope,
        #[command(flatten)]
        select: Select,
        #[command(flatten)]
        shard: ShardArgs,
        #[command(flatten)]
        run_args: RunArgs,
        #[command(flatten)]
        concurrency: Concurrency,
        #[command(flatten)]
        keep: KeepSeeds,
        #[command(flatten)]
        upload: NoUpload,
    },
    /// Run a dataset comparison, one run per arm with shared seeds
    Compare {
        /// Comparison name, as defined in the dataset
        comparison: String,
        #[command(flatten)]
        scope: Scope,
        #[command(flatten)]
        select: Select,
        /// JSON args for every arm, overridden by each arm's own args
        #[arg(long, value_name = "JSON", value_parser = parse_object)]
        args: Option<Object>,
        /// JSON args for the judges, by judge name, for every arm
        #[arg(long, value_name = "JSON", value_parser = parse_object)]
        judge_args: Option<Object>,
        #[arg(long = "meta", value_name = "KEY=VALUE", value_parser = parse_meta)]
        meta: Vec<(String, String)>,
        #[command(flatten)]
        concurrency: Concurrency,
        #[command(flatten)]
        keep: KeepSeeds,
        #[command(flatten)]
        upload: NoUpload,
    },
    /// Print how many shards CI should run the selected cases in
    Shards {
        #[command(flatten)]
        scope: Scope,
        #[command(flatten)]
        select: Select,
    },
    /// Tear down cached seeds no case uses, locally and in seed cache providers
    Prune {
        #[command(flatten)]
        project: Project,
        /// Tear down every cached seed instead
        #[arg(long)]
        all: bool,
    },
}

#[derive(Subcommand)]
pub enum Online {
    /// Fetch production records and score them with --judge
    Judge {
        #[command(flatten)]
        scope: Scope,
        /// One of the dataset's online judges to score with (required, repeatable)
        #[arg(long = "judge", visible_alias = "judges", value_name = "NAME")]
        judges: Vec<String>,
        /// How far back from --window-end to fetch records, e.g. 30m, 24h
        #[arg(long, visible_alias = "lookback", value_name = "DURATION", default_value = "1h", value_parser = parse_duration)]
        since: Duration,
        /// End of the window, as an RFC 3339 time (default: now)
        #[arg(long, value_name = "TIME")]
        window_end: Option<String>,
        /// Most records to fetch per dataset
        #[arg(long, default_value_t = 500, allow_negative_numbers = true)]
        limit: i64,
        #[command(flatten)]
        run_args: RunArgs,
        #[command(flatten)]
        concurrency: Concurrency,
        #[command(flatten)]
        upload: NoUpload,
    },
}
