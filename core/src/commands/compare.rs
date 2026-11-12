use std::collections::HashSet;

use anyhow::{bail, Context, Result};

use super::runs::{check_judge_args, judge_run, new_manifest, seed_run, teardown_uncached};
use crate::cli::{Concurrency, JudgedRunArgs, KeepSeeds, NoUpload, Scope, Select};
use crate::eac::{
    report, select, ArmRef, Comparison, Dataset, Discovered, Engine, Manifest, Phase, Run,
};
use crate::schema::Mode;

/// Runs each arm as its own run and prints them side by side. Failing cases
/// don't fail the command, since a comparison reports rather than gates.
pub fn compare(
    name: &str,
    scope: &Scope,
    sel: &Select,
    run_args: &JudgedRunArgs,
    concurrency: &Concurrency,
    keep: &KeepSeeds,
    upload: &NoUpload,
) -> Result<()> {
    let uploading = !upload.no_upload;
    let mut engine = scope.project.engine()?;
    engine.set_concurrency(concurrency.concurrency);
    let found = scope.discover_offline(&mut engine)?;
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
    engine.check_providers(Mode::Offline, uploading)?;
    for (d, comparison) in with {
        compare_dataset(&mut engine, d, comparison, sel, run_args, keep, uploading)?;
    }
    Ok(())
}

fn compare_dataset(
    engine: &mut Engine,
    d: &Discovered,
    comparison: &Comparison,
    sel: &Select,
    run_args: &JudgedRunArgs,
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

    // The comparison's split selects like --split, so disabled cases are included.
    let mut selection = sel.selection(None);
    if let Some(split) = &comparison.split {
        if selection.splits.is_empty() {
            selection.splits.push(split.clone());
        }
    }
    let mut base = select(std::slice::from_ref(d), &selection)?.remove(0);
    // The comparison's judges replace each case's own judges.
    if !comparison.judges.is_empty() {
        let mut used: Vec<&str> = (base.cases.iter())
            .flat_map(|c| &c.judges)
            .map(String::as_str)
            .collect();
        used.sort_unstable();
        used.dedup();
        if let Some(unknown) = comparison.judges.iter().find(|j| !used.contains(&j.as_str())) {
            bail!(
                "{label} judges with {unknown}, which no case it compares uses; their judges: {}",
                used.join(", ")
            );
        }
        base.judges = comparison.judges.clone();
    }
    base.judge_args = run_args.judge.judge_args.clone().unwrap_or_default();
    if base.judges.is_empty() {
        check_judge_args(&base.judge_args, base.cases.iter().flat_map(|c| &c.judges))?;
    } else {
        check_judge_args(&base.judge_args, &base.judges)?;
    }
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
    let base_args = run_args.run.args.clone().unwrap_or_default();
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
    let datasets: Vec<Dataset> = arms.iter().map(|(_, d)| d.clone()).collect();
    engine.check_credentials(
        &datasets,
        &[Phase::Seed, Phase::Collect, Phase::Judge],
        uploading,
    )?;

    // Each arm seeds separately. Cached seeds come from the shared seed cache,
    // and uncached ones are fresh because the agent may change them.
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
            ..new_manifest(engine, &run, &run_args.run)
        };
        run.write_manifest(&m)?;
        report::phase(&format!("arm {arm}"));
        info!("run {}", run.id);
        let seeds = seed_run(engine, &run, &m)?;
        let result = (|| {
            report::phase("collect");
            engine.collect(&run, &m, &seeds)?;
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
