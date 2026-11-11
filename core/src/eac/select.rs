use std::collections::BTreeSet;

use anyhow::{bail, Result};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use super::{Dataset, Discovered};
use crate::schema::{Case, Mode};

#[derive(Clone, Debug, Default)]
pub struct Selection {
    pub cases: Vec<String>,
    pub splits: Vec<String>,
    pub shard: Option<Shard>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Shard {
    pub index: usize,
    /// Overrides each dataset's planned shard count.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<usize>,
}

/// Picks each offline dataset's cases: the ones named by --case (or all of
/// them), filtered by --split. A bare run skips disabled cases; naming a case
/// or one of its splits opts it in. A shard then takes every count-th case,
/// though an explicit --case list is never split.
pub fn select(found: &[Discovered], sel: &Selection) -> Result<Vec<Dataset>> {
    let offline: Vec<_> = found
        .iter()
        .filter_map(|d| Some((d, d.offline.as_ref()?)))
        .collect();
    if offline.is_empty() {
        bail!("no selected dataset has offline cases");
    }

    let cases = || offline.iter().flat_map(|(_, o)| &o.cases);
    let known_cases: BTreeSet<&str> = cases().map(|c| c.name.as_str()).collect();
    let known_splits: BTreeSet<&str> = cases()
        .flat_map(|c| &c.splits)
        .map(String::as_str)
        .collect();
    check_known("case", &sel.cases, &known_cases)?;
    check_known("split", &sel.splits, &known_splits)?;

    let shard = sel.shard.filter(|_| sel.cases.is_empty());
    if let Some(Shard {
        index,
        count: Some(count),
    }) = shard
    {
        if count == 0 || index >= count {
            bail!("--shard-index {index} is out of range for {count} shards");
        }
    }
    let explicit = !sel.cases.is_empty() || !sel.splits.is_empty();

    let mut out = Vec::new();
    let mut most_shards = 0;
    for (d, o) in offline {
        let picked: Vec<Case> = o
            .cases
            .iter()
            .filter(|c| sel.cases.is_empty() || sel.cases.contains(&c.name))
            .filter(|c| sel.splits.is_empty() || c.splits.iter().any(|s| sel.splits.contains(s)))
            .filter(|c| c.enabled || explicit)
            .cloned()
            .collect();
        let picked = match shard {
            Some(s) => {
                let count = s
                    .count
                    .unwrap_or_else(|| o.shard_config.shard_count(picked.len()));
                most_shards = most_shards.max(count);
                picked.into_iter().skip(s.index).step_by(count).collect()
            }
            None => picked,
        };
        if !picked.is_empty() {
            out.push(d.to_dataset(Mode::Offline, picked));
        }
    }

    if let Some(Shard { index, count: None }) = shard {
        if index >= most_shards {
            bail!("--shard-index {index} is out of range: these cases plan {most_shards} shards");
        }
    }
    if out.is_empty() {
        bail!("no cases matched");
    }
    Ok(out)
}

fn check_known(what: &str, wanted: &[String], known: &BTreeSet<&str>) -> Result<()> {
    let unknown: Vec<&str> = wanted
        .iter()
        .map(String::as_str)
        .filter(|w| !known.contains(w))
        .collect();
    if !unknown.is_empty() {
        let available = known.iter().copied().collect::<Vec<_>>().join(", ");
        let available = if available.is_empty() {
            "(none)".to_string()
        } else {
            available
        };
        bail!(
            "unknown {what} {}; available: {available}",
            unknown.join(", ")
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::eac::{OfflineInfo, Sharding};
    use crate::schema::DatasetRef;

    fn case(name: &str, splits: &[&str], enabled: bool) -> Case {
        Case {
            splits: splits.iter().map(|s| s.to_string()).collect(),
            enabled,
            ..Case::named(name.to_string(), None)
        }
    }

    fn found(cases: Vec<Case>, cases_per_shard: usize) -> Vec<Discovered> {
        vec![Discovered {
            name: "chat".into(),
            file: "evals/chat/dataset.yml".into(),
            offline: Some(OfflineInfo {
                runtime: "python".into(),
                agent: None,
                code: DatasetRef {
                    name: "chat".into(),
                    mode: Mode::Offline,
                    runner: "evals.chat:Runner".into(),
                    cases: Some("evals.chat:CASES".into()),
                    judges: vec![],
                },
                cases,
                comparisons: vec![],
                shard_config: Sharding {
                    cases_per_shard,
                    max_shards: 8,
                },
                args_schema: None,
            }),
            online: None,
            judge_args_schemas: Default::default(),
        }]
    }

    fn names(found: &[Discovered], sel: Selection) -> Vec<String> {
        select(found, &sel).unwrap()[0]
            .cases
            .iter()
            .map(|c| c.name.clone())
            .collect()
    }

    fn strings(v: &[&str]) -> Vec<String> {
        v.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn disabled_cases_need_opting_in() {
        let f = found(
            vec![
                case("a", &["smoke"], true),
                case("b", &["smoke"], false),
                case("c", &[], true),
            ],
            20,
        );
        assert_eq!(names(&f, Selection::default()), ["a", "c"]);
        assert_eq!(
            names(
                &f,
                Selection {
                    splits: strings(&["smoke"]),
                    ..Default::default()
                }
            ),
            ["a", "b"]
        );
        assert_eq!(
            names(
                &f,
                Selection {
                    cases: strings(&["b"]),
                    ..Default::default()
                }
            ),
            ["b"]
        );
    }

    #[test]
    fn cases_and_splits_intersect() {
        let f = found(
            vec![case("a", &["smoke"], true), case("c", &["slow"], true)],
            20,
        );
        let both = |cases, splits| Selection {
            cases: strings(cases),
            splits: strings(splits),
            shard: None,
        };
        assert_eq!(names(&f, both(&["a"], &["smoke"])), ["a"]);
        assert!(select(&f, &both(&["a"], &["slow"])).is_err());
        assert!(
            select(&f, &both(&["smoke"], &[])).is_err(),
            "a split is not a case"
        );
    }

    #[test]
    fn shards_round_robin_by_planned_count() {
        let f = found(
            (0..5).map(|i| case(&format!("c{i}"), &[], true)).collect(),
            2,
        );
        let shard = |index, count| Selection {
            shard: Some(Shard { index, count }),
            ..Default::default()
        };
        // 5 cases at 2 per shard plan 3 shards.
        assert_eq!(names(&f, shard(0, None)), ["c0", "c3"]);
        assert_eq!(names(&f, shard(2, None)), ["c2"]);
        assert!(select(&f, &shard(3, None)).is_err());
        assert_eq!(names(&f, shard(1, Some(2))), ["c1", "c3"]);
        let explicit = Selection {
            cases: strings(&["c4"]),
            shard: Some(Shard {
                index: 1,
                count: None,
            }),
            ..Default::default()
        };
        assert_eq!(names(&f, explicit), ["c4"]);
    }
}
