//! `eac offline`: run the system on your own cases and score it.

use std::collections::HashSet;

use anyhow::Result;

use super::runs::{
    check_judge_args, create_run, fail_on, judge_run, open_run, setup_execute_judge, setup_run,
};
use crate::cli::{OfflineJudgeArgs, PhaseArgs, PruneArgs, RunArgs, RunFlags, SetupArgs};
use crate::eac::{
    fixture_id, select, Discovered, Engine, Manifest, Phase, Run, Selection, ALL_PHASES,
};
use crate::report;
use crate::schema::{Mode, Object};

/// Creates a run and sets up its fixtures, printing the run id on stdout so CI
/// can pass it to the later phases.
pub fn setup(a: &SetupArgs) -> Result<()> {
    let mut engine = a.scope.project.engine()?;
    let found = a.scope.discover(&mut engine, Mode::Offline)?;
    let selection = a.select.selection();
    let (run, m) =
        start_run(&mut engine, &found, selection, &a.run_flags, &a.judge_args, &[Phase::Setup])?;
    setup_run(&mut engine, &run, &m)?;
    info!("run {}", run.id);
    println!("{}", run.id);
    Ok(())
}

/// Executes a run with its fixtures set up: runs the system under test on each case and saves
/// its output.
pub fn execute(a: &PhaseArgs) -> Result<()> {
    let mut engine = a.project.engine()?;
    engine.set_concurrency(a.concurrency);
    let (run, m) = open_run(&engine, &a.run, Mode::Offline, "execute")?;
    engine.check_credentials(&m.dataset, &[Phase::Execute])?;
    let fixtures = run.read_fixtures()?;
    report::phase("execute");
    engine.execute(&run, &m, &fixtures)?;
    report::saved(&run.outputs_dir());
    info!("run {}", run.id);
    Ok(())
}

/// Re-scores a run's recorded outputs without re-running the system, with
/// the judge args the run recorded unless --judge-args replaces them.
pub fn judge(a: &OfflineJudgeArgs) -> Result<()> {
    let mut engine = a.project.engine()?;
    engine.set_concurrency(a.concurrency);
    let (run, mut m) = open_run(&engine, &a.run, Mode::Offline, "judge")?;
    if let Some(judge_args) = &a.judge_args {
        check_judge_args(judge_args, m.dataset.used_judges())?;
        m.dataset.judge_args = judge_args.clone();
        let args = m.dataset.args.clone();
        engine.validate_args(&mut m.dataset, &args)?;
        // Recorded, so results and a later re-judge use them.
        run.write_manifest(&m)?;
    }
    engine.check_credentials(&m.dataset, &[Phase::Judge])?;
    fail_on(judge_run(&mut engine, &run, &m)?)
}

/// Sets up fixtures, executes and judges, then tears down uncached fixtures.
pub fn run(a: &RunArgs) -> Result<()> {
    let mut engine = a.scope.project.engine()?;
    engine.set_concurrency(a.concurrency);
    let found = a.scope.discover(&mut engine, Mode::Offline)?;
    let selection = a.select.selection();
    let (run, m) =
        start_run(&mut engine, &found, selection, &a.run_flags, &a.judge_args, ALL_PHASES)?;
    fail_on(setup_execute_judge(&mut engine, &run, &m, a.keep_fixtures)?)
}

/// Tears down the dataset's cached fixtures that no case uses anymore, or every
/// one with --all.
pub fn prune(a: &PruneArgs) -> Result<()> {
    let mut engine = a.scope.project.engine()?;
    let found = a.scope.discover(&mut engine, Mode::Offline)?;
    let d = found.to_dataset(Mode::Offline, found.cases.clone());
    let used: Option<HashSet<String>> = (!a.all).then(|| {
        let fixtures = d.cases.iter().flat_map(|c| &c.fixtures).filter(|s| s.cache);
        fixtures.map(|s| fixture_id(&d.runtime, s)).collect()
    });
    report::phase("prune");
    let removed = engine.prune(&d, used.as_ref())?;
    let unused = if a.all { "" } else { "unused " };
    info!("tore down {removed} {unused}cached {}", report::plural(removed, "fixture", "fixtures"));
    Ok(())
}

/// Picks the cases, validates args and checks credentials, then creates the
/// run. The checks come first so a failure leaves nothing behind.
fn start_run(
    engine: &mut Engine,
    found: &Discovered,
    selection: Selection,
    run_flags: &RunFlags,
    judge_args: &Option<Object>,
    phases: &[Phase],
) -> Result<(Run, Manifest)> {
    let mut d = select(found, &selection)?;
    info!("{:<24} {}/{} cases  {}", d.name, d.cases.len(), found.cases.len(), found.config.file);
    d.judge_args = judge_args.clone().unwrap_or_default();
    check_judge_args(&d.judge_args, d.used_judges())?;
    engine.validate_args(&mut d, &run_flags.args.clone().unwrap_or_default())?;
    engine.check_credentials(&d, phases)?;
    create_run(engine, Manifest::new(d, run_flags.meta.iter().cloned().collect()))
}
