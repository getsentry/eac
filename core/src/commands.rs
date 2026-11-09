use std::collections::HashSet;
use std::fs;
use std::path::Path;
use std::time::Duration;

use anyhow::{bail, Context, Result};
use chrono::{DateTime, SecondsFormat, Utc};
use serde_json::{json, Value};

use crate::eval::{
    detect_source, report, seed_id, select, ArmRef, Dataset, Discovered, Engine, Manifest, Run,
    Seeds, Selection, Summary, Window,
};
use crate::schema::{Comparison, Mode, Object, OfflineInfo};
use crate::{FailedRun, KeepSeeds, NoUpload, Project, RunArgs, RunRef, Scope, Select, ShardArgs};

pub fn list(scope: &Scope, sel: &Select) -> Result<()> {
    let mut engine = scope.project.engine()?;
    let found = scope.discover(&mut engine)?;
    // With a selection, show what a run would pick; otherwise every case.
    let picked = if sel.is_empty() {
        None
    } else {
        Some(select(&found, &sel.selection(None))?)
    };

    for d in &found {
        let mut about = Vec::new();
        match &d.offline {
            Some(o) => {
                about.push(format!("{} cases", o.cases.len()));
                let splits = splits_of(o);
                if !splits.is_empty() {
                    about.push(format!("splits: {}", splits.join(" ")));
                }
                if !o.comparisons.is_empty() {
                    let names: Vec<&str> = o.comparisons.iter().map(|c| c.name.as_str()).collect();
                    about.push(format!("comparisons: {}", names.join(" ")));
                }
            }
            None => about.push("no offline runner".to_string()),
        }
        if let Some(online) = &d.online {
            about.push(format!("online: {}", online.judges.join(" ")));
        }
        info!("{:<24} {}  {}", d.name, about.join(", "), d.file_name());

        let cases: Vec<_> = match &picked {
            Some(picked) => picked
                .iter()
                .filter(|p| p.path == d.path)
                .flat_map(|p| &p.cases)
                .collect(),
            None => d.offline.iter().flat_map(|o| &o.cases).collect(),
        };
        for c in cases {
            let splits = if c.splits.is_empty() {
                String::new()
            } else {
                format!("  [{}]", c.splits.join(" "))
            };
            let disabled = if c.enabled { "" } else { "  (disabled)" };
            detail!("{}/{}{splits}{disabled}", d.name, c.name);
        }
    }
    Ok(())
}

/// Everything a client such as a web UI needs to offer a dataset's runs.
pub fn catalog(scope: &Scope, output: Option<&Path>) -> Result<()> {
    let mut engine = scope.project.engine()?;
    let found = scope.discover(&mut engine)?;
    let entries: Vec<Value> = found
        .iter()
        .map(|d| {
            json!({
                "name": d.name,
                "path": d.path,
                "runtime": d.runtime,
                "agent": d.agent,
                "offline": d.offline.as_ref().map(|o| json!({
                    "cases": o.cases.iter().map(|c| json!({
                        "name": c.name,
                        "splits": c.splits,
                        "enabled": c.enabled,
                    })).collect::<Vec<_>>(),
                    "splits": splits_of(o),
                    "comparisons": o.comparisons,
                    "sharding": o.sharding,
                    "shard_count": o.sharding.shard_count(o.cases.iter().filter(|c| c.enabled).count()),
                    "args_schema": o.args_schema,
                })),
                "online": d.online.as_ref().map(|o| json!({
                    "judges": o.judges,
                    "args_schema": o.args_schema,
                })),
                "judge_args_schemas": d.judge_args_schemas,
            })
        })
        .collect();
    let text = serde_json::to_string_pretty(&entries)?;
    match output {
        Some(path) => {
            if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
                fs::create_dir_all(dir)?;
            }
            fs::write(path, text + "\n").with_context(|| format!("writing {}", path.display()))?;
            info!("wrote {}", path.display());
        }
        None => println!("{text}"),
    }
    Ok(())
}

/// Creates a run and sets up its seeds, printing the run id on stdout so CI
/// can pass it to the later phases.
pub fn seed(scope: &Scope, sel: &Select, shard: &ShardArgs, run_args: &RunArgs) -> Result<()> {
    let mut engine = scope.project.engine()?;
    let found = scope.discover(&mut engine)?;
    engine.check_plugins(false)?;
    let (run, m) = start_run(&mut engine, &found, sel.selection(Some(shard)), run_args)?;
    seed_run(&mut engine, &run, &m)?;
    info!("run {}", run.id);
    println!("{}", run.id);
    Ok(())
}

/// Tears down a run's uncached seeds; cached ones stay for later runs.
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
    teardown_uncached(&mut engine, &seeds)
}

/// Runs the system under test against a seeded run.
pub fn run(project: &Project, run_ref: &RunRef) -> Result<()> {
    let mut engine = project.engine()?;
    let (run, m) = run_ref.open(&engine)?;
    let seeds = run.read_seeds()?;
    report::phase("run");
    engine.execute(&run, &m, &seeds)?;
    info!("run {}", run.id);
    Ok(())
}

/// Re-scores a run's recorded outputs without re-running the system.
pub fn judge(project: &Project, run_ref: &RunRef, upload: &NoUpload) -> Result<()> {
    let mut engine = project.engine()?;
    let (run, m) = run_ref.open(&engine)?;
    engine.check_plugins(!upload.no_upload)?;
    let summary = judge_run(&mut engine, &run, &m, !upload.no_upload)?;
    fail_on(summary)
}

/// Seed, run and judge in one go, tearing down uncached seeds after.
pub fn execute(
    scope: &Scope,
    sel: &Select,
    shard: &ShardArgs,
    run_args: &RunArgs,
    keep: &KeepSeeds,
    upload: &NoUpload,
) -> Result<()> {
    let uploading = !upload.no_upload;
    let mut engine = scope.project.engine()?;
    let found = scope.discover(&mut engine)?;
    engine.check_plugins(uploading)?;
    let (run, m) = start_run(&mut engine, &found, sel.selection(Some(shard)), run_args)?;
    let seeds = seed_run(&mut engine, &run, &m)?;

    let result = (|| {
        report::phase("run");
        engine.execute(&run, &m, &seeds)?;
        judge_run(&mut engine, &run, &m, uploading)
    })();
    if !keep.keep_seeds {
        let _ = teardown_uncached(&mut engine, &seeds);
    }
    fail_on(result?)
}

/// Runs each arm of the named comparison as its own run, then prints the
/// arms side by side. It reports rather than gates, so it exits 0.
pub fn compare(
    name: &str,
    scope: &Scope,
    sel: &Select,
    base_args: Object,
    judge_args: Object,
    meta: Vec<(String, String)>,
    keep: &KeepSeeds,
    upload: &NoUpload,
) -> Result<()> {
    let uploading = !upload.no_upload;
    let mut engine = scope.project.engine()?;
    let found = scope.discover(&mut engine)?;
    let with: Vec<(&Discovered, &Comparison)> = found
        .iter()
        .filter_map(|d| {
            Some((
                d,
                d.offline
                    .as_ref()?
                    .comparisons
                    .iter()
                    .find(|c| c.name == name)?,
            ))
        })
        .collect();
    if with.is_empty() {
        let available: Vec<String> = found
            .iter()
            .flat_map(|d| {
                d.offline
                    .iter()
                    .flat_map(|o| &o.comparisons)
                    .map(move |c| format!("{}.{}", d.name, c.name))
            })
            .collect();
        let available = if available.is_empty() {
            "(none)".to_string()
        } else {
            available.join(", ")
        };
        bail!("no selected dataset has a comparison named {name:?}; available: {available}");
    }
    engine.check_plugins(uploading)?;
    let run_args = RunArgs {
        args: Some(base_args),
        judge_args: Some(judge_args),
        variant: None,
        meta,
    };
    for (d, comparison) in with {
        compare_dataset(&mut engine, d, comparison, sel, &run_args, keep, uploading)?;
    }
    Ok(())
}

fn compare_dataset(
    engine: &mut Engine,
    d: &Discovered,
    comparison: &Comparison,
    sel: &Select,
    run_args: &RunArgs,
    keep: &KeepSeeds,
    uploading: bool,
) -> Result<()> {
    let label = format!("{}.{}", d.name, comparison.name);
    let names: Vec<&str> = comparison.arms.iter().map(|a| a.name.as_str()).collect();
    if names.len() < 2 {
        bail!("{label} needs at least two arms");
    }
    if names.iter().collect::<HashSet<_>>().len() != names.len() {
        bail!("{label} has duplicate arm names: {}", names.join(", "));
    }
    if let Some(arm) = comparison.arms.iter().find(|a| a.sha.is_some()) {
        bail!(
            "{label} arm {} pins a commit, but eac compares args locally: check the commit out and run it with --variant",
            arm.name
        );
    }

    // The comparison's split picks cases like --split does, disabled ones included.
    let mut selection = sel.selection(None);
    if let Some(split) = &comparison.split {
        if selection.splits.is_empty() {
            selection.splits.push(split.clone());
        }
    }
    let mut base = select(std::slice::from_ref(d), &selection)?.remove(0);
    base.judge_args = run_args.judge_args.clone().unwrap_or_default();
    check_judge_args(&base.judge_args, base.cases.iter().flat_map(|c| &c.judges))?;
    if let Some(split) = &comparison.split {
        base.cases.retain(|c| c.splits.contains(split));
        if base.cases.is_empty() {
            bail!(
                "no selected case of {} is in split {split:?}, which {label} compares",
                d.name
            );
        }
    }
    info!(
        "{:<24} {} cases, arms: {}",
        label,
        base.cases.len(),
        names.join(" ")
    );

    // Check every arm's args before setting anything up.
    let base_args = run_args.args.clone().unwrap_or_default();
    let mut arms: Vec<(String, Dataset)> = Vec::new();
    for arm in &comparison.arms {
        let mut args = base_args.clone();
        args.extend(arm.args.clone());
        let mut dataset = base.clone();
        engine
            .validate_args(&mut dataset, Mode::Offline, &args)
            .with_context(|| format!("{label} arm {}", arm.name))?;
        arms.push((arm.name.clone(), dataset));
    }

    // Each arm seeds for itself: cached seeds are shared through the seed
    // cache, while uncached ones (which the agent may change) are fresh.
    let mut rows = Vec::new();
    for (arm, dataset) in arms {
        let run = Run::create(&engine.config().artifacts)?;
        let m = Manifest {
            variant: Some(arm.clone()),
            comparison: Some(ArmRef {
                comparison: comparison.name.clone(),
                arm: arm.clone(),
            }),
            datasets: vec![dataset],
            ..new_manifest(engine, &run, run_args)
        };
        run.write_manifest(&m)?;
        report::phase(&format!("arm {arm}"));
        info!("run {}", run.id);
        let seeds = seed_run(engine, &run, &m)?;
        let result = (|| {
            report::phase("run");
            engine.execute(&run, &m, &seeds)?;
            judge_run(engine, &run, &m, uploading)
        })();
        if !keep.keep_seeds {
            let _ = teardown_uncached(engine, &seeds);
        }
        rows.push((arm, run.id.clone(), result?));
    }
    report::print_comparison(&format!("compare {label}"), &rows);
    Ok(())
}

/// Prints the most shards any selected dataset plans, for CI to fan out.
pub fn shards(scope: &Scope, sel: &Select) -> Result<()> {
    let mut engine = scope.project.engine()?;
    let found = scope.discover(&mut engine)?;
    let datasets = select(&found, &sel.selection(None))?;
    let mut most = 1;
    for d in &datasets {
        let sharding = found
            .iter()
            .find(|f| f.path == d.path)
            .and_then(|f| f.offline.as_ref())
            .map(|o| o.sharding)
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
        // Every dataset, not just the ones under -C: a seed is only unused if
        // no case anywhere needs it.
        report::phase("discover");
        let datasets = engine.config().datasets.clone();
        let found = engine.discover(&datasets)?;
        let used: HashSet<String> = found
            .iter()
            .flat_map(|d| {
                d.offline
                    .iter()
                    .flat_map(|o| &o.cases)
                    .flat_map(|c| &c.seeds)
                    .filter(|s| s.cache)
                    .map(|s| seed_id(&d.runtime, s))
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

/// Uploads an already-judged run again.
pub fn upload(project: &Project, run_ref: &RunRef) -> Result<()> {
    let mut engine = project.engine()?;
    if engine.config().upload.is_empty() {
        bail!("no upload plugins: add `upload: <plugin>` to eac.yml");
    }
    let (run, m) = run_ref.open(&engine)?;
    let summary = run.read_summary()?;
    let results = run.read_results()?;
    engine.check_plugins(true)?;
    report::phase("upload");
    engine.upload(&run, &m, &summary, &results)
}

/// Prints the protocol's JSON Schema, which the SDKs' types are generated from.
pub fn schema() -> Result<()> {
    println!(
        "{}",
        serde_json::to_string_pretty(&crate::schema::document())?
    );
    Ok(())
}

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
    let found = scope.discover(&mut engine)?;
    engine.check_plugins(uploading)?;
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
        let mut dataset = d.to_dataset(vec![]);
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

/// Picks the cases, has each dataset's SDK check --args, then creates a run
/// and writes its manifest. Nothing is set up until the args pass.
fn start_run(
    engine: &mut Engine,
    found: &[Discovered],
    selection: Selection,
    run_args: &RunArgs,
) -> Result<(Run, Manifest)> {
    let mut datasets = select(found, &selection)?;
    for f in found {
        let Some(offline) = &f.offline else {
            detail!("{} has no offline runner, skipping", f.name);
            continue;
        };
        let kept = datasets
            .iter()
            .find(|d| d.path == f.path)
            .map_or(0, |d| d.cases.len());
        info!(
            "{:<24} {kept}/{} cases  {}",
            f.name,
            offline.cases.len(),
            f.file_name()
        );
    }
    let args = run_args.args.clone().unwrap_or_default();
    let judge_args = run_args.judge_args.clone().unwrap_or_default();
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

    let run = Run::create(&engine.config().artifacts)?;
    let m = Manifest {
        shard: selection.shard,
        datasets,
        ..new_manifest(engine, &run, run_args)
    };
    run.write_manifest(&m)?;
    Ok((run, m))
}

fn new_manifest(engine: &Engine, run: &Run, run_args: &RunArgs) -> Manifest {
    Manifest {
        id: run.id.clone(),
        created_at: Utc::now(),
        variant: run_args.variant.clone(),
        metadata: run_args.meta.iter().cloned().collect(),
        source: detect_source(&engine.config().root),
        ..Default::default()
    }
}

fn seed_run(engine: &mut Engine, run: &Run, m: &Manifest) -> Result<Seeds> {
    report::phase("seed");
    let seeds = engine.seed(m)?;
    run.write_seeds(&seeds)?;
    Ok(seeds)
}

/// Quiet when every seed is cached.
fn teardown_uncached(engine: &mut Engine, seeds: &Seeds) -> Result<()> {
    let uncached: Vec<_> = seeds.seeds.values().filter(|e| !e.cached).collect();
    if uncached.is_empty() {
        return Ok(());
    }
    report::phase("teardown");
    engine.teardown(uncached)
}

/// Scores the run, writes its summary and results, and uploads them.
fn judge_run(engine: &mut Engine, run: &Run, m: &Manifest, uploading: bool) -> Result<Summary> {
    report::phase("judge");
    let (summary, results) = engine.judge(run, m)?;
    run.write_summary(&summary)?;
    run.write_results(&results)?;
    report::print_summary(&summary);
    if uploading && !engine.config().upload.is_empty() {
        report::phase("upload");
        engine.upload(run, m, &summary, &results)?;
    }
    Ok(summary)
}

/// Fails on --judge-args for a judge none of the run's datasets use. Each
/// dataset's SDK only checks the args for its own judges, so a misspelled
/// name would otherwise be ignored.
fn check_judge_args<'a>(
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

/// Offline runs fail on any non-pass; online runs never fail.
fn fail_on(summary: Summary) -> Result<()> {
    if !summary.online && (summary.failed > 0 || summary.errors > 0) {
        return Err(FailedRun {
            failed: summary.failed,
            errors: summary.errors,
        }
        .into());
    }
    Ok(())
}

fn splits_of(o: &OfflineInfo) -> Vec<&str> {
    let mut splits: Vec<&str> = o
        .cases
        .iter()
        .flat_map(|c| &c.splits)
        .map(String::as_str)
        .collect();
    splits.sort_unstable();
    splits.dedup();
    splits
}

pub fn parse_object(s: &str) -> Result<Object, String> {
    serde_json::from_str(s).map_err(|e| format!("expected a JSON object: {e}"))
}

pub fn parse_meta(s: &str) -> Result<(String, String), String> {
    match s.split_once('=') {
        Some((key, value)) if !key.is_empty() => Ok((key.to_string(), value.to_string())),
        _ => Err("expected KEY=VALUE".to_string()),
    }
}

/// Parses a Go-style duration such as "30m", "1h30m" or "1.5h".
pub fn parse_duration(s: &str) -> Result<Duration, String> {
    let invalid = || format!("invalid duration {s:?}, e.g. 30m, 1h, 24h");
    let mut rest = s.strip_prefix('+').unwrap_or(s);
    if rest.starts_with('-') {
        return Err("must be positive, e.g. 30m, 1h, 24h".to_string());
    }
    if rest == "0" {
        return Ok(Duration::ZERO);
    }
    if rest.is_empty() {
        return Err(invalid());
    }
    let mut seconds = 0.0;
    while !rest.is_empty() {
        let number_end = rest
            .find(|c: char| !(c.is_ascii_digit() || c == '.'))
            .unwrap_or(rest.len());
        let value: f64 = rest[..number_end].parse().map_err(|_| invalid())?;
        rest = &rest[number_end..];
        let unit_end = rest
            .find(|c: char| c.is_ascii_digit() || c == '.')
            .unwrap_or(rest.len());
        let unit = match &rest[..unit_end] {
            "ns" => 1e-9,
            "us" | "µs" | "μs" => 1e-6,
            "ms" => 1e-3,
            "s" => 1.0,
            "m" => 60.0,
            "h" => 3600.0,
            _ => return Err(invalid()),
        };
        seconds += value * unit;
        rest = &rest[unit_end..];
    }
    Duration::try_from_secs_f64(seconds).map_err(|_| invalid())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations() {
        assert_eq!(parse_duration("30m"), Ok(Duration::from_secs(1800)));
        assert_eq!(parse_duration("1h30m"), Ok(Duration::from_secs(5400)));
        assert_eq!(parse_duration("1.5h"), Ok(Duration::from_secs(5400)));
        assert_eq!(parse_duration("0"), Ok(Duration::ZERO));
        assert!(parse_duration("").is_err());
        assert!(parse_duration("10").is_err());
        assert!(parse_duration("h").is_err());
        assert!(parse_duration("1d").is_err());
        assert!(parse_duration("-1h").is_err());
    }

    #[test]
    fn meta_and_args() {
        assert_eq!(
            parse_meta("team=evals=x"),
            Ok(("team".into(), "evals=x".into()))
        );
        assert!(parse_meta("=x").is_err());
        assert!(parse_meta("nope").is_err());
        assert!(parse_object(r#"{"model": "big"}"#).is_ok());
        assert!(parse_object("[1]").is_err());
    }
}
