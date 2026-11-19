//! Every command and its flags. Groups of flags several commands share are in
//! flags.rs.

use std::path::PathBuf;

use clap::{Args, Parser, Subcommand, ValueEnum};

use super::flags::{Project, RunFlags, Scope, Select, ShardFlags, WindowFlags};
use super::parse::{parse_count, parse_meta, parse_object};
use crate::eac::LATEST;
use crate::schema::Object;

#[derive(Parser)]
#[command(
    name = "eac",
    version,
    about = "Evals as Code",
    after_help = "exit codes: 0 no failures or errors, 1 failures or errors, 2 eac itself failed"
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Command,
}

#[derive(Subcommand)]
pub enum Command {
    /// Show the datasets and cases eac can see
    List(ListArgs),
    /// Print each dataset's cases, splits and comparisons as JSON
    Catalog(CatalogArgs),
    /// Run the system on your own cases and score it
    #[command(subcommand)]
    Offline(Offline),
    /// Score what the system already did in production
    #[command(subcommand)]
    Online(Online),
    /// Check the credentials the datasets need, and log in to any that aren't set up
    Auth(Scope),
    /// Print a JSON Schema, for `make generate`
    #[command(hide = true)]
    Schema {
        #[arg(value_enum, default_value = "protocol")]
        which: SchemaKind,
    },
}

#[derive(Clone, Copy, ValueEnum)]
pub enum SchemaKind {
    /// The worker protocol
    Protocol,
    /// results/<dataset>.json
    Results,
}

#[derive(Subcommand)]
pub enum Offline {
    /// Set up fixtures -> seeds.json, printing the new run's id
    Seed(SeedArgs),
    /// Execute a seeded run by running the system under test on each case -> outputs/
    Execute(PhaseArgs),
    /// Score recorded outputs -> scores/, results/, summary.json
    Judge(PhaseArgs),
    /// Seed, execute and judge in one go
    Run(RunArgs),
    /// Run a dataset comparison, one run per arm with shared seeds
    Compare(CompareArgs),
    /// Print how many shards CI should run the selected cases in
    Shards(ListArgs),
    /// Tear down the locally cached seeds no case uses
    Prune(PruneArgs),
}

#[derive(Subcommand)]
pub enum Online {
    /// Collect production runs from a window as cases -> outputs/, printing the new run's id
    Execute(OnlineExecuteArgs),
    /// Score a collected run's cases with --judge -> scores/, results/, summary.json
    Judge(OnlineJudgeArgs),
    /// Execute and judge in one go
    Run(OnlineRunArgs),
}

// The structs below have no doc comments of their own, so each command's help
// comes from its variant above.

const CONCURRENCY: &str = "Cases to run at once per dataset, each on its own worker. \
                           Overrides dataset.yml (default: its concurrency, or 1)";
const JUDGE_ARGS: &str = r#"JSON args for the judges, by judge name, e.g. '{"llm_judge": {"rubric_file": "rubric.md"}}'"#;

#[derive(Args)]
pub struct ListArgs {
    #[command(flatten)]
    pub scope: Scope,
    #[command(flatten)]
    pub select: Select,
}

#[derive(Args)]
pub struct CatalogArgs {
    #[command(flatten)]
    pub scope: Scope,
    /// Write the catalog to a file instead of stdout
    #[arg(long, value_name = "FILE")]
    pub output: Option<PathBuf>,
}

#[derive(Args)]
pub struct SeedArgs {
    #[command(flatten)]
    pub scope: Scope,
    #[command(flatten)]
    pub select: Select,
    #[command(flatten)]
    pub shard: ShardFlags,
    #[command(flatten)]
    pub run_flags: RunFlags,
    #[arg(long, value_name = "JSON", value_parser = parse_object, help = JUDGE_ARGS)]
    pub judge_args: Option<Object>,
    /// Tear down an existing run's uncached seeds instead
    #[arg(long)]
    pub teardown: bool,
    /// Run id to operate on
    #[arg(long, value_name = "ID", default_value = LATEST)]
    pub run: String,
}

// For the offline phases that work on an existing run.
#[derive(Args)]
pub struct PhaseArgs {
    #[command(flatten)]
    pub project: Project,
    /// Run id to operate on
    #[arg(long, value_name = "ID", default_value = LATEST)]
    pub run: String,
    #[arg(long, value_name = "N", value_parser = parse_count, help = CONCURRENCY)]
    pub concurrency: Option<usize>,
}

#[derive(Args)]
pub struct RunArgs {
    #[command(flatten)]
    pub scope: Scope,
    #[command(flatten)]
    pub select: Select,
    #[command(flatten)]
    pub shard: ShardFlags,
    #[command(flatten)]
    pub run_flags: RunFlags,
    #[arg(long, value_name = "JSON", value_parser = parse_object, help = JUDGE_ARGS)]
    pub judge_args: Option<Object>,
    #[arg(long, value_name = "N", value_parser = parse_count, help = CONCURRENCY)]
    pub concurrency: Option<usize>,
    /// Leave uncached seeds in place after the run
    #[arg(long)]
    pub keep_seeds: bool,
}

#[derive(Args)]
pub struct CompareArgs {
    /// Comparison name, as defined in the dataset
    pub comparison: String,
    #[command(flatten)]
    pub scope: Scope,
    #[command(flatten)]
    pub select: Select,
    /// JSON args for every arm, overridden by each arm's own args
    #[arg(long, value_name = "JSON", value_parser = parse_object)]
    pub args: Option<Object>,
    /// JSON args for the judges, by judge name, for every arm
    #[arg(long, value_name = "JSON", value_parser = parse_object)]
    pub judge_args: Option<Object>,
    #[arg(long = "meta", value_name = "KEY=VALUE", value_parser = parse_meta)]
    pub meta: Vec<(String, String)>,
    #[arg(long, value_name = "N", value_parser = parse_count, help = CONCURRENCY)]
    pub concurrency: Option<usize>,
    /// Leave uncached seeds in place after the run
    #[arg(long)]
    pub keep_seeds: bool,
}

#[derive(Args)]
pub struct PruneArgs {
    #[command(flatten)]
    pub project: Project,
    /// Tear down every cached seed instead
    #[arg(long)]
    pub all: bool,
}

#[derive(Args)]
pub struct OnlineExecuteArgs {
    #[command(flatten)]
    pub scope: Scope,
    #[command(flatten)]
    pub window: WindowFlags,
    #[command(flatten)]
    pub run_flags: RunFlags,
}

#[derive(Args)]
pub struct OnlineJudgeArgs {
    #[command(flatten)]
    pub project: Project,
    /// Run id to operate on
    #[arg(long, value_name = "ID", default_value = LATEST)]
    pub run: String,
    /// One of the datasets' online judges to score with (repeatable). Defaults
    /// to the ones the run was last judged with
    #[arg(long = "judge", visible_alias = "judges", value_name = "NAME")]
    pub judges: Vec<String>,
    #[arg(long, value_name = "JSON", value_parser = parse_object, help = JUDGE_ARGS)]
    pub judge_args: Option<Object>,
    #[arg(long, value_name = "N", value_parser = parse_count, help = CONCURRENCY)]
    pub concurrency: Option<usize>,
}

#[derive(Args)]
pub struct OnlineRunArgs {
    #[command(flatten)]
    pub scope: Scope,
    /// One of the dataset's online judges to score with (required, repeatable)
    #[arg(long = "judge", visible_alias = "judges", value_name = "NAME")]
    pub judges: Vec<String>,
    #[command(flatten)]
    pub window: WindowFlags,
    #[command(flatten)]
    pub run_flags: RunFlags,
    #[arg(long, value_name = "JSON", value_parser = parse_object, help = JUDGE_ARGS)]
    pub judge_args: Option<Object>,
    #[arg(long, value_name = "N", value_parser = parse_count, help = CONCURRENCY)]
    pub concurrency: Option<usize>,
}
