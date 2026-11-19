use std::fs;

use anyhow::{Context, Result};
use serde_json::{json, Value};

use super::list::splits_of;
use crate::cli::CatalogArgs;

/// Everything a client like a web UI needs to offer runs of each dataset.
pub fn catalog(a: &CatalogArgs) -> Result<()> {
    let mut engine = a.scope.project.engine()?;
    let found = a.scope.discover(&mut engine, None)?;
    let entries: Vec<Value> = (found.iter())
        .map(|d| {
            let enabled = d.cases.iter().filter(|c| c.enabled).count();
            let cases: Vec<Value> = d
                .cases
                .iter()
                .map(|c| json!({"name": c.name, "splits": c.splits, "enabled": c.enabled}))
                .collect();
            json!({
                "name": d.config.name,
                "file": d.config.file,
                "offline": d.config.offline.as_ref().map(|o| json!({
                    "runtime": d.config.runtime,
                    "agent": d.config.agent,
                    "runner": o.runner,
                    "cases_from": o.cases,
                    "cases": cases,
                    "splits": splits_of(d),
                    "comparisons": o.comparisons,
                    "shard_config": o.shard_config,
                    "shard_count": o.shard_config.shard_count(enabled),
                })),
                "online": d.config.online.as_ref().map(|o| json!({
                    "runtime": d.config.runtime,
                    "agent": d.config.agent,
                    "runner": o.runner,
                    "judges": o.judges.iter().map(|j| &j.name).collect::<Vec<_>>(),
                })),
            })
        })
        .collect();

    let text = serde_json::to_string_pretty(&entries)?;
    let Some(path) = &a.output else {
        println!("{text}");
        return Ok(());
    };
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        fs::create_dir_all(dir)?;
    }
    fs::write(path, text + "\n").with_context(|| format!("writing {}", path.display()))?;
    info!("wrote {}", path.display());
    Ok(())
}
