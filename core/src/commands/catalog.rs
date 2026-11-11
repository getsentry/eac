//! `eac catalog`: every dataset's cases, splits, comparisons and args schemas,
//! as JSON.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use serde_json::{json, Value};

use super::list::splits_of;
use crate::cli::Scope;

/// Everything a client such as a web UI needs to offer a dataset's runs.
pub fn catalog(scope: &Scope, output: Option<&Path>) -> Result<()> {
    let mut engine = scope.project.engine()?;
    let found = scope.discover_all(&mut engine)?;
    let entries: Vec<Value> = found
        .iter()
        .map(|d| {
            json!({
                "name": d.name,
                "file": d.file,
                "offline": d.offline.as_ref().map(|o| json!({
                    "runtime": o.runtime,
                    "agent": o.agent,
                    "runner": o.code.runner,
                    "cases_from": o.code.cases,
                    "cases": o.cases.iter().map(|c| json!({
                        "name": c.name,
                        "splits": c.splits,
                        "enabled": c.enabled,
                    })).collect::<Vec<_>>(),
                    "splits": splits_of(o),
                    "comparisons": o.comparisons,
                    "shard_config": o.shard_config,
                    "shard_count": o.shard_config.shard_count(o.cases.iter().filter(|c| c.enabled).count()),
                    "args_schema": o.args_schema,
                })),
                "online": d.online.as_ref().map(|o| json!({
                    "runtime": o.runtime,
                    "agent": o.agent,
                    "runner": o.code.runner,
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
