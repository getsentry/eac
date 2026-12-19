use std::collections::BTreeSet;

use anyhow::{bail, Result};

use crate::cli::ListArgs;
use crate::eac::{select, Discovered};
use crate::report;

pub fn list(a: &ListArgs) -> Result<()> {
    let mut engine = a.project.engine()?;
    let datasets = match &a.dataset {
        Some(name) => vec![engine.config().dataset(name, None)?],
        None => engine.config().datasets.clone(),
    };
    report::phase("discover");
    let found = engine.discover(&datasets)?;
    // With --case or --split, list only the cases a run would pick.
    let picked = match (&found[..], a.select.is_empty()) {
        (_, true) => None,
        ([d], false) => Some(select(d, &a.select.selection())?),
        _ => bail!("--case and --split need a dataset, e.g. 'eac list chat --split smoke'"),
    };

    for d in &found {
        let mut about = Vec::new();
        match &d.config.offline {
            Some(o) => {
                about.push(format!("{} cases", d.cases.len()));
                let splits = splits_of(d);
                if !splits.is_empty() {
                    about.push(format!("splits: {}", Vec::from_iter(splits).join(" ")));
                }
                if !o.comparisons.is_empty() {
                    let names: Vec<&str> = o.comparisons.iter().map(|c| c.name.as_str()).collect();
                    about.push(format!("comparisons: {}", names.join(" ")));
                }
            }
            None => about.push("online only".to_string()),
        }
        if let Some(o) = &d.config.online {
            let names: Vec<&str> = o.judges.iter().map(|j| j.name.as_str()).collect();
            about.push(format!("online: {}", names.join(" ")));
        }
        info!("{:<24} {}  {}", d.config.name, about.join(", "), d.config.file);

        let cases: Vec<_> = match &picked {
            Some(picked) => picked.cases.iter().collect(),
            None => d.cases.iter().collect(),
        };
        for c in cases {
            let splits = if c.splits.is_empty() {
                String::new()
            } else {
                format!("  [{}]", c.splits.join(" "))
            };
            let disabled = if c.enabled { "" } else { "  (disabled)" };
            detail!("{}/{}{splits}{disabled}", d.config.name, c.name);
        }
    }
    Ok(())
}

/// Every split a dataset's cases are in, sorted.
fn splits_of(d: &Discovered) -> BTreeSet<&str> {
    d.cases.iter().flat_map(|c| &c.splits).map(String::as_str).collect()
}
