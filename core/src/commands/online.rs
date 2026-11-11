use std::time::Duration;

use anyhow::{bail, Context, Result};
use chrono::{DateTime, SecondsFormat, Utc};

use super::runs::{check_judge_args, judge_run, new_manifest};
use crate::cli::{Concurrency, NoUpload, RunArgs, Scope};
use crate::eac::{report, Manifest, Run, Window};
use crate::schema::Mode;

/// The window flags as given, before `online_judge` checks them.
pub struct OnlineWindow {
    pub since: Duration,
    pub end: Option<String>,
    pub limit: i64,
}

/// Fetches production records in the window and judges them. Online runs
/// report each judge's mean and never fail.
pub fn online_judge(
    scope: &Scope,
    judges: &[String],
    window: &OnlineWindow,
    run_args: &RunArgs,
    concurrency: &Concurrency,
    upload: &NoUpload,
) -> Result<()> {
    if window.since.is_zero() {
        bail!("--since must be positive, e.g. 30m, 1h, 24h");
    }
    if window.limit < 1 {
        bail!("--limit must be at least 1, got {}", window.limit);
    }
    if judges.is_empty() {
        bail!("--judge is required; 'eac list' shows each dataset's online judges");
    }
    let mut picked: Vec<String> = Vec::new();
    for name in judges {
        if !picked.contains(name) {
            picked.push(name.clone());
        }
    }
    let end = match &window.end {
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

    let uploading = !upload.no_upload;
    let mut engine = scope.project.engine()?;
    engine.set_concurrency(concurrency.concurrency);
    let found = scope.discover_online(&mut engine)?;
    engine.check_providers(Mode::Online, uploading)?;
    let args = run_args.args.clone().unwrap_or_default();
    let judge_args = run_args.judge_args.clone().unwrap_or_default();
    check_judge_args(&judge_args, &picked)?;
    let mut datasets = Vec::new();
    for d in &found {
        let Some(online) = &d.online else {
            detail!("{} has no online runner, skipping", d.name);
            continue;
        };
        let unknown: Vec<&str> = picked
            .iter()
            .filter(|j| !online.judges.contains(j))
            .map(String::as_str)
            .collect();
        if !unknown.is_empty() {
            bail!(
                "dataset {} has no online judge {}; available: {}",
                d.name,
                unknown.join(", "),
                online.judges.join(", ")
            );
        }
        let mut dataset = d.to_dataset(Mode::Online, vec![]);
        dataset.judges = picked.clone();
        dataset.judge_args = judge_args.clone();
        engine.validate_args(&mut dataset, Mode::Online, &args)?;
        datasets.push(dataset);
    }
    if datasets.is_empty() {
        bail!("no selected dataset has an online runner");
    }

    let rfc3339 = |t: DateTime<Utc>| t.to_rfc3339_opts(SecondsFormat::Secs, true);
    let window = Window {
        since: rfc3339(start),
        until: rfc3339(end),
        limit: window.limit as usize,
    };
    report::phase("fetch");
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
        ..new_manifest(&engine, &run, run_args)
    };
    run.write_manifest(&m)?;
    for out in &outputs {
        run.write_output(out)?;
    }
    judge_run(&mut engine, &run, &m, uploading)?;
    Ok(())
}
