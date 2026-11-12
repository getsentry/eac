use std::collections::HashSet;

use anyhow::Result;

use super::runs::{fail_on, judge_run, open_run, seed_run, start_run, teardown_uncached};
use crate::cli::{
    Concurrency, JudgedRunArgs, KeepSeeds, NoUpload, Project, RunRef, Scope, Select, ShardArgs,
};
use crate::eac::{report, seed_id, select, Phase, Run};
use crate::schema::Mode;

/// Creates a run and sets up its seeds, printing the run id on stdout so CI
/// can pass it to the later phases.
pub fn seed(
    scope: &Scope,
    sel: &Select,
    shard: &ShardArgs,
    run_args: &JudgedRunArgs,
) -> Result<()> {
    let mut engine = scope.project.engine()?;
    let found = scope.discover_offline(&mut engine)?;
    engine.check_providers(Mode::Offline, false)?;
    let selection = sel.selection(Some(shard));
    let (run, m) = start_run(&mut engine, &found, selection, run_args, &[Phase::Seed], false)?;
    seed_run(&mut engine, &run, &m)?;
    info!("run {}", run.id);
    println!("{}", run.id);
    Ok(())
}

/// Tears down a run's uncached seeds. Cached ones are kept for later runs.
pub fn teardown(project: &Project, run_ref: &RunRef) -> Result<()> {
    let mut engine = project.engine()?;
    let run = Run::open(&engine.config().artifacts, &run_ref.id)?;
    let seeds = run.read_seeds()?;
    if !seeds.seeds.values().any(|e| !e.cached) {
        info!(
            "run {} has no uncached seeds; 'eac offline prune' tears down cached ones",
            run.id
        );
        return Ok(());
    }
    engine.check_seed_credentials(seeds.seeds.values().filter(|e| !e.cached))?;
    teardown_uncached(&mut engine, &seeds)
}

/// Collects a seeded run's outputs by running the system under test on each
/// case.
pub fn collect(project: &Project, run_ref: &RunRef, concurrency: &Concurrency) -> Result<()> {
    let mut engine = project.engine()?;
    engine.set_concurrency(concurrency.concurrency);
    let (run, m) = open_run(&engine, run_ref, Mode::Offline, "collect")?;
    engine.check_credentials(&m.datasets, &[Phase::Collect], false)?;
    let seeds = run.read_seeds()?;
    report::phase("collect");
    engine.collect(&run, &m, &seeds)?;
    info!("run {}", run.id);
    Ok(())
}

/// Re-scores a run's recorded outputs without re-running the system.
pub fn judge(
    project: &Project,
    run_ref: &RunRef,
    concurrency: &Concurrency,
    upload: &NoUpload,
) -> Result<()> {
    let mut engine = project.engine()?;
    engine.set_concurrency(concurrency.concurrency);
    let (run, m) = open_run(&engine, run_ref, Mode::Offline, "judge")?;
    engine.check_providers(Mode::Offline, !upload.no_upload)?;
    engine.check_credentials(&m.datasets, &[Phase::Judge], !upload.no_upload)?;
    let summary = judge_run(&mut engine, &run, &m, !upload.no_upload)?;
    fail_on(summary)
}

/// Seeds, collects and judges, then tears down uncached seeds.
pub fn run(
    scope: &Scope,
    sel: &Select,
    shard: &ShardArgs,
    run_args: &JudgedRunArgs,
    concurrency: &Concurrency,
    keep: &KeepSeeds,
    upload: &NoUpload,
) -> Result<()> {
    let uploading = !upload.no_upload;
    let mut engine = scope.project.engine()?;
    engine.set_concurrency(concurrency.concurrency);
    let found = scope.discover_offline(&mut engine)?;
    engine.check_providers(Mode::Offline, uploading)?;
    let (run, m) = start_run(
        &mut engine,
        &found,
        sel.selection(Some(shard)),
        run_args,
        &[Phase::Seed, Phase::Collect, Phase::Judge],
        uploading,
    )?;
    let seeds = seed_run(&mut engine, &run, &m)?;

    let result = (|| {
        report::phase("collect");
        engine.collect(&run, &m, &seeds)?;
        judge_run(&mut engine, &run, &m, uploading)
    })();
    if !keep.keep_seeds {
        let _ = teardown_uncached(&mut engine, &seeds);
    }
    fail_on(result?)
}

/// Prints the most shards any selected dataset plans, for CI to fan out.
pub fn shards(scope: &Scope, sel: &Select) -> Result<()> {
    let mut engine = scope.project.engine()?;
    let found = scope.discover_offline(&mut engine)?;
    let datasets = select(&found, &sel.selection(None))?;
    let mut most = 1;
    for d in &datasets {
        let sharding = found
            .iter()
            .find(|f| f.name == d.name)
            .and_then(|f| f.offline.as_ref())
            .map(|o| o.shard_config)
            .unwrap_or_default();
        let count = sharding.shard_count(d.cases.len());
        info!("{:<24} {} cases -> {count} shards", d.name, d.cases.len());
        most = most.max(count);
    }
    println!("{most}");
    Ok(())
}

/// Tears down the cached seeds no case uses anymore, or every one with `all`.
pub fn prune(project: &Project, all: bool) -> Result<()> {
    let mut engine = project.engine()?;
    let used = if all {
        None
    } else {
        // Check every dataset, not just those under -C, since a seed is only
        // unused if no case anywhere needs it.
        report::phase("discover");
        let datasets = engine.config().offline.datasets.clone();
        let found = engine.discover(&datasets, &[])?;
        let used: HashSet<String> = found
            .iter()
            .flat_map(|d| d.offline.iter())
            .flat_map(|o| {
                (o.cases.iter())
                    .flat_map(|c| &c.seeds)
                    .filter(|s| s.cache)
                    .map(|s| seed_id(&o.runtime, s))
            })
            .collect();
        Some(used)
    };
    report::phase("prune");
    let removed = engine.prune(used.as_ref())?;
    info!(
        "tore down {removed} {}cached {}",
        if all { "" } else { "unused " },
        if removed == 1 { "seed" } else { "seeds" }
    );
    Ok(())
}
