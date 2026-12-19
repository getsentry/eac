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
    let mut d = online_dataset(&mut engine, &a.scope)?;
    engine.validate_args(&mut d, &a.run_flags.args.clone().unwrap_or_default())?;
    engine.check_credentials(&d, &[Phase::Execute])?;
    let (run, _) = execute_run(&mut engine, d, window, &a.run_flags)?;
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
        let (last, last_args) = (m.dataset.judges.clone(), m.dataset.judge_args.clone());
        if last.is_empty() {
            bail!(
                "--judge is required, since run {} hasn't been judged yet; 'eac list' shows the dataset's online judges",
                run.id
            );
        }
        (last, a.judge_args.clone().unwrap_or(last_args))
    } else {
        (a.judges.clone(), a.judge_args.clone().unwrap_or_default())
    };
    pick_judges(&mut m.dataset, &judges, &judge_args)?;
    let args = m.dataset.args.clone();
    engine.validate_args(&mut m.dataset, &args)?;
    // Recorded, so results and a later re-judge use these judges.
    run.write_manifest(&m)?;
    engine.check_credentials(&m.dataset, &[Phase::Judge])?;
    judge_run(&mut engine, &run, &m)?;
    Ok(())
}

/// Collects production runs from the window and judges them, checking the
/// judges before fetching anything.
pub fn run(a: &OnlineRunArgs) -> Result<()> {
    let window = parse_window(&a.window)?;
    if a.judges.is_empty() {
        bail!("--judge is required; 'eac list' shows the dataset's online judges");
    }
    let mut engine = a.scope.project.engine()?;
    engine.set_concurrency(a.concurrency);
    let mut d = online_dataset(&mut engine, &a.scope)?;
    pick_judges(&mut d, &a.judges, &a.judge_args.clone().unwrap_or_default())?;
    engine.validate_args(&mut d, &a.run_flags.args.clone().unwrap_or_default())?;
    engine.check_credentials(&d, &[Phase::Execute, Phase::Judge])?;
    let (run, m) = execute_run(&mut engine, d, window, &a.run_flags)?;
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

/// The dataset's online section, for a new run.
fn online_dataset(engine: &mut Engine, scope: &Scope) -> Result<Dataset> {
    Ok(scope.discover(engine, Mode::Online)?.to_dataset(Mode::Online, vec![]))
}

/// Sets the judges to score with. Fails on judges the dataset doesn't have,
/// or --judge-args for judges that weren't picked.
fn pick_judges(d: &mut Dataset, judges: &[String], judge_args: &Object) -> Result<()> {
    let mut picked: Vec<String> = Vec::new();
    for name in judges {
        if !picked.contains(name) {
            picked.push(name.clone());
        }
    }
    check_judge_args(judge_args, &picked)?;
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
    d.judges = picked;
    d.judge_args = judge_args.clone();
    Ok(())
}

/// Collects the dataset's production runs in the window into a new run.
fn execute_run(
    engine: &mut Engine,
    mut d: Dataset,
    window: Window,
    run_flags: &RunFlags,
) -> Result<(Run, Manifest)> {
    report::phase("execute");
    let sampled = if window.sample_rate < 1.0 {
        format!(", sample rate {}", window.sample_rate)
    } else {
        String::new()
    };
    detail!("{} -> {}, up to {}{sampled}", window.since, window.until, window.limit);
    let outputs = engine.execute_online(&mut d, &window)?;
    let mut m = Manifest::new(d, run_flags.meta.iter().cloned().collect());
    m.online = true;
    m.window = Some(window);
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
