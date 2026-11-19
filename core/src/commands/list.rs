use std::collections::BTreeSet;

use anyhow::Result;

use crate::cli::ListArgs;
use crate::eac::{select, Discovered};

pub fn list(a: &ListArgs) -> Result<()> {
    let mut engine = a.scope.project.engine()?;
    let found = a.scope.discover(&mut engine, None)?;
    // With a selection, list only the cases a run would pick.
    let picked =
        if a.select.is_empty() { None } else { Some(select(&found, &a.select.selection(None))?) };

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
            Some(picked) => {
                picked.iter().filter(|p| p.name == d.config.name).flat_map(|p| &p.cases).collect()
            }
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
pub fn splits_of(d: &Discovered) -> BTreeSet<&str> {
    d.cases.iter().flat_map(|c| &c.splits).map(String::as_str).collect()
}
