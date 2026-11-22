//! `eac online`: score what the system already did in production.

use anyhow::{bail, Context, Result};
use chrono::{DateTime, SecondsFormat, Utc};

use super::runs::{check_judge_args, create_run, judge_run, open_run};
use crate::cli::{OnlineExecuteArgs, OnlineJudgeArgs, OnlineRunArgs, RunFlags, Scope, WindowFlags};
use crate::eac::{Dataset, Engine, Manifest, Phase, Run};
use crate::report::{self, join_or_none};
use crate::schema::{Mode, Object, Window};

/// Collects production runs from the window into a new run, printing its
/// id on stdout so CI can pass it to `eac online judge`.
pub fn execute(a: &OnlineExecuteArgs) -> Result<()> {
    let window = parse_window(&a.window)?;
    let mut engine = a.scope.project.engine()?;
    let mut datasets = online_datasets(&mut engine, &a.scope)?;
    validate_args(&mut engine, &mut datasets, &a.run_flags)?;
    engine.check_credentials(&datasets, &[Phase::Execute])?;
    let (run, _) = execute_run(&mut engine, datasets, window, &a.run_flags)?;
    info!("run {}", run.id);
    println!("{}", run.id);
    Ok(())
}

/// Scores a collected run's cases with the judges picked, or else the ones
/// it was last judged with. Online runs report each judge's mean and never
/// fail.
pub fn judge(a: &OnlineJudgeArgs) -> Result<()> {
    let mut engine = a.project.engine()?;
    engine.set_concurrency(a.concurrency);
    let (run, mut m) = open_run(&engine, &a.run, Mode::Online, "judge")?;
    let (judges, judge_args) = if a.judges.is_empty() {
        // Every dataset in an online run is judged with the same judges.
        let (last, last_args) = (m.datasets.first())
            .map(|d| (d.judges.clone(), d.judge_args.clone()))
            .unwrap_or_default();
        if last.is_empty() {
            bail!(
                "--judge is required, since run {} hasn't been judged yet; 'eac list' shows each dataset's online judges",
                run.id
            );
        }
        (last, a.judge_args.clone().unwrap_or(last_args))
    } else {
        (a.judges.clone(), a.judge_args.clone().unwrap_or_default())
    };
    pick_judges(&mut m.datasets, &judges, &judge_args)?;
    for d in &mut m.datasets {
        let args = d.args.clone();
        engine.validate_args(d, &args)?;
    }
    // Recorded, so results and a later re-judge use these judges.
    run.write_manifest(&m)?;
    engine.check_credentials(&m.datasets, &[Phase::Judge])?;
    judge_run(&mut engine, &run, &m)?;
    Ok(())
}

/// Collects production runs from the window and judges them, checking the
/// judges before fetching anything.
pub fn run(a: &OnlineRunArgs) -> Result<()> {
    let window = parse_window(&a.window)?;
    if a.judges.is_empty() {
        bail!("--judge is required; 'eac list' shows each dataset's online judges");
    }
    let mut engine = a.scope.project.engine()?;
    engine.set_concurrency(a.concurrency);
    let mut datasets = online_datasets(&mut engine, &a.scope)?;
    pick_judges(&mut datasets, &a.judges, &a.judge_args.clone().unwrap_or_default())?;
    validate_args(&mut engine, &mut datasets, &a.run_flags)?;
    engine.check_credentials(&datasets, &[Phase::Execute, Phase::Judge])?;
    let (run, m) = execute_run(&mut engine, datasets, window, &a.run_flags)?;
    judge_run(&mut engine, &run, &m)?;
    Ok(())
}

/// The window the flags give, ending now unless --window-end says otherwise.
fn parse_window(flags: &WindowFlags) -> Result<Window> {
    if flags.since.is_zero() {
        bail!("--since must be positive, e.g. 30m, 1h, 24h");
    }
    if flags.limit < 1 {
        bail!("--limit must be at least 1, got {}", flags.limit);
    }
    let end = match &flags.window_end {
        Some(time) => DateTime::parse_from_rfc3339(time)
            .with_context(|| {
                format!("--window-end {time:?} isn't an RFC 3339 time, e.g. 2026-10-31T12:00:00Z")
            })?
            .with_timezone(&Utc),
        None => Utc::now(),
    };
    let start = (chrono::Duration::from_std(flags.since).ok())
        .and_then(|d| end.checked_sub_signed(d))
        .context("--since is too far back")?;
    let rfc3339 = |t: DateTime<Utc>| t.to_rfc3339_opts(SecondsFormat::Secs, true);
    Ok(Window {
        since: rfc3339(start),
        until: rfc3339(end),
        limit: flags.limit as usize,
        sample_rate: flags.sample_rate,
    })
}

/// The selected datasets that run online, as a new run's datasets.
fn online_datasets(engine: &mut Engine, scope: &Scope) -> Result<Vec<Dataset>> {
    let found = scope.discover(engine, Some(Mode::Online))?;
    if found.is_empty() {
        bail!("no selected dataset has an online runner");
    }
    Ok(found.iter().map(|d| d.to_dataset(Mode::Online, vec![])).collect())
}

/// Has each dataset's SDK check --args, filling in their defaults.
fn validate_args(
    engine: &mut Engine,
    datasets: &mut [Dataset],
    run_flags: &RunFlags,
) -> Result<()> {
    let args = run_flags.args.clone().unwrap_or_default();
    for d in datasets {
        engine.validate_args(d, &args)?;
    }
    Ok(())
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
        let unknown: Vec<&str> =
            picked.iter().map(String::as_str).filter(|j| !available.contains(j)).collect();
        if !unknown.is_empty() {
            bail!(
                "dataset {} has no online judge {}; available: {}",
                d.name,
                unknown.join(", "),
                join_or_none(available)
            );
        }
        d.judges = picked.clone();
        d.judge_args = judge_args.clone();
    }
    Ok(())
}

/// Collects each dataset's production runs in the window into a new run.
fn execute_run(
    engine: &mut Engine,
    mut datasets: Vec<Dataset>,
    window: Window,
    run_flags: &RunFlags,
) -> Result<(Run, Manifest)> {
    report::phase("execute");
    let sampled = if window.sample_rate < 1.0 {
        format!(", sample rate {}", window.sample_rate)
    } else {
        String::new()
    };
    detail!("{} -> {}, up to {} per dataset{sampled}", window.since, window.until, window.limit);
    let outputs = engine.execute_online(&mut datasets, &window)?;
    let m = Manifest {
        online: true,
        window: Some(window),
        metadata: run_flags.meta.iter().cloned().collect(),
        datasets,
        ..Default::default()
    };
    let (run, m) = create_run(engine, m)?;
    for out in &outputs {
        run.write_output(out)?;
    }
    // Nothing collected means nothing saved.
    if !outputs.is_empty() {
        report::saved(&run.outputs_dir());
    }
    Ok((run, m))
}
