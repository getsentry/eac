//! `eac offline compare`: one run per arm of a dataset's comparison.

use std::collections::{BTreeSet, HashSet};
use std::slice;

use anyhow::{bail, Context, Result};

use super::runs::{check_judge_args, create_run, seed_execute_judge};
use crate::cli::CompareArgs;
use crate::eac::{select, ArmRef, Comparison, Dataset, Discovered, Engine, Manifest, ALL_PHASES};
use crate::report::{self, join_or_none};
use crate::schema::Mode;

/// Runs each arm as its own run and prints them side by side. Failing cases
/// don't fail the command, since a comparison reports rather than gates.
pub fn compare(a: &CompareArgs) -> Result<()> {
    let mut engine = a.scope.project.engine()?;
    engine.set_concurrency(a.concurrency);
    let found = a.scope.discover(&mut engine, Some(Mode::Offline))?;
    let (mut matching, mut available) = (Vec::new(), Vec::new());
    for d in &found {
        for c in d.config.offline.iter().flat_map(|o| &o.comparisons) {
            available.push(format!("{}.{}", d.config.name, c.name));
            if c.name == a.comparison {
                matching.push((d, c));
            }
        }
    }
    if matching.is_empty() {
        bail!(
            "no selected dataset has a comparison named {:?}; available: {}",
            a.comparison,
            join_or_none(available)
        );
    }
    for (d, comparison) in matching {
        compare_dataset(&mut engine, d, comparison, a)?;
    }
    Ok(())
}

fn compare_dataset(
    engine: &mut Engine,
    d: &Discovered,
    comparison: &Comparison,
    a: &CompareArgs,
) -> Result<()> {
    let label = format!("{}.{}", d.config.name, comparison.name);
    let arm_names: Vec<&str> = comparison.arms.iter().map(|arm| arm.name.as_str()).collect();
    if arm_names.len() < 2 {
        bail!("{label} needs at least two arms");
    }
    if arm_names.iter().collect::<HashSet<_>>().len() != arm_names.len() {
        bail!("{label} has duplicate arm names: {}", arm_names.join(", "));
    }

    // The comparison's split selects like --split, so disabled cases are included.
    let mut selection = a.select.selection(None);
    if let Some(split) = &comparison.split {
        if selection.splits.is_empty() {
            selection.splits.push(split.clone());
        }
    }
    let mut base = select(slice::from_ref(d), &selection)?.remove(0);
    // The comparison's judges replace each case's own judges.
    if !comparison.judges.is_empty() {
        let used: BTreeSet<&str> =
            base.cases.iter().flat_map(|c| &c.judges).map(String::as_str).collect();
        if let Some(unknown) = comparison.judges.iter().find(|j| !used.contains(j.as_str())) {
            bail!(
                "{label} judges with {unknown}, which no case it compares uses; their judges: {}",
                join_or_none(used)
            );
        }
        base.judges = comparison.judges.clone();
    }
    base.judge_args = a.judge_args.clone().unwrap_or_default();
    check_judge_args(&base.judge_args, base.used_judges())?;
    if let Some(split) = &comparison.split {
        base.cases.retain(|c| c.splits.contains(split));
        if base.cases.is_empty() {
            bail!(
                "no selected case of {} is in split {split:?}, which {label} compares",
                d.config.name
            );
        }
    }
    info!("{label:<24} {} cases, arms: {}", base.cases.len(), arm_names.join(" "));

    // Check every arm's args before setting anything up.
    let mut arms: Vec<(String, Dataset)> = Vec::new();
    for arm in &comparison.arms {
        let mut args = a.args.clone().unwrap_or_default();
        args.extend(arm.args.clone());
        let mut dataset = base.clone();
        engine
            .validate_args(&mut dataset, &args)
            .with_context(|| format!("{label} arm {}", arm.name))?;
        arms.push((arm.name.clone(), dataset));
    }
    let datasets: Vec<Dataset> = arms.iter().map(|(_, d)| d.clone()).collect();
    engine.check_credentials(&datasets, ALL_PHASES)?;

    // Each arm seeds separately. Cached seeds come from the shared seed cache,
    // and uncached ones are fresh because the agent may change them.
    let mut rows = Vec::new();
    for (arm, dataset) in arms {
        let m = Manifest {
            variant: Some(arm.clone()),
            comparison: Some(ArmRef { comparison: comparison.name.clone(), arm: arm.clone() }),
            metadata: a.meta.iter().cloned().collect(),
            datasets: vec![dataset],
            ..Default::default()
        };
        let (run, m) = create_run(engine, m)?;
        report::phase(&format!("arm {arm}"));
        info!("run {}", run.id);
        let summary = seed_execute_judge(engine, &run, &m, a.keep_seeds)?;
        rows.push((arm, run.id, summary));
    }
    report::print_comparison(&format!("compare {label}"), &rows);
    Ok(())
}
