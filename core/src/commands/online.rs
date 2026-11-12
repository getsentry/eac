use anyhow::{bail, Context, Result};
use chrono::{DateTime, SecondsFormat, Utc};

use super::runs::{check_judge_args, judge_run, new_manifest, open_run};
use crate::cli::{
    Concurrency, JudgeArgs, JudgedRunArgs, NoUpload, Project, RunArgs, RunRef, Scope, WindowArgs,
};
use crate::eac::{report, Dataset, Discovered, Engine, Manifest, Phase, Run, Window};
use crate::schema::{Mode, Object};

/// Collects production records from the window into a new run, printing its
/// id on stdout so CI can pass it to `eac online judge`.
pub fn online_collect(scope: &Scope, window: &WindowArgs, run_args: &RunArgs) -> Result<()> {
    let window = parse_window(window)?;
    let mut engine = scope.project.engine()?;
    let found = scope.discover_online(&mut engine)?;
    let mut datasets = online_datasets(&found)?;
    let args = run_args.args.clone().unwrap_or_default();
    for d in &mut datasets {
        engine.validate_args(d, Mode::Online, &args)?;
    }
    engine.check_credentials(&datasets, &[Phase::Collect], false)?;
    let (run, _) = collect_run(&mut engine, datasets, window, run_args)?;
    info!("run {}", run.id);
    println!("{}", run.id);
    Ok(())
}

/// Scores a collected run's records with the judges picked, or else the ones
/// it was last judged with. Online runs report each judge's mean and never
/// fail.
pub fn online_judge(
    project: &Project,
    run_ref: &RunRef,
    judges: &[String],
    judge_args: &JudgeArgs,
    concurrency: &Concurrency,
    upload: &NoUpload,
) -> Result<()> {
    let uploading = !upload.no_upload;
    let mut engine = project.engine()?;
    engine.set_concurrency(concurrency.concurrency);
    let (run, mut m) = open_run(&engine, run_ref, Mode::Online, "judge")?;
    // Every dataset in an online run is judged with the same judges.
    let (judges, args) = if judges.is_empty() {
        let (last, last_args) = (m.datasets.first())
            .map(|d| (d.judges.clone(), d.judge_args.clone()))
            .unwrap_or_default();
        if last.is_empty() {
            bail!(
                "--judge is required, since run {} hasn't been judged yet; 'eac list' shows each dataset's online judges",
                run.id
            );
        }
        (last, judge_args.judge_args.clone().unwrap_or(last_args))
    } else {
        let args = judge_args.judge_args.clone().unwrap_or_default();
        (judges.to_vec(), args)
    };
    pick_judges(&mut m.datasets, &judges, &args)?;
    for d in &mut m.datasets {
        let args = d.args.clone();
        engine.validate_args(d, Mode::Online, &args)?;
    }
    // Recorded, so results, uploads and a later re-judge use these judges.
    run.write_manifest(&m)?;
    engine.check_providers(Mode::Online, uploading)?;
    engine.check_credentials(&m.datasets, &[Phase::Judge], uploading)?;
    judge_run(&mut engine, &run, &m, uploading)?;
    Ok(())
}

/// Collects production records from the window and judges them, checking the
/// judges before fetching anything.
pub fn online_run(
    scope: &Scope,
    judges: &[String],
    window: &WindowArgs,
    run_args: &JudgedRunArgs,
    concurrency: &Concurrency,
    upload: &NoUpload,
) -> Result<()> {
    let window = parse_window(window)?;
    if judges.is_empty() {
        bail!("--judge is required; 'eac list' shows each dataset's online judges");
    }
    let uploading = !upload.no_upload;
    let mut engine = scope.project.engine()?;
    engine.set_concurrency(concurrency.concurrency);
    let found = scope.discover_online(&mut engine)?;
    engine.check_providers(Mode::Online, uploading)?;
    let mut datasets = online_datasets(&found)?;
    let judge_args = run_args.judge.judge_args.clone().unwrap_or_default();
    pick_judges(&mut datasets, judges, &judge_args)?;
    let args = run_args.run.args.clone().unwrap_or_default();
    for d in &mut datasets {
        engine.validate_args(d, Mode::Online, &args)?;
    }
    engine.check_credentials(&datasets, &[Phase::Collect, Phase::Judge], uploading)?;
    let (run, m) = collect_run(&mut engine, datasets, window, &run_args.run)?;
    judge_run(&mut engine, &run, &m, uploading)?;
    Ok(())
}

/// The window the flags give, ending now unless --window-end says otherwise.
fn parse_window(window: &WindowArgs) -> Result<Window> {
    if window.since.is_zero() {
        bail!("--since must be positive, e.g. 30m, 1h, 24h");
    }
    if window.limit < 1 {
        bail!("--limit must be at least 1, got {}", window.limit);
    }
    let end = match &window.window_end {
        Some(time) => DateTime::parse_from_rfc3339(time)
            .with_context(|| {
                format!("--window-end {time:?} isn't an RFC 3339 time, e.g. 2026-10-31T12:00:00Z")
            })?
            .with_timezone(&Utc),
        None => Utc::now(),
    };
    let start = chrono::Duration::from_std(window.since)
        .ok()
        .and_then(|d| end.checked_sub_signed(d))
        .context("--since is too far back")?;
    let rfc3339 = |t: DateTime<Utc>| t.to_rfc3339_opts(SecondsFormat::Secs, true);
    Ok(Window {
        since: rfc3339(start),
        until: rfc3339(end),
        limit: window.limit as usize,
    })
}

/// The found datasets that run online, as a new run's datasets.
fn online_datasets(found: &[Discovered]) -> Result<Vec<Dataset>> {
    let mut datasets = Vec::new();
    for d in found {
        if d.online.is_none() {
            detail!("{} has no online runner, skipping", d.name);
            continue;
        }
        datasets.push(d.to_dataset(Mode::Online, vec![]));
    }
    if datasets.is_empty() {
        bail!("no selected dataset has an online runner");
    }
    Ok(datasets)
}

/// Sets the judges every dataset scores with, once each, after checking that
/// each dataset has them and that --judge-args only names them.
fn pick_judges(datasets: &mut [Dataset], judges: &[String], judge_args: &Object) -> Result<()> {
    let mut picked: Vec<String> = Vec::new();
    for name in judges {
        if !picked.contains(name) {
            picked.push(name.clone());
        }
    }
    check_judge_args(judge_args, &picked)?;
    for d in datasets {
        let available: Vec<&str> = d.code.judges.iter().map(|j| j.name.as_str()).collect();
        let unknown: Vec<&str> = (picked.iter())
            .map(String::as_str)
            .filter(|j| !available.contains(j))
            .collect();
        if !unknown.is_empty() {
            bail!(
                "dataset {} has no online judge {}; available: {}",
                d.name,
                unknown.join(", "),
                available.join(", ")
            );
        }
        d.judges = picked.clone();
        d.judge_args = judge_args.clone();
    }
    Ok(())
}

/// Fetches each dataset's records in the window into a new run.
fn collect_run(
    engine: &mut Engine,
    mut datasets: Vec<Dataset>,
    window: Window,
    run_args: &RunArgs,
) -> Result<(Run, Manifest)> {
    report::phase("collect");
    detail!(
        "{} -> {}, up to {} per dataset",
        window.since,
        window.until,
        window.limit
    );
    let outputs = engine.fetch(&mut datasets, &window)?;
    let run = Run::create(&engine.config().artifacts)?;
    let m = Manifest {
        online: true,
        window: Some(window),
        datasets,
        ..new_manifest(engine, &run, run_args)
    };
    run.write_manifest(&m)?;
    for out in &outputs {
        run.write_output(out)?;
    }
    Ok((run, m))
}
