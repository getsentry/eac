//! `eac list`: the datasets and cases eac can see.

use anyhow::Result;

use crate::cli::{Scope, Select};
use crate::eac::{select, OfflineInfo};

pub fn list(scope: &Scope, sel: &Select) -> Result<()> {
    let mut engine = scope.project.engine()?;
    let found = scope.discover_all(&mut engine)?;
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
            None => about.push("online only".to_string()),
        }
        if let Some(online) = &d.online {
            about.push(format!("online: {}", online.judges.join(" ")));
        }
        info!("{:<24} {}  {}", d.name, about.join(", "), d.file);

        let cases: Vec<_> = match &picked {
            Some(picked) => picked
                .iter()
                .filter(|p| p.name == d.name)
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

/// Every split a dataset's cases are in, sorted.
pub fn splits_of(o: &OfflineInfo) -> Vec<&str> {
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
