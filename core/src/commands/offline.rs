//! `eac offline`: run the system on your own cases and score it.

use std::collections::HashSet;

use anyhow::Result;

use super::runs::{
    check_judge_args, create_run, fail_on, judge_run, open_run, seed_execute_judge, seed_run,
    teardown_uncached,
};
use crate::cli::{ListArgs, PhaseArgs, PruneArgs, RunArgs, RunFlags, SeedArgs};
use crate::eac::{
    seed_id, select, Discovered, Engine, Manifest, Phase, Run, Selection, ALL_PHASES,
};
use crate::report;
use crate::schema::{Mode, Object};

/// Creates a run and sets up its seeds, printing the run id on stdout so CI
/// can pass it to the later phases.
pub fn seed(a: &SeedArgs) -> Result<()> {
    let mut engine = a.scope.project.engine()?;
    let found = a.scope.discover(&mut engine, Some(Mode::Offline))?;
    let selection = a.select.selection(Some(&a.shard));
    let (run, m) =
        start_run(&mut engine, &found, selection, &a.run_flags, &a.judge_args, &[Phase::Seed])?;
    seed_run(&mut engine, &run, &m)?;
    info!("run {}", run.id);
    println!("{}", run.id);
    Ok(())
}

/// Tears down a run's uncached seeds. Cached ones are kept for later runs.
pub fn teardown(a: &SeedArgs) -> Result<()> {
    let mut engine = a.scope.project.engine()?;
    let run = Run::open(&engine.config().artifacts, &a.run)?;
    let seeds = run.read_seeds()?;
    if seeds.seeds.values().all(|e| e.cached) {
        info!("run {} has no uncached seeds; 'eac offline prune' tears down cached ones", run.id);
        return Ok(());
    }
    engine.check_seed_credentials(seeds.seeds.values().filter(|e| !e.cached))?;
    teardown_uncached(&mut engine, &seeds)
}

/// Executes a seeded run: runs the system under test on each case and saves
/// its output.
pub fn execute(a: &PhaseArgs) -> Result<()> {
    let mut engine = a.project.engine()?;
    engine.set_concurrency(a.concurrency);
    let (run, m) = open_run(&engine, &a.run, Mode::Offline, "execute")?;
    engine.check_credentials(&m.datasets, &[Phase::Execute])?;
    let seeds = run.read_seeds()?;
    report::phase("execute");
    engine.execute(&run, &m, &seeds)?;
    info!("run {}", run.id);
    Ok(())
}

/// Re-scores a run's recorded outputs without re-running the system.
pub fn judge(a: &PhaseArgs) -> Result<()> {
    let mut engine = a.project.engine()?;
    engine.set_concurrency(a.concurrency);
    let (run, m) = open_run(&engine, &a.run, Mode::Offline, "judge")?;
    engine.check_credentials(&m.datasets, &[Phase::Judge])?;
    fail_on(judge_run(&mut engine, &run, &m)?)
}

/// Seeds, executes and judges, then tears down uncached seeds.
pub fn run(a: &RunArgs) -> Result<()> {
    let mut engine = a.scope.project.engine()?;
    engine.set_concurrency(a.concurrency);
    let found = a.scope.discover(&mut engine, Some(Mode::Offline))?;
    let selection = a.select.selection(Some(&a.shard));
    let (run, m) =
        start_run(&mut engine, &found, selection, &a.run_flags, &a.judge_args, ALL_PHASES)?;
    fail_on(seed_execute_judge(&mut engine, &run, &m, a.keep_seeds)?)
}

/// Prints the most shards any selected dataset plans, for CI to fan out.
pub fn shards(a: &ListArgs) -> Result<()> {
    let mut engine = a.scope.project.engine()?;
    let found = a.scope.discover(&mut engine, Some(Mode::Offline))?;
    let mut most = 1;
    for d in select(&found, &a.select.selection(None))? {
        let config =
            found.iter().find(|f| f.config.name == d.name).and_then(|f| f.config.offline.as_ref());
        let count = config.map(|o| o.shard_config).unwrap_or_default().shard_count(d.cases.len());
        info!("{:<24} {} cases -> {count} shards", d.name, d.cases.len());
        most = most.max(count);
    }
    println!("{most}");
    Ok(())
}

/// Tears down the cached seeds no case uses anymore, or every one with --all.
pub fn prune(a: &PruneArgs) -> Result<()> {
    let mut engine = a.project.engine()?;
    let used = if a.all {
        None
    } else {
        // Check every dataset, not just those under -C, since a seed is only
        // unused if no case anywhere needs it.
        report::phase("discover");
        let offline: Vec<_> =
            engine.config().datasets.iter().filter_map(|d| d.only(Some(Mode::Offline))).collect();
        let mut used = HashSet::new();
        for d in engine.discover(&offline)? {
            for seed in d.cases.iter().flat_map(|c| &c.seeds).filter(|s| s.cache) {
                used.insert(seed_id(&d.config.runtime, seed));
            }
        }
        Some(used)
    };
    report::phase("prune");
    let removed = engine.prune(used.as_ref())?;
    let unused = if a.all { "" } else { "unused " };
    info!("tore down {removed} {unused}cached {}", report::plural(removed, "seed", "seeds"));
    Ok(())
}

/// Picks the cases, has each dataset's SDK validate --args, and checks the
/// credentials the run's phases need, all before the run is created so
/// neither leaves anything behind. Then creates the run.
fn start_run(
    engine: &mut Engine,
    found: &[Discovered],
    selection: Selection,
    run_flags: &RunFlags,
    judge_args: &Option<Object>,
    phases: &[Phase],
) -> Result<(Run, Manifest)> {
    let mut datasets = select(found, &selection)?;
    for f in found {
        let kept = datasets.iter().find(|d| d.name == f.config.name).map_or(0, |d| d.cases.len());
        info!("{:<24} {kept}/{} cases  {}", f.config.name, f.cases.len(), f.config.file);
    }
    let judge_args = judge_args.clone().unwrap_or_default();
    check_judge_args(&judge_args, datasets.iter().flat_map(|d| d.used_judges()))?;
    let args = run_flags.args.clone().unwrap_or_default();
    for d in &mut datasets {
        d.judge_args = judge_args.clone();
        engine.validate_args(d, &args)?;
    }
    engine.check_credentials(&datasets, phases)?;

    let m = Manifest {
        variant: run_flags.variant.clone(),
        metadata: run_flags.meta.iter().cloned().collect(),
        shard: selection.shard,
        datasets,
        ..Default::default()
    };
    create_run(engine, m)
}
