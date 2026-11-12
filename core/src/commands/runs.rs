//! Run steps shared by the commands, and how a run's outcome maps to the exit code.

use std::collections::HashSet;

use anyhow::{bail, Result};
use chrono::Utc;

use crate::cli::{JudgedRunArgs, RunArgs, RunRef};
use crate::eac::{
    detect_source, report, select, Discovered, Engine, Manifest, Phase, Run, Seeds, Selection,
    Summary,
};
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

/// Has each dataset's SDK validate --args, and checks the credentials the
/// run's phases need, before the run is created, so neither leaves anything
/// behind.
pub fn start_run(
    engine: &mut Engine,
    found: &[Discovered],
    selection: Selection,
    run_args: &JudgedRunArgs,
    phases: &[Phase],
    uploading: bool,
) -> Result<(Run, Manifest)> {
    let mut datasets = select(found, &selection)?;
    for f in found {
        let Some(offline) = &f.offline else {
            detail!("{} has no offline runner, skipping", f.name);
            continue;
        };
        let kept = datasets
            .iter()
            .find(|d| d.name == f.name)
            .map_or(0, |d| d.cases.len());
        info!(
            "{:<24} {kept}/{} cases  {}",
            f.name,
            offline.cases.len(),
            f.file
        );
    }
    let args = run_args.run.args.clone().unwrap_or_default();
    let judge_args = run_args.judge.judge_args.clone().unwrap_or_default();
    check_judge_args(
        &judge_args,
        datasets
            .iter()
            .flat_map(|d| d.cases.iter().flat_map(|c| &c.judges)),
    )?;
    for d in &mut datasets {
        d.judge_args = judge_args.clone();
        engine.validate_args(d, Mode::Offline, &args)?;
    }
    engine.check_credentials(&datasets, phases, uploading)?;

    let run = Run::create(&engine.config().artifacts)?;
    let m = Manifest {
        shard: selection.shard,
        datasets,
        ..new_manifest(engine, &run, &run_args.run)
    };
    run.write_manifest(&m)?;
    Ok((run, m))
}

pub fn new_manifest(engine: &Engine, run: &Run, run_args: &RunArgs) -> Manifest {
    Manifest {
        id: run.id.clone(),
        created_at: Utc::now(),
        variant: run_args.variant.clone(),
        metadata: run_args.meta.iter().cloned().collect(),
        source: detect_source(&engine.config().root),
        ..Default::default()
    }
}

pub fn seed_run(engine: &mut Engine, run: &Run, m: &Manifest) -> Result<Seeds> {
    report::phase("seed");
    let seeds = engine.seed(m)?;
    run.write_seeds(&seeds)?;
    Ok(seeds)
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

pub fn judge_run(engine: &mut Engine, run: &Run, m: &Manifest, uploading: bool) -> Result<Summary> {
    report::phase("judge");
    let (summary, results) = engine.judge(run, m)?;
    run.write_summary(&summary)?;
    run.write_results(&results)?;
    report::print_summary(&summary);
    if uploading && engine.uploads(m) {
        report::phase("upload");
        engine.upload(run, m, &summary, &results)?;
    }
    Ok(summary)
}

/// Rejects --judge-args for judges the run doesn't use. Each SDK only checks
/// args for its own judges, so a misspelled name would otherwise be ignored.
pub fn check_judge_args<'a>(
    judge_args: &Object,
    judges: impl IntoIterator<Item = &'a String>,
) -> Result<()> {
    let used: HashSet<&str> = judges.into_iter().map(String::as_str).collect();
    let unknown: Vec<&str> = judge_args
        .keys()
        .map(String::as_str)
        .filter(|name| !used.contains(name))
        .collect();
    if !unknown.is_empty() {
        let mut used: Vec<&str> = used.into_iter().collect();
        used.sort_unstable();
        let used = if used.is_empty() {
            "(none)".to_string()
        } else {
            used.join(", ")
        };
        bail!(
            "--judge-args names {}, but no judge in this run is called that; its judges: {used}",
            unknown.join(", ")
        );
    }
    Ok(())
}

/// Opens an existing run for a command of mode, which only works on runs of
/// that mode.
pub fn open_run(
    engine: &Engine,
    run_ref: &RunRef,
    mode: Mode,
    command: &str,
) -> Result<(Run, Manifest)> {
    let (run, m) = run_ref.open(engine)?;
    if mode_of(&m) != mode {
        bail!(
            "run {} is an {} run, and 'eac {} {command}' only works on {} runs",
            run.id,
            mode_name(mode_of(&m)),
            mode_name(mode),
            mode_name(mode)
        );
    }
    Ok((run, m))
}

pub fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Offline => "offline",
        Mode::Online => "online",
    }
}

pub fn mode_of(m: &Manifest) -> Mode {
    if m.online {
        Mode::Online
    } else {
        Mode::Offline
    }
}

/// Offline runs fail on any failure or error. Online runs never fail.
pub fn fail_on(summary: Summary) -> Result<()> {
    if !summary.online && (summary.failed > 0 || summary.errors > 0) {
        return Err(FailedRun {
            failed: summary.failed,
            errors: summary.errors,
        }
        .into());
    }
    Ok(())
}
