#[macro_use]
mod eval;
mod commands;
mod schema;
mod worker;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use anyhow::Result;
use clap::{Args, Parser, Subcommand};

use eval::{Config, Discovered, Engine, Manifest, Run, Selection, Shard};
use schema::Object;

/// Set on Ctrl-C or SIGTERM; in-flight worker calls give up when they see it.
static INTERRUPTED: AtomicBool = AtomicBool::new(false);

#[derive(Parser)]
#[command(
    name = "eac",
    about = "Run evals defined in code",
    after_help = "exit codes: 0 all passed, 1 failures or errors, 2 eac itself failed"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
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
    /// Upload a judged run with the plugins under `upload` in eac.yml
    Upload {
        #[command(flatten)]
        project: Project,
        #[command(flatten)]
        run: RunRef,
    },
    /// Print the worker protocol's JSON Schema, for `npm run generate`
    #[command(hide = true)]
    Schema,
}

#[derive(Subcommand)]
enum Offline {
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
    },
    /// Score recorded outputs -> scores/, results/, summary.json
    Judge {
        #[command(flatten)]
        project: Project,
        #[command(flatten)]
        run: RunRef,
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
        keep: KeepSeeds,
        #[command(flatten)]
        upload: NoUpload,
    },
    /// Run a dataset comparison: one run per arm, sharing seeds
    Compare {
        /// The comparison's name, as the dataset defines it
        comparison: String,
        #[command(flatten)]
        scope: Scope,
        #[command(flatten)]
        select: Select,
        /// Args every arm starts from; each arm's own args override them
        #[arg(long, value_name = "JSON", value_parser = commands::parse_object)]
        args: Option<Object>,
        /// JSON args for the judges, by judge name, for every arm
        #[arg(long, value_name = "JSON", value_parser = commands::parse_object)]
        judge_args: Option<Object>,
        #[arg(long = "meta", value_name = "KEY=VALUE", value_parser = commands::parse_meta)]
        meta: Vec<(String, String)>,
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
    /// Tear down cached seeds that no case uses anymore, from the seed cache
    /// and the seed store
    Prune {
        #[command(flatten)]
        project: Project,
        /// Tear down every cached seed instead
        #[arg(long)]
        all: bool,
    },
}

#[derive(Subcommand)]
enum Online {
    /// Fetch production records and score them with --judge
    Judge {
        #[command(flatten)]
        scope: Scope,
        /// Judge to score records with, from the dataset's online judges
        /// (required, repeatable)
        #[arg(long = "judge", visible_alias = "judges", value_name = "NAME")]
        judges: Vec<String>,
        /// How far back from --window-end to fetch records, e.g. 30m, 24h
        #[arg(long, visible_alias = "lookback", value_name = "DURATION", default_value = "1h", value_parser = commands::parse_duration)]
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
        upload: NoUpload,
    },
}

#[derive(Args)]
struct Project {
    /// Directory to resolve eac.yml from; below the root, it also picks the
    /// datasets under it
    #[arg(short = 'C', value_name = "DIR", default_value = ".")]
    dir: PathBuf,
}

#[derive(Args)]
struct Scope {
    #[command(flatten)]
    project: Project,
    /// Limit to a dataset (repeatable)
    #[arg(long = "dataset", value_name = "NAME")]
    datasets: Vec<String>,
}

#[derive(Args)]
struct Select {
    /// Limit to a case (repeatable)
    #[arg(long = "case", value_name = "NAME")]
    cases: Vec<String>,
    /// Limit to cases in a split (repeatable)
    #[arg(long = "split", value_name = "NAME")]
    splits: Vec<String>,
}

#[derive(Args)]
struct ShardArgs {
    /// Run only this shard of the selected cases (0-based)
    #[arg(long, value_name = "N")]
    shard_index: Option<usize>,
    /// Override the planned number of shards
    #[arg(long, value_name = "N", requires = "shard_index")]
    shard_count: Option<usize>,
}

#[derive(Args)]
struct RunArgs {
    /// JSON args for the runner, checked by the dataset's SDK
    #[arg(long, value_name = "JSON", value_parser = commands::parse_object)]
    args: Option<Object>,
    /// JSON args for the judges, by judge name, e.g.
    /// '{"llm_judge": {"rubric_file": "rubric.md"}}'
    #[arg(long, value_name = "JSON", value_parser = commands::parse_object)]
    judge_args: Option<Object>,
    /// Label telling this run apart from others at the same commit
    #[arg(long)]
    variant: Option<String>,
    /// Extra metadata for results and uploads (repeatable)
    #[arg(long = "meta", value_name = "KEY=VALUE", value_parser = commands::parse_meta)]
    meta: Vec<(String, String)>,
}

#[derive(Args)]
struct RunRef {
    /// Run id to operate on
    #[arg(long = "run", value_name = "ID", default_value = eval::LATEST)]
    id: String,
}

#[derive(Args)]
struct KeepSeeds {
    /// Leave uncached seeds in place after the run
    #[arg(long)]
    keep_seeds: bool,
}

#[derive(Args)]
struct NoUpload {
    /// Don't upload the judged run
    #[arg(long)]
    no_upload: bool,
}

impl Project {
    /// Loads eac.yml and starts an engine, which closes its workers on drop.
    fn engine(&self) -> Result<Engine> {
        Ok(Engine::new(Config::load(&self.dir)?, &INTERRUPTED))
    }
}

impl Scope {
    /// Imports the selected datasets' files.
    fn discover(&self, engine: &mut Engine) -> Result<Vec<Discovered>> {
        let datasets = engine.config().select(&self.datasets)?;
        eval::report::phase("discover");
        engine.discover(&datasets)
    }
}

impl Select {
    fn selection(&self, shard: Option<&ShardArgs>) -> Selection {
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

    fn is_empty(&self) -> bool {
        self.cases.is_empty() && self.splits.is_empty()
    }
}

impl RunRef {
    /// Opens the run and reads its manifest.
    fn open(&self, engine: &Engine) -> Result<(Run, Manifest)> {
        let run = Run::open(&engine.config().artifacts, &self.id)?;
        let m = run.read_manifest()?;
        Ok((run, m))
    }
}

/// The evals ran but did not all pass.
#[derive(Debug)]
struct FailedRun {
    failed: usize,
    errors: usize,
}

impl std::fmt::Display for FailedRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} failed, {} errored", self.failed, self.errors)
    }
}

impl std::error::Error for FailedRun {}

fn main() -> ExitCode {
    let cli = Cli::parse();
    let _ = ctrlc::set_handler(|| INTERRUPTED.store(true, Ordering::Relaxed));
    match dispatch(cli.command) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) if e.is::<FailedRun>() => ExitCode::from(1),
        Err(e) => {
            eprintln!("\n{e:#}");
            ExitCode::from(2)
        }
    }
}

fn dispatch(command: Command) -> Result<()> {
    match command {
        // TODO
        Command::List { scope, select } => commands::list(&scope, &select),
        // TODO
        Command::Catalog { scope, output } => commands::catalog(&scope, output.as_deref()),
        Command::Upload { project, run } => commands::upload(&project, &run),
        Command::Schema => commands::schema(),
        Command::Offline(Offline::Seed {
            scope,
            select,
            shard,
            run_args,
            teardown,
            run,
        }) => {
            if teardown {
                commands::teardown(&scope.project, &run)
            } else {
                commands::seed(&scope, &select, &shard, &run_args)
            }
        }
        Command::Offline(Offline::Run { project, run }) => commands::run(&project, &run),
        Command::Offline(Offline::Judge {
            project,
            run,
            upload,
        }) => commands::judge(&project, &run, &upload),
        Command::Offline(Offline::Execute {
            scope,
            select,
            shard,
            run_args,
            keep,
            upload,
        }) => commands::execute(&scope, &select, &shard, &run_args, &keep, &upload),
        Command::Offline(Offline::Compare {
            comparison,
            scope,
            select,
            args,
            judge_args,
            meta,
            keep,
            upload,
        }) => commands::compare(
            &comparison,
            &scope,
            &select,
            args.unwrap_or_default(),
            judge_args.unwrap_or_default(),
            meta,
            &keep,
            &upload,
        ),
        Command::Offline(Offline::Shards { scope, select }) => commands::shards(&scope, &select),
        Command::Offline(Offline::Prune { project, all }) => commands::prune(&project, all),
        Command::Online(Online::Judge {
            scope,
            judges,
            since,
            window_end,
            limit,
            run_args,
            upload,
        }) => {
            let window = commands::OnlineWindow {
                since,
                end: window_end,
                limit,
            };
            commands::online_judge(&scope, &judges, &window, &run_args, &upload)
        }
    }
}
