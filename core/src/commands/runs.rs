//! Steps that several commands share: creating, opening, seeding and judging
//! runs.

use std::collections::BTreeSet;

use anyhow::{bail, Result};
use chrono::Utc;

use crate::eac::{detect_source, Engine, Manifest, Run, Seeds, Summary};
use crate::report::{self, join_or_none};
use crate::schema::{Mode, Object};

/// The evals ran but did not all pass.
#[derive(Debug)]
pub struct FailedRun {
    failed: usize,
    errors: usize,
}

impl std::fmt::Display for FailedRun {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} failed, {} errored", self.failed, self.errors)
    }
}

impl std::error::Error for FailedRun {}

/// Offline runs fail on any failure or error. Online runs never fail.
pub fn fail_on(summary: Summary) -> Result<()> {
    if !summary.online && (summary.failed > 0 || summary.errors > 0) {
        return Err(FailedRun { failed: summary.failed, errors: summary.errors }.into());
    }
    Ok(())
}

/// Creates a run from m, filling in its id, time and source, and writes its
/// manifest.
pub fn create_run(engine: &Engine, mut m: Manifest) -> Result<(Run, Manifest)> {
    let run = Run::create(&engine.config().artifacts)?;
    m.id = run.id.clone();
    m.created_at = Utc::now();
    m.source = detect_source(&engine.config().root);
    run.write_manifest(&m)?;
    Ok((run, m))
}

/// Opens an existing run for a command of mode, which only works on runs of
/// that mode.
pub fn open_run(engine: &Engine, id: &str, mode: Mode, command: &str) -> Result<(Run, Manifest)> {
    let run = Run::open(&engine.config().artifacts, id)?;
    let m = run.read_manifest()?;
    if m.mode() != mode {
        let (theirs, ours) = (m.mode().as_str(), mode.as_str());
        bail!(
            "run {} is an {theirs} run, and 'eac {ours} {command}' only works on {ours} runs",
            run.id
        );
    }
    Ok((run, m))
}

pub fn seed_run(engine: &mut Engine, run: &Run, m: &Manifest) -> Result<Seeds> {
    report::phase("seed");
    let seeds = engine.seed(m)?;
    run.write_seeds(&seeds)?;
    report::saved(&run.seeds_file());
    Ok(seeds)
}

/// Seeds, executes and judges a new run, then tears down its uncached seeds
/// unless they're kept.
pub fn seed_execute_judge(
    engine: &mut Engine,
    run: &Run,
    m: &Manifest,
    keep_seeds: bool,
) -> Result<Summary> {
    let seeds = seed_run(engine, run, m)?;
    report::phase("execute");
    let summary = engine.execute(run, m, &seeds).and_then(|()| {
        report::saved(&run.outputs_dir());
        judge_run(engine, run, m)
    });
    if !keep_seeds {
        let _ = teardown_uncached(engine, &seeds);
    }
    summary
}

/// Quiet when every seed is cached.
pub fn teardown_uncached(engine: &mut Engine, seeds: &Seeds) -> Result<()> {
    let uncached: Vec<_> = seeds.seeds.values().filter(|e| !e.cached).collect();
    if uncached.is_empty() {
        return Ok(());
    }
    report::phase("teardown");
    engine.teardown(uncached)
}

/// Judges the run and saves its results, printing the run id on stdout so a
/// script can find them, whether or not every case passed.
pub fn judge_run(engine: &mut Engine, run: &Run, m: &Manifest) -> Result<Summary> {
    report::phase("judge");
    let (summary, results) = engine.judge(run, m)?;
    run.write_summary(&summary)?;
    run.write_results(&results)?;
    for r in &results {
        report::saved(&run.results_file(&r.dataset_name));
    }
    report::print_summary(&summary);
    println!("{}", run.id);
    Ok(summary)
}

/// Rejects --judge-args for judges the run doesn't use. Each SDK only checks
/// args for its own judges, so a misspelled name would otherwise be ignored.
pub fn check_judge_args<'a>(
    judge_args: &Object,
    judges: impl IntoIterator<Item = &'a String>,
) -> Result<()> {
    let used: BTreeSet<&str> = judges.into_iter().map(String::as_str).collect();
    let unknown: Vec<&str> =
        judge_args.keys().map(String::as_str).filter(|name| !used.contains(name)).collect();
    if !unknown.is_empty() {
        bail!(
            "--judge-args names {}, but no judge in this run is called that; its judges: {}",
            unknown.join(", "),
            join_or_none(used)
        );
    }
    Ok(())
}
